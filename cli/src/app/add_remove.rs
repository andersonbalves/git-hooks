//! `add` and `remove`: bringing a mirror in, and taking it out.

use indexmap::IndexMap;

use crate::domain::catalog::Catalog;
use crate::domain::ids::{Category, RefName, Slug};
use crate::domain::license;
use crate::domain::manifest::{MirrorEntry, Pins};
use crate::infra::fs as files;
use crate::infra::github::GitHubApi;
use crate::infra::paths;

use super::edit::{Change, ManifestEdit};
use super::sync::{self, Overrides};

/// A new mirror's declaration.
#[derive(Debug, Clone, PartialEq)]
pub struct NewMirror {
    pub slug: Slug,
    pub category: Category,
    pub reference: RefName,
    /// A manual license, for when detection is known to be wrong.
    pub license: Option<String>,
}

/// What adding a mirror did.
#[derive(Debug, Clone, PartialEq)]
pub struct Added {
    pub slug: Slug,
    pub reference: String,
    /// The license the catalog exports after the first sync.
    pub license: String,
    pub synced: sync::Synced,
}

/// Resolves `--ref latest` (or a missing `--ref`) into the newest stable tag.
pub fn resolve_ref(
    github: &dyn GitHubApi,
    slug: &Slug,
    requested: Option<&str>,
) -> Result<RefName, String> {
    match requested {
        Some(reference) if reference != "latest" => {
            RefName::parse(reference).map_err(|e| e.to_string())
        }
        _ => {
            let tags = github.tags(slug.owner(), slug.repo())?;
            let names: Vec<&str> = tags.iter().map(|tag| tag.name.as_str()).collect();
            let newest = names
                .iter()
                .filter_map(|name| {
                    let (_, version) = crate::domain::version::split_version(name)?;
                    version.pre.is_empty().then_some((*name, version))
                })
                .max_by(|(_, a), (_, b)| crate::domain::version::compare(a, b))
                .map(|(name, _)| name);
            match newest {
                Some(name) => RefName::parse(name).map_err(|e| e.to_string()),
                None => Err(format!(
                    "`{slug}` publishes no stable version tag; pass `--ref` explicitly"
                )),
            }
        }
    }
}

/// Declares the mirror in `mirrors.yaml`, creates its directory, syncs it and
/// records the detected license in its lock. The manifest entry is written
/// first so the sync's archive URL comes from the real configuration.
pub fn add(
    root: &std::path::Path,
    catalog: &Catalog,
    new: &NewMirror,
    downloader: &dyn crate::infra::http::Downloader,
    github: &dyn GitHubApi,
    sync_options: &Overrides,
    progress: &mut dyn FnMut(&str),
) -> Result<Added, String> {
    if catalog.manifest.mirrors.contains_key(&new.slug) {
        return Err(format!("`{}` is already in mirrors.yaml", new.slug));
    }
    let entry = entry_of(new);
    let text = load_manifest(root)?;
    let edit = ManifestEdit::plan(
        &text,
        &[Change::Add {
            slug: new.slug.clone(),
            entry: Box::new(entry),
        }],
    )
    .map_err(|error| error.to_string())?;
    edit.write(&paths::manifest_path(root))
        .map_err(|error| error.to_string())?;
    progress("mirrors.yaml updated");

    let dir = crate::domain::catalog::posix(&new_dir(catalog, new));
    let mirror = crate::domain::catalog::Mirror {
        slug: new.slug.clone(),
        entry: entry_of(new),
        reference: new.reference.to_string(),
        lock: None,
        dir: dir.clone(),
        source: None,
    };
    match sync::run(
        root,
        &catalog.manifest,
        &mirror,
        downloader,
        github,
        sync_options,
        progress,
    )
    .map_err(|error| format!("{}: {error}", new.slug))
    {
        Ok(synced) => {
            let detected = detect_license_in(&root.join(&dir));
            Ok(Added {
                slug: new.slug.clone(),
                reference: new.reference.to_string(),
                license: new.license.clone().unwrap_or(detected),
                synced,
            })
        }
        Err(error) => {
            // A failed add leaves no trace: entry and directory go back out.
            if let Ok(text) = load_manifest(root)
                && let Ok(edit) = ManifestEdit::plan(
                    &text,
                    &[Change::Remove {
                        slug: new.slug.clone(),
                    }],
                )
            {
                let _ = edit.write(&paths::manifest_path(root));
            }
            let _ = files::remove_dir_and_empty_parent(&root.join(&dir));
            Err(error)
        }
    }
}

fn entry_of(new: &NewMirror) -> MirrorEntry {
    MirrorEntry {
        category: new.category.clone(),
        upstream: None,
        github_mirror_url: None,
        reference: Some(new.reference.clone()),
        license: new.license.clone(),
        pins: Pins::new(),
        drop: Vec::new(),
        overrides: IndexMap::new(),
        extra_files: Vec::new(),
    }
}

fn new_dir(catalog: &Catalog, new: &NewMirror) -> std::path::PathBuf {
    std::path::PathBuf::from(&catalog.config.source_root)
        .join(new.category.as_str())
        .join(new.slug.owner())
        .join(new.slug.repo())
}

fn detect_license_in(dir: &std::path::Path) -> String {
    let Ok(entries) = files::sorted_entries(dir) else {
        return license::NOASSERTION.to_string();
    };
    let files: Vec<(String, String)> = entries
        .into_iter()
        .filter(|path| path.is_file())
        .filter_map(|path| {
            let name = path.file_name()?.to_string_lossy().into_owned();
            if !license::is_license_file(&name) {
                return None;
            }
            Some((name, std::fs::read_to_string(&path).ok()?))
        })
        .collect();
    license::detect_in(
        files
            .iter()
            .map(|(name, text)| (name.as_str(), text.as_str())),
    )
}

fn load_manifest(root: &std::path::Path) -> Result<String, String> {
    super::load::manifest_text(root).map_err(|error| error.to_string())
}

/// Removing a mirror: its manifest entry, its directory (license files and
/// all), and an empty parent org directory. Hand-authored hooks are never
/// touched here: originals are not mirrors.
pub fn remove(
    root: &std::path::Path,
    catalog: &Catalog,
    slug: &Slug,
) -> Result<Vec<String>, String> {
    let Some(mirror) = catalog.mirror(slug) else {
        return Err(format!("`{slug}` is not in mirrors.yaml"));
    };
    let dir = mirror.dir.clone();
    let text = load_manifest(root)?;
    let edit = ManifestEdit::plan(&text, &[Change::Remove { slug: slug.clone() }])
        .map_err(|error| error.to_string())?;
    edit.write(&paths::manifest_path(root))
        .map_err(|error| error.to_string())?;
    files::remove_dir_and_empty_parent(&root.join(&dir)).map_err(|error| error.to_string())?;
    Ok(vec![
        "mirrors.yaml: entry removed".to_string(),
        format!("{dir}/ removed"),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::testing::fakes::{FakeDownloader, FakeGitHub};
    use crate::app::testing::{archive_url, catalog_fixture};
    use crate::domain::ids::Slug;

    #[test]
    fn resolve_ref_picks_the_newest_stable_tag_and_refuses_pre_releases() {
        let github = FakeGitHub::default().tags("org/tool", &["v1.0.0", "v1.2.0", "v2.0.0-rc.1"]);
        let slug = Slug::parse("org/tool").expect("slug");
        assert_eq!(
            resolve_ref(&github, &slug, None).expect("latest").as_str(),
            "v1.2.0"
        );
        assert_eq!(
            resolve_ref(&github, &slug, Some("v1.0.0"))
                .expect("explicit")
                .as_str(),
            "v1.0.0"
        );
        let none = FakeGitHub::default().tags("org/none", &["main"]);
        assert!(resolve_ref(&none, &Slug::parse("org/none").expect("slug"), None).is_err());
    }

    #[test]
    fn add_declares_syncs_and_rolls_back_on_a_failed_download() {
        let dir = tempfile::tempdir().expect("dir");
        let catalog = catalog_fixture(dir.path());
        let github = FakeGitHub::default()
            .commit("v1.3.0", &"7".repeat(40), "2026-11-30", "release")
            .repo("acme/tool", "trunk")
            .tags("acme/tool", &["v1.2.0", "v1.3.0"]);
        let slug = Slug::parse("acme/tool").expect("slug");
        let new = NewMirror {
            slug: slug.clone(),
            category: crate::domain::ids::Category::parse("shell").expect("category"),
            reference: resolve_ref(&github, &slug, Some("v1.3.0")).expect("ref"),
            license: None,
        };
        let downloader = FakeDownloader::serving(
            &archive_url("acme/tool", "v1.3.0"),
            &[
                (
                    "tool-v1.3.0/.pre-commit-hooks.yaml",
                    &b"- id: check\n  language: python\n"[..],
                ),
                ("tool-v1.3.0/LICENSE", b"ISC License\n"),
            ],
        );
        let mut progress = |_message: &str| {};
        let added = add(
            dir.path(),
            &catalog,
            &new,
            &downloader,
            &github,
            &sync::Overrides::default(),
            &mut progress,
        )
        .expect("added");
        assert_eq!(added.license, "ISC");
        let manifest = crate::infra::fs::read(&dir.path().join("mirrors.yaml")).expect("manifest");
        assert!(manifest.contains("acme/tool"));
        assert!(
            dir.path()
                .join("pre_commit_hooks/shell/acme/tool/sync.lock.yaml")
                .is_file()
        );

        // A second add is refused.
        assert!(
            add(
                dir.path(),
                &crate::app::load::catalog(dir.path()).expect("reload"),
                &new,
                &downloader,
                &github,
                &sync::Overrides::default(),
                &mut progress,
            )
            .is_err()
        );

        // And remove takes the entry and the directory away.
        let catalog = crate::app::load::catalog(dir.path()).expect("reload");
        let removed = remove(
            dir.path(),
            &catalog,
            &Slug::parse("acme/tool").expect("slug"),
        )
        .expect("removed");
        assert_eq!(removed.len(), 2);
        assert!(
            !dir.path().join("pre_commit_hooks/shell/acme").exists(),
            "the empty org dir goes too"
        );
        assert!(
            !crate::infra::fs::read(&dir.path().join("mirrors.yaml"))
                .expect("manifest")
                .contains("acme/tool")
        );
    }

    #[test]
    fn a_failed_first_sync_leaves_nothing_behind() {
        let dir = tempfile::tempdir().expect("dir");
        let catalog = catalog_fixture(dir.path());
        let github = FakeGitHub::default().tags("acme/bad", &["v1.0.0"]);
        let new = NewMirror {
            slug: Slug::parse("acme/bad").expect("slug"),
            category: crate::domain::ids::Category::parse("python").expect("category"),
            reference: crate::domain::ids::RefName::parse("v1.0.0").expect("ref"),
            license: None,
        };
        let downloader = FakeDownloader::failing(&archive_url("acme/bad", "v1.0.0"), "mirror down");
        let mut progress = |_message: &str| {};
        assert!(
            add(
                dir.path(),
                &catalog,
                &new,
                &downloader,
                &github,
                &sync::Overrides::default(),
                &mut progress,
            )
            .is_err()
        );
        let manifest = crate::infra::fs::read(&dir.path().join("mirrors.yaml")).expect("manifest");
        assert!(!manifest.contains("acme/bad"), "the entry was rolled back");
        assert!(
            !dir.path().join("pre_commit_hooks/python/acme").exists(),
            "the directory was rolled back"
        );
    }
}
