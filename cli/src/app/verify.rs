//! `verify`: everything that must be true for the catalog to be trusted.
//!
//! This is the check meant for a pre-commit hook: it is offline, fast, and
//! reads only the working tree. It answers one question: "is what is on disk
//! exactly what the manifest, the locks and the rules say it should be?"

use std::io;
use std::path::Path;

use crate::domain::catalog::Catalog;
use crate::domain::finding::{Code, Finding, Severity, Subject, sort};
use crate::domain::policy;

use super::{build, load, profiles};

/// What `verify` looks at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Options {
    /// Warnings fail too.
    pub strict: bool,
    /// Skip the "generated files are up to date" check.
    pub skip_generated: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    /// Sorted: errors first.
    pub findings: Vec<Finding>,
    pub mirrors: usize,
    pub hooks: usize,
    /// Files whose sha256 was compared against a lock.
    pub verified_files: usize,
}

impl Report {
    pub fn errors(&self) -> Vec<&Finding> {
        self.findings
            .iter()
            .filter(|finding| finding.severity == Severity::Error)
            .collect()
    }

    pub fn warnings(&self) -> Vec<&Finding> {
        self.findings
            .iter()
            .filter(|finding| finding.severity == Severity::Warning)
            .collect()
    }

    /// Whether `verify` passes under `options`.
    pub fn passes(&self, options: &Options) -> bool {
        match options.strict {
            true => self.findings.is_empty(),
            false => self.errors().is_empty(),
        }
    }
}

pub fn run(root: &Path, options: &Options) -> Result<Report, load::LoadError> {
    let catalog = load::catalog(root)?;
    Ok(check(root, &catalog, options))
}

/// The checks, over an already loaded catalog.
pub fn check(root: &Path, catalog: &Catalog, options: &Options) -> Report {
    let mut findings = catalog.findings.clone();
    findings.extend(unmanaged_files(root, catalog));
    let mut verified_files = 0;

    for mirror in &catalog.mirrors {
        let Some(lock) = &mirror.lock else {
            continue;
        };
        findings.extend(policy::license_findings(mirror));
        for (name, digest) in &lock.files {
            match std::fs::read(root.join(&mirror.dir).join(name)) {
                Ok(bytes) => {
                    verified_files += 1;
                    if crate::infra::fs::sha256_hex(&bytes) != *digest {
                        findings.push(
                            Finding::error(
                                Code::FileChecksumMismatch,
                                mirror.slug.clone(),
                                format!(
                                    "{name} differs from the upstream copy recorded in the lock \
                                     (mirrors are verbatim; use `pins`/`overrides`, or sync again)"
                                ),
                            )
                            .with_hint(format!("run `harness-tui sync {}`", mirror.slug)),
                        );
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => findings.push(
                    Finding::error(
                        Code::FileMissing,
                        mirror.slug.clone(),
                        format!("{name} is listed in the lock but missing"),
                    )
                    .with_hint(format!("run `harness-tui sync {}`", mirror.slug)),
                ),
                Err(error) => findings.push(Finding::error(
                    Code::FileMissing,
                    mirror.slug.clone(),
                    format!("{name} could not be read: {error}"),
                )),
            }
        }
    }

    let export = policy::export(catalog);
    let hooks = export.len();
    let exported = export.all().map(|(_, hook)| hook.id.as_str()).collect();
    findings.extend(profiles::findings(root, &exported));
    findings.extend(export.findings);

    // Generated files are only meaningful once the catalog itself is sound.
    let has_errors = findings
        .iter()
        .any(|finding| finding.severity == Severity::Error);
    if !(options.skip_generated || has_errors) {
        let license_texts = load::license_texts(root, catalog);
        let generation = build::generate(catalog, &license_texts);
        if generation.errors().is_empty() {
            findings.extend(
                build::stale(root, &generation)
                    .into_iter()
                    .map(|path| {
                        Finding::error(
                            Code::GeneratedOutOfDate,
                            Subject::Path(path.clone().into()),
                            format!("{path} is out of date"),
                        )
                        .with_hint("run `harness-tui build` and commit the result")
                    })
                    .collect::<Vec<_>>(),
            );
        } else {
            findings.extend(generation.findings);
        }
    }

    sort(&mut findings);
    Report {
        findings,
        mirrors: catalog.mirrors.len(),
        hooks,
        verified_files,
    }
}

fn unmanaged_files(root: &Path, catalog: &Catalog) -> Vec<Finding> {
    load::unmanaged_files(root, catalog)
        .into_iter()
        .flat_map(|(slug, names)| {
            names.into_iter().map(move |name| {
                Finding::error(
                    Code::UnexpectedMirroredFile,
                    slug.clone(),
                    format!("{name} looks like mirrored content but is in no lock"),
                )
                .with_hint(format!(
                    "run `harness-tui sync {slug}`, or list it under `extra_files`"
                ))
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::ids::Slug;
    use crate::infra::fs::write_atomic;

    fn root() -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        write_atomic(
            &root.join("catalog.yaml"),
            "owner: ACME\nrepository_url: https://git.example.com/acme/git-hooks\nsource_root: pre_commit_hooks\noutput: .pre-commit-hooks.yaml\ndocs_output: docs/HOOKS.md\n",
        )
        .expect("config");
        write_atomic(
            &root.join("mirrors.yaml"),
            "github_mirror_url: https://mirror.example.com\nmirrors:\n  org/tool:\n    category: python\n    ref: v1.0.0\n    pins:\n      check: tool==1.0.0\n",
        )
        .expect("manifest");
        write_atomic(
            &root.join("pre_commit_hooks/python/originals/.pre-commit-hooks.yaml"),
            "- id: mine\n  language: system\n",
        )
        .expect("originals");
        write_atomic(
            &root.join("pre_commit_hooks/python/org/tool/.pre-commit-hooks.yaml"),
            "- id: check\n  language: python\n- id: docker\n  language: docker\n",
        )
        .expect("mirror hooks");
        write_atomic(
            &root.join("pre_commit_hooks/python/org/tool/LICENSE"),
            "MIT License\n",
        )
        .expect("license");
        dir
    }

    fn lock(hooks_digest: &str) -> String {
        let license_digest = crate::infra::fs::sha256_hex(b"MIT License\n");
        format!(
            "ref: v1.0.0\ncommit: 9026c9127e153371d7a78dfcb0c45ae2046a3d10\nsynced: 2026-11-30\nbranch: main\nlicense: MIT\nfiles:\n  .pre-commit-hooks.yaml: {hooks_digest}\n  LICENSE: {license_digest}\n"
        )
    }

    fn write_lock(root: &Path, hooks: &str) {
        let digest = crate::infra::fs::sha256_hex(hooks.as_bytes());
        write_atomic(
            &root.join("pre_commit_hooks/python/org/tool/sync.lock.yaml"),
            &lock(&digest),
        )
        .expect("lock");
    }

    fn codes(report: &Report) -> Vec<Code> {
        report.findings.iter().map(|finding| finding.code).collect()
    }

    #[test]
    fn a_tampered_mirror_file_is_an_error() {
        let dir = root();
        write_lock(dir.path(), "- id: check\n  language: python\n");
        let report = run(dir.path(), &Options::default()).expect("verify runs");
        assert!(
            codes(&report).contains(&Code::FileChecksumMismatch),
            "{:?}",
            report.findings
        );
        assert!(codes(&report).contains(&Code::RepoDependentLanguage));
        assert!(!report.passes(&Options::default()));
    }

    #[test]
    fn a_sound_catalog_passes_once_generated_and_fails_when_outputs_are_stale() {
        let dir = root();
        write_lock(
            dir.path(),
            "- id: check\n  language: python\n- id: docker\n  language: docker\n",
        );
        let options = Options::default();

        // A mirrored hook that cannot work here must be dropped for the catalog to be sound.
        let manifest = dir.path().join("mirrors.yaml");
        let text = crate::infra::fs::read(&manifest).expect("manifest");
        let text = text.replace("      check: tool==1.0.0\n", "      check: tool==1.0.0\n    drop:\n      - id: docker\n        reason: needs docker\n");
        write_atomic(&manifest, &text).expect("drop docker");

        let stale = run(dir.path(), &options).expect("verify runs");
        assert_eq!(
            codes(&stale),
            [
                Code::GeneratedOutOfDate,
                Code::GeneratedOutOfDate,
                Code::GeneratedOutOfDate
            ]
        );

        let catalog = load::catalog(dir.path()).expect("catalog");
        let generation = build::generate(&catalog, &load::license_texts(dir.path(), &catalog));
        assert!(generation.errors().is_empty(), "{:?}", generation.findings);
        build::write(dir.path(), &generation).expect("build");
        let second = build::write(dir.path(), &generation).expect("build again");
        assert!(second.is_empty(), "unchanged files are not rewritten");

        let fresh = run(dir.path(), &options).expect("verify runs");
        assert!(fresh.findings.is_empty(), "{:?}", fresh.findings);
        assert!(fresh.passes(&options));
        assert_eq!(fresh.hooks, 2);
        assert_eq!(fresh.verified_files, 2);

        write_atomic(
            &dir.path().join(".pre-commit-hooks.yaml"),
            "# edited by hand\n",
        )
        .expect("edit");
        assert!(
            codes(&run(dir.path(), &options).expect("verify")).contains(&Code::GeneratedOutOfDate)
        );
        let skip = Options {
            skip_generated: true,
            ..options
        };
        assert!(run(dir.path(), &skip).expect("verify").findings.is_empty());
    }

    #[test]
    fn a_mirror_declared_but_never_synced_reports_what_to_run() {
        let dir = root();
        let report = run(dir.path(), &Options::default()).expect("verify runs");
        let slugs = Slug::parse("org/tool").unwrap();
        assert!(report.findings.iter().any(|finding| {
            finding.code == Code::LockMissing
                && finding.subject == Subject::Mirror(slugs.clone())
                && finding.hint.as_deref() == Some("run `harness-tui sync org/tool`")
        }));
    }

    #[test]
    fn an_unmanaged_license_file_in_a_mirror_is_flagged() {
        let dir = root();
        write_lock(
            dir.path(),
            "- id: check\n  language: python\n- id: docker\n  language: docker\n",
        );
        write_atomic(
            &dir.path().join("pre_commit_hooks/python/org/tool/NOTICE"),
            "notice\n",
        )
        .expect("notice");
        let report = run(dir.path(), &Options::default()).expect("verify runs");
        assert!(codes(&report).contains(&Code::UnexpectedMirroredFile));
    }

    #[test]
    fn strict_fails_on_warnings() {
        let report = Report {
            findings: vec![Finding::warning(Code::SyncedLongAgo, "a/b", "old")],
            mirrors: 1,
            hooks: 0,
            verified_files: 0,
        };
        assert!(report.passes(&Options::default()));
        assert!(!report.passes(&Options {
            strict: true,
            skip_generated: false
        }));
    }
}
