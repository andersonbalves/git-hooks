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
        enabled: true,
        upstream: None,
        github_mirror_url: None,
        reference: Some(new.reference.clone()),
        license: new.license.clone(),
        pins: Pins::new(),
        disabled_hooks: Vec::new(),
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
    let category_dir = root
        .join(&catalog.config.source_root)
        .join(mirror.entry.category.as_str());
    let _ = std::fs::remove_dir(&category_dir);
    Ok(vec![
        "mirrors.yaml: entry removed".to_string(),
        format!("{dir}/ removed"),
    ])
}

/// Regenerates `.pre-commit-hooks.yaml`, docs, notices and mirror READMEs
/// from the current state on disk. Returns `(written_files, exported_hooks)`.
pub fn rebuild_outputs(root: &std::path::Path) -> Result<(usize, usize), String> {
    let catalog = super::load::catalog(root).map_err(|error| error.to_string())?;
    let license_texts = super::load::license_texts(root, &catalog);
    let generation = super::build::generate(&catalog, &license_texts);
    if !generation.is_ok() {
        return Err(generation
            .errors()
            .iter()
            .map(|finding| finding.line())
            .collect::<Vec<_>>()
            .join("\n"));
    }
    let written = super::build::write(root, &generation).map_err(|error| error.to_string())?;
    let hooks = crate::domain::policy::export(&catalog).len();
    Ok((written.len(), hooks))
}

/// Uninstalls a mirror permanently: deletes its entry from `mirrors.yaml`,
/// removes its local directory and regenerates the catalog outputs.
pub fn uninstall(root: &std::path::Path, catalog: &Catalog, slug: &Slug) -> Result<String, String> {
    let lines = remove(root, catalog, slug)?;
    match rebuild_outputs(root) {
        Ok((written, hooks)) => Ok(format!(
            "{}; rebuilt {written} outputs ({hooks} hooks)",
            lines.join("; ")
        )),
        Err(error) => Err(format!(
            "{} — the build refused:\n{error}",
            lines.join("; ")
        )),
    }
}

/// Disables a mirror: sets `enabled: false` in `mirrors.yaml` (preserving
/// `ref`, `pins`, `drop` and `overrides`), deletes its local directory and
/// regenerates the catalog outputs.
pub fn disable(root: &std::path::Path, catalog: &Catalog, slug: &Slug) -> Result<String, String> {
    let Some(mirror) = catalog.mirror(slug) else {
        return Err(format!("`{slug}` is not in mirrors.yaml"));
    };
    let dir = mirror.dir.clone();
    let text = load_manifest(root)?;
    let edit = ManifestEdit::plan(
        &text,
        &[Change::SetEnabled {
            slug: slug.clone(),
            enabled: false,
        }],
    )
    .map_err(|error| error.to_string())?;
    edit.write(&paths::manifest_path(root))
        .map_err(|error| error.to_string())?;
    files::remove_dir_and_empty_parent(&root.join(&dir)).map_err(|error| error.to_string())?;
    let category_dir = root
        .join(&catalog.config.source_root)
        .join(mirror.entry.category.as_str());
    let _ = std::fs::remove_dir(&category_dir);
    match rebuild_outputs(root) {
        Ok((written, hooks)) => Ok(format!(
            "{slug}: disabled ({dir}/ removed); rebuilt {written} outputs ({hooks} hooks)"
        )),
        Err(error) => Err(format!("{slug}: disabled — the build refused:\n{error}")),
    }
}

/// Enables a mirror: clears `enabled: false` in `mirrors.yaml`, downloads its
/// verbatim files at the configured `ref`, and regenerates the catalog outputs.
/// Rolls back to `enabled: false` if the download fails.
pub fn enable(
    root: &std::path::Path,
    catalog: &Catalog,
    slug: &Slug,
    downloader: &dyn crate::infra::http::Downloader,
    github: &dyn GitHubApi,
    sync_options: &Overrides,
    progress: &mut dyn FnMut(&str),
) -> Result<String, String> {
    let Some(existing) = catalog.mirror(slug) else {
        return Err(format!("`{slug}` is not in mirrors.yaml"));
    };
    let was_enabled = existing.entry.enabled;
    let dir = existing.dir.clone();
    let text = load_manifest(root)?;
    let edit = ManifestEdit::plan(
        &text,
        &[Change::SetEnabled {
            slug: slug.clone(),
            enabled: true,
        }],
    )
    .map_err(|error| error.to_string())?;
    edit.write(&paths::manifest_path(root))
        .map_err(|error| error.to_string())?;
    progress("mirrors.yaml updated");

    let mut active = existing.clone();
    active.entry.enabled = true;
    let mut next_manifest = catalog.manifest.clone();
    if let Some(entry) = next_manifest.mirrors.get_mut(slug) {
        entry.enabled = true;
    }

    match sync::run(
        root,
        &next_manifest,
        &active,
        downloader,
        github,
        sync_options,
        progress,
    )
    .map_err(|error| format!("{slug}: {error}"))
    {
        Ok(synced) => match rebuild_outputs(root) {
            Ok((written, hooks)) => Ok(format!(
                "{slug}: enabled at `{}` ({} files); rebuilt {written} outputs ({hooks} hooks)",
                synced.reference,
                synced.written.len()
            )),
            Err(error) => Ok(format!(
                "{slug}: enabled at `{}` ({} files) — set pins (p) to export:\n{error}",
                synced.reference,
                synced.written.len()
            )),
        },
        Err(error) => {
            if !was_enabled {
                if let Ok(current) = load_manifest(root)
                    && let Ok(rollback) = ManifestEdit::plan(
                        &current,
                        &[Change::SetEnabled {
                            slug: slug.clone(),
                            enabled: false,
                        }],
                    )
                {
                    let _ = rollback.write(&paths::manifest_path(root));
                }
                let _ = files::remove_dir_and_empty_parent(&root.join(&dir));
                let category_dir = root
                    .join(&catalog.config.source_root)
                    .join(existing.entry.category.as_str());
                let _ = std::fs::remove_dir(&category_dir);
            }
            Err(error)
        }
    }
}

/// Enables or disables one or more hooks (`Some(slug)` for mirror hooks,
/// `None` for `originals`), updates `mirrors.yaml` preserving `pins` and
/// `overrides`, and regenerates the catalog outputs.
pub fn set_hooks_enabled(
    root: &std::path::Path,
    catalog: &Catalog,
    targets: &[(Option<Slug>, crate::domain::ids::HookId)],
    enabled: bool,
) -> Result<String, String> {
    use std::collections::BTreeSet;

    if targets.is_empty() {
        return Ok("no hooks selected".to_string());
    }

    let mut by_mirror: IndexMap<Slug, BTreeSet<crate::domain::ids::HookId>> = IndexMap::new();
    let mut originals_targets: BTreeSet<crate::domain::ids::HookId> = BTreeSet::new();
    for (source_slug, hook_id) in targets {
        match source_slug {
            Some(slug) => {
                by_mirror
                    .entry(slug.clone())
                    .or_default()
                    .insert(hook_id.clone());
            }
            None => {
                originals_targets.insert(hook_id.clone());
            }
        }
    }

    let mut changes: Vec<Change> = Vec::new();
    for (slug, toggled) in by_mirror {
        let Some(mirror) = catalog.mirror(&slug) else {
            return Err(format!("`{slug}` is not in mirrors.yaml"));
        };
        let mut disabled_set: BTreeSet<crate::domain::ids::HookId> =
            mirror.entry.disabled_hooks.iter().cloned().collect();
        for id in &toggled {
            if enabled {
                disabled_set.remove(id);
            } else {
                disabled_set.insert(id.clone());
            }
        }
        let ordered = match catalog.source(mirror) {
            Some(source) => {
                let mut list: Vec<crate::domain::ids::HookId> = source
                    .hooks
                    .iter()
                    .filter(|hook| disabled_set.remove(&hook.id))
                    .map(|hook| hook.id.clone())
                    .collect();
                list.extend(disabled_set);
                list
            }
            None => disabled_set.into_iter().collect(),
        };
        changes.push(Change::SetDisabledHooks {
            slug,
            hooks: ordered,
        });
    }

    if !originals_targets.is_empty() {
        let mut disabled_set: BTreeSet<crate::domain::ids::HookId> =
            catalog.manifest.disabled_hooks.iter().cloned().collect();
        for id in &originals_targets {
            if enabled {
                disabled_set.remove(id);
            } else {
                disabled_set.insert(id.clone());
            }
        }
        let mut ordered: Vec<crate::domain::ids::HookId> = catalog
            .sources
            .iter()
            .filter(|source| source.kind == crate::domain::catalog::SourceKind::Original)
            .flat_map(|source| source.hooks.iter())
            .filter(|hook| disabled_set.remove(&hook.id))
            .map(|hook| hook.id.clone())
            .collect();
        ordered.extend(disabled_set);
        changes.push(Change::SetOriginalDisabledHooks { hooks: ordered });
    }

    let text = load_manifest(root)?;
    let edit = ManifestEdit::plan(&text, &changes).map_err(|error| error.to_string())?;
    edit.write(&paths::manifest_path(root))
        .map_err(|error| error.to_string())?;

    let verb = if enabled { "enabled" } else { "disabled" };
    let label = match targets {
        [(_, id)] => format!("hook `{id}` {verb}"),
        many => format!("{} hooks {verb}", many.len()),
    };
    match rebuild_outputs(root) {
        Ok((written, hooks)) => Ok(format!(
            "{label}; rebuilt {written} outputs ({hooks} active)"
        )),
        Err(error) => Err(format!(
            "{label} in mirrors.yaml — the build refused:\n{error}"
        )),
    }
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

    #[test]
    fn disable_enable_toggle_hooks_and_uninstall_keep_generated_catalog_verified() {
        let dir = tempfile::tempdir().expect("dir");
        let root = dir.path();
        crate::infra::fs::write_atomic(
            &root.join("pre_commit_hooks/commons/originals/.pre-commit-hooks.yaml"),
            "- id: own-check\n  name: own-check\n  entry: echo ok\n  language: system\n",
        )
        .expect("originals");
        let _ = catalog_fixture(root);
        // Make hook ids unique across mirrors in the fixture so `verify` is happy.
        let branchy_hooks =
            "- id: branchy-check\n  name: branchy-check\n  entry: branchy\n  language: python\n";
        crate::infra::fs::write_atomic(
            &root.join("pre_commit_hooks/rust/org/branchy/.pre-commit-hooks.yaml"),
            branchy_hooks,
        )
        .expect("branchy hooks");
        let branchy_lock = crate::domain::lock::LockFile {
            reference: crate::domain::ids::RefName::parse("main").expect("ref"),
            commit: Some(
                crate::domain::ids::Sha::parse("2222222222222222222222222222222222222222")
                    .expect("sha"),
            ),
            synced: None,
            branch: Some("main".to_string()),
            license: Some("MIT".to_string()),
            files: std::collections::BTreeMap::from([
                (
                    ".pre-commit-hooks.yaml".to_string(),
                    crate::infra::fs::sha256_hex(branchy_hooks.as_bytes()),
                ),
                (
                    "LICENSE".to_string(),
                    crate::infra::fs::sha256_hex(b"MIT License\n"),
                ),
            ]),
        };
        crate::infra::fs::write_atomic(
            &root.join("pre_commit_hooks/rust/org/branchy/sync.lock.yaml"),
            &crate::infra::yaml::emit::lock(&branchy_lock),
        )
        .expect("lock");
        let manifest_text = crate::infra::fs::read(&root.join("mirrors.yaml"))
            .expect("manifest")
            .replace(
                "  org/branchy:\n    category: rust\n    pins:\n      check: tool==2.0.0\n",
                "  org/branchy:\n    category: rust\n    pins:\n      branchy-check: tool==2.0.0\n",
            );
        crate::infra::fs::write_atomic(&root.join("mirrors.yaml"), &manifest_text)
            .expect("manifest");
        let (_, count) = rebuild_outputs(root).expect("initial build");
        assert_eq!(count, 3);

        let verify_ok = || {
            let report =
                crate::app::verify::run(root, &crate::app::verify::Options::default()).unwrap();
            assert!(
                report.errors().is_empty(),
                "verify errors: {:?}",
                report.findings
            );
            report
        };
        assert_eq!(verify_ok().hooks, 3);

        let tagged = Slug::parse("org/tagged").unwrap();
        let check_id = crate::domain::ids::HookId::parse("check").unwrap();
        let own_id = crate::domain::ids::HookId::parse("own-check").unwrap();

        // 1. Disable a mirror hook and an originals hook: pins stay, outputs update.
        let catalog = crate::app::load::catalog(root).unwrap();
        set_hooks_enabled(
            root,
            &catalog,
            &[
                (Some(tagged.clone()), check_id.clone()),
                (None, own_id.clone()),
            ],
            false,
        )
        .expect("disable hooks");
        assert_eq!(verify_ok().hooks, 1);
        let generated = crate::infra::fs::read(&root.join(".pre-commit-hooks.yaml")).unwrap();
        assert!(!generated.contains("id: check\n"));
        assert!(!generated.contains("id: own-check\n"));
        assert!(generated.contains("id: branchy-check\n"));
        let manifest_after = crate::infra::fs::read(&root.join("mirrors.yaml")).unwrap();
        assert!(
            manifest_after.contains("check: tool==1.0.0"),
            "pin is preserved while hook is disabled"
        );

        // 2. Re-enable both hooks: pins work immediately and outputs restore all 3 hooks.
        let catalog = crate::app::load::catalog(root).unwrap();
        set_hooks_enabled(
            root,
            &catalog,
            &[(Some(tagged.clone()), check_id), (None, own_id)],
            true,
        )
        .expect("re-enable hooks");
        assert_eq!(verify_ok().hooks, 3);

        // 3. Disable `org/tagged`: removes local files, keeps mirrors.yaml entry, rebuilds.
        let catalog = crate::app::load::catalog(root).unwrap();
        disable(root, &catalog, &tagged).expect("disable mirror");
        assert!(!root.join("pre_commit_hooks/python/org/tagged").exists());
        assert!(
            !root.join("pre_commit_hooks/python").exists(),
            "empty category dir cleaned"
        );
        let report = verify_ok();
        assert_eq!(report.hooks, 2);
        assert!(report.warnings().is_empty(), "{:?}", report.findings);

        // 4. Failed re-enable rolls back cleanly to `enabled: false`.
        let catalog = crate::app::load::catalog(root).unwrap();
        let bad_dl = FakeDownloader::failing(&archive_url("org/tagged", "v1.0.0"), "offline");
        let github = FakeGitHub::default().repo("org/tagged", "main").commit(
            "v1.0.0",
            &"1".repeat(40),
            "2026-11-30",
            "v1",
        );
        let mut progress = |_: &str| {};
        assert!(
            enable(
                root,
                &catalog,
                &tagged,
                &bad_dl,
                &github,
                &sync::Overrides::default(),
                &mut progress,
            )
            .is_err()
        );
        assert!(
            !crate::app::load::catalog(root)
                .unwrap()
                .mirror(&tagged)
                .unwrap()
                .entry
                .enabled
        );
        assert_eq!(verify_ok().hooks, 2);

        // 5. Successful re-enable downloads files and regenerates all 3 hooks.
        let good_dl = FakeDownloader::serving(
            &archive_url("org/tagged", "v1.0.0"),
            &[
                (
                    "tagged-v1.0.0/.pre-commit-hooks.yaml",
                    &b"- id: check\n  name: check\n  entry: check\n  language: python\n"[..],
                ),
                ("tagged-v1.0.0/LICENSE", b"MIT License\n"),
            ],
        );
        let catalog = crate::app::load::catalog(root).unwrap();
        enable(
            root,
            &catalog,
            &tagged,
            &good_dl,
            &github,
            &sync::Overrides::default(),
            &mut progress,
        )
        .expect("enable mirror");
        assert!(
            root.join("pre_commit_hooks/python/org/tagged/sync.lock.yaml")
                .is_file()
        );
        assert_eq!(verify_ok().hooks, 3);

        // 6. Uninstall removes entry + files + generated hooks permanently.
        let catalog = crate::app::load::catalog(root).unwrap();
        uninstall(root, &catalog, &tagged).expect("uninstall mirror");
        assert!(
            crate::app::load::catalog(root)
                .unwrap()
                .mirror(&tagged)
                .is_none()
        );
        assert!(!root.join("pre_commit_hooks/python/org/tagged").exists());
        assert_eq!(verify_ok().hooks, 2);
    }
}
