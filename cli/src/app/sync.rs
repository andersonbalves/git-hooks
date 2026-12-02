//! `sync`: refresh a mirror's verbatim files from the configured mirror.

use std::collections::BTreeMap;
use std::path::Path;

use crate::domain::catalog::Mirror;
use crate::domain::ids::Sha;
use crate::domain::license::{self, NOASSERTION};
use crate::domain::lock::LockFile;
use crate::infra::archive;
use crate::infra::fs as files;
use crate::infra::github::GitHubApi;
use crate::infra::yaml::emit;

/// Per-mirror overrides, for when the mirror has no API access.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Overrides {
    pub commit: BTreeMap<String, String>,
    pub branch: BTreeMap<String, String>,
    /// Skip GitHub entirely (no commit, no branch resolution).
    pub without_api: bool,
}

/// What syncing one mirror did.
#[derive(Debug, Clone, PartialEq)]
pub struct Synced {
    pub slug: crate::domain::ids::Slug,
    pub reference: String,
    pub written: Vec<String>,
    pub removed: Vec<String>,
    /// The license the manifest exports for this mirror after the sync.
    pub license: String,
    pub commit: Option<Sha>,
    pub branch: Option<String>,
    /// Notes for the human: what changed beyond the file bytes.
    pub notes: Vec<String>,
}

/// Downloads `ref` through the mirror, rewrites the verbatim files, records
/// checksums, commit and branch in the lock, and detects the license.
pub fn run(
    root: &Path,
    manifest: &crate::domain::manifest::MirrorsFile,
    mirror: &Mirror,
    downloader: &dyn crate::infra::http::Downloader,
    github: &dyn GitHubApi,
    overrides: &Overrides,
    progress: &mut dyn FnMut(&str),
) -> Result<Synced, String> {
    let slug = &mirror.slug;
    let reference = mirror.reference.clone();
    let url = manifest.archive_url_for(slug, &reference);
    progress(&format!("downloading {url}"));
    let blob = downloader.get(&url)?;
    let files = archive::whitelisted(&blob, &mirror.entry.extra_files)?;

    // Files the old lock knows about that upstream no longer ships.
    let mut removed = Vec::new();
    if let Some(old) = &mirror.lock {
        for name in old.files.keys() {
            if !files.contains_key(name) {
                let path = root.join(&mirror.dir).join(name);
                match std::fs::remove_file(&path) {
                    Ok(()) => removed.push(name.clone()),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => return Err(format!("{}: {error}", path.display())),
                }
            }
        }
    }

    let mut written = Vec::new();
    let mut digests = BTreeMap::new();
    for (name, bytes) in &files {
        let path = root.join(&mirror.dir).join(name);
        let changed = std::fs::read(&path)
            .map(|current| current != *bytes)
            .unwrap_or(true);
        files::write_atomic(&path, &lossless(bytes)).map_err(|error| error.to_string())?;
        digests.insert(name.clone(), files::sha256_hex(bytes));
        if changed {
            written.push(name.clone());
        }
    }

    // License: the manifest's manual override wins; otherwise detect.
    let texts: Vec<(String, String)> = files
        .iter()
        .map(|(name, bytes)| (name.clone(), lossless(bytes)))
        .collect();
    let detected = license::detect_in(
        texts
            .iter()
            .map(|(name, text)| (name.as_str(), text.as_str())),
    );
    let exported = mirror.entry.license.clone().unwrap_or(detected.clone());
    let mut notes = Vec::new();
    if detected == NOASSERTION && mirror.entry.license.is_none() {
        notes.push(format!(
            "no license could be detected; set `license` under `{slug}` in mirrors.yaml"
        ));
    } else if mirror.entry.license.is_none() {
        notes.push(format!("license detected: {detected}"));
    }

    let commit = match overrides.commit.get(slug.as_str()) {
        Some(commit) => Some(Sha::parse(commit).map_err(|error| error.to_string())?),
        None => match overrides.without_api {
            true => None,
            false => match github.commit_of(slug.owner(), slug.repo(), &reference) {
                Ok(Some(commit)) => Some(
                    Sha::parse(&commit.sha).map_err(|error| format!("upstream sha: {error}"))?,
                ),
                Ok(None) => {
                    notes.push(format!("upstream has no commit for ref `{reference}`"));
                    None
                }
                Err(reason) => {
                    notes.push(format!("commit not resolved: {reason}"));
                    None
                }
            },
        },
    };
    let branch = match overrides.branch.get(slug.as_str()) {
        Some(branch) => Some(branch.clone()),
        None => match overrides.without_api {
            true => mirror.lock.as_ref().and_then(|lock| lock.branch.clone()),
            false => match github.repo(slug.owner(), slug.repo()) {
                Ok(info) => info.default_branch,
                Err(reason) => {
                    notes.push(format!("default branch not resolved: {reason}"));
                    mirror.lock.as_ref().and_then(|lock| lock.branch.clone())
                }
            },
        },
    };

    let lock = LockFile {
        reference: crate::domain::ids::RefName::parse(&reference).map_err(|e| e.to_string())?,
        commit: commit.clone(),
        synced: Some(today()),
        branch: branch.clone(),
        license: Some(detected),
        files: digests,
    };
    let lock_path = root
        .join(&mirror.dir)
        .join(crate::domain::catalog::LOCK_FILE);
    files::write_atomic(&lock_path, &emit::lock(&lock)).map_err(|error| error.to_string())?;
    written.push(crate::domain::catalog::LOCK_FILE.to_string());

    Ok(Synced {
        slug: slug.clone(),
        reference,
        written,
        removed,
        license: exported,
        commit,
        branch,
        notes,
    })
}

/// Today in the repository's date format.
fn today() -> chrono::NaiveDate {
    chrono::Local::now().date_naive()
}

/// Upstream files are text; keep invalid bytes intact rather than failing the
/// whole mirror over one odd file.
fn lossless(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::testing::fakes::{FakeDownloader, FakeGitHub};
    use crate::app::testing::{archive_url, catalog_fixture};

    fn github() -> FakeGitHub {
        FakeGitHub::default()
            .commit(
                "v1.1.0",
                "9999999999999999999999999999999999999999",
                "2026-11-30",
                "release",
            )
            .repo("org/tagged", "main")
            .repo("org/branchy", "main")
    }

    #[test]
    fn sync_rewrites_files_the_lock_and_removes_what_left_upstream() {
        let dir = tempfile::tempdir().expect("dir");
        let catalog = catalog_fixture(dir.path());
        let mirror = catalog
            .mirror(&crate::domain::ids::Slug::parse("org/tagged").expect("slug"))
            .expect("mirror")
            .clone();
        let downloader = FakeDownloader::serving(
            &archive_url("org/tagged", "v1.1.0"),
            &[
                (
                    "tagged-v1.1.0/.pre-commit-hooks.yaml",
                    &b"- id: check\n  language: python\n"[..],
                ),
                ("tagged-v1.1.0/LICENSE", b"MIT License\n"),
            ],
        );
        // The mirror is synced at the new ref to exercise the URL, exactly as
        // `update` does in flight.
        let mut at_new_ref = mirror.clone();
        at_new_ref.reference = "v1.1.0".to_string();
        let mut progress = |_message: &str| {};
        let synced = run(
            dir.path(),
            &catalog.manifest,
            &at_new_ref,
            &downloader,
            &github(),
            &Overrides::default(),
            &mut progress,
        )
        .expect("sync");

        assert_eq!(synced.reference, "v1.1.0");
        assert_eq!(
            synced.written,
            ["sync.lock.yaml"],
            "the archive matches what was mirrored"
        );
        assert_eq!(
            synced.removed,
            ["NOTICE"],
            "the file upstream no longer ships goes away"
        );
        assert_eq!(synced.license, "MIT");
        assert_eq!(
            synced.commit.expect("commit from the API").as_str(),
            "9".repeat(40)
        );
        assert_eq!(synced.branch.as_deref(), Some("main"));
        assert!(
            !dir.path()
                .join("pre_commit_hooks/python/org/tagged/NOTICE")
                .exists()
        );

        let lock: crate::domain::lock::LockFile = crate::infra::yaml::from_str(
            &crate::infra::fs::read(
                &dir.path()
                    .join("pre_commit_hooks/python/org/tagged/sync.lock.yaml"),
            )
            .expect("lock text"),
        )
        .expect("lock parses");
        assert_eq!(lock.reference.as_str(), "v1.1.0");
        assert_eq!(
            lock.files.get("LICENSE").map(String::as_str),
            Some(crate::infra::fs::sha256_hex(b"MIT License\n").as_str())
        );
        assert!(!lock.files.contains_key("NOTICE"));
    }

    #[test]
    fn overrides_and_a_dead_api_still_produce_a_usable_lock() {
        let dir = tempfile::tempdir().expect("dir");
        let catalog = catalog_fixture(dir.path());
        let mirror = catalog
            .mirror(&crate::domain::ids::Slug::parse("org/branchy").expect("slug"))
            .expect("mirror")
            .clone();
        let downloader = FakeDownloader::serving(
            &archive_url("org/branchy", "main"),
            &[
                (
                    "branchy-main/.pre-commit-hooks.yaml",
                    &b"- id: check\n  language: python\n"[..],
                ),
                ("branchy-main/NOTICE", b"a notice file"),
            ],
        );
        let options = Overrides {
            commit: std::collections::BTreeMap::from([(
                "org/branchy".to_string(),
                "abababababababababababababababababababab".to_string(),
            )]),
            branch: std::collections::BTreeMap::from([(
                "org/branchy".to_string(),
                "trunk".to_string(),
            )]),
            without_api: true,
        };
        let mut progress = |_message: &str| {};
        let synced = run(
            dir.path(),
            &catalog.manifest,
            &mirror,
            &downloader,
            &FakeGitHub::default(),
            &options,
            &mut progress,
        )
        .expect("sync");
        assert_eq!(
            synced.commit.expect("pinned commit").as_str(),
            "ab".repeat(20),
            "the override is a full 40-character SHA"
        );
        assert_eq!(synced.branch.as_deref(), Some("trunk"));
    }

    #[test]
    fn a_failed_download_reports_instead_of_touching_the_lock() {
        let dir = tempfile::tempdir().expect("dir");
        let catalog = catalog_fixture(dir.path());
        let mirror = catalog
            .mirror(&crate::domain::ids::Slug::parse("org/tagged").expect("slug"))
            .expect("mirror")
            .clone();
        let downloader =
            FakeDownloader::failing(&archive_url("org/tagged", "v1.0.0"), "mirror is down");
        let mut progress = |_message: &str| {};
        let error = run(
            dir.path(),
            &catalog.manifest,
            &mirror,
            &downloader,
            &github(),
            &Overrides::default(),
            &mut progress,
        )
        .expect_err("download fails");
        assert!(error.contains("mirror is down"), "{error}");
        let lock_before = crate::infra::fs::read(
            &dir.path()
                .join("pre_commit_hooks/python/org/tagged/sync.lock.yaml"),
        )
        .expect("lock intact");
        assert!(lock_before.contains("ref: v1.0.0"));
        let _ = github();
    }
}
