//! The doctor: everything `verify` checks plus environment and freshness.

use std::path::Path;

use crate::domain::catalog::Catalog;
use crate::domain::finding::{Code, Finding, Severity, Subject, sort};
use crate::infra::github::GitHubApi;
use crate::infra::process;

/// How stale a sync may be before the doctor says so.
const STALE_AFTER_DAYS: i64 = 90;

/// Runs the offline checks. `check` already covers rules and checksums; this
/// adds what only makes sense for a human reading a report.
pub fn run(root: &Path, catalog: &Catalog) -> Vec<Finding> {
    let mut findings =
        crate::app::verify::check(root, catalog, &crate::app::verify::Options::default()).findings;

    for dir in crate::infra::fs::empty_dirs(root, &catalog.config.source_root).unwrap_or_default() {
        findings.push(
            Finding::warning(
                Code::EmptyDirectory,
                Subject::Path(dir.clone().into()),
                format!("{dir}/ is empty; a leftover of a removed mirror"),
            )
            .with_hint(format!("delete it: rmdir {dir}")),
        );
    }
    findings.extend(catalog.config.placeholder_findings());
    if !process::available("gh") {
        findings.push(
            process::missing_tool(
                "gh",
                "install the GitHub CLI; `check` and `update` talk to the API through it",
            )
            .severed(),
        );
    }
    for mirror in &catalog.mirrors {
        if let Some(lock) = &mirror.lock
            && let Some(synced) = lock.synced
        {
            let age = (chrono::Local::now().date_naive() - synced).num_days();
            if age > STALE_AFTER_DAYS {
                findings.push(
                    Finding::warning(
                        Code::SyncedLongAgo,
                        mirror.slug.clone(),
                        format!("last synced {age} days ago ({synced})"),
                    )
                    .with_hint(format!("run `harness-tui sync {}`", mirror.slug)),
                );
            }
        }
    }
    sort(&mut findings);
    findings
}

/// The fix the doctor can apply on its own: fill missing default branches.
pub fn fix_branches(
    root: &Path,
    catalog: &Catalog,
    github: &dyn GitHubApi,
    progress: &mut dyn FnMut(&str),
) -> Result<Vec<String>, String> {
    let mut fixed = Vec::new();
    for mirror in &catalog.mirrors {
        let needs_branch = mirror
            .lock
            .as_ref()
            .is_some_and(|lock| lock.branch.is_none());
        if !needs_branch {
            continue;
        }
        let info = github
            .repo(mirror.slug.owner(), mirror.slug.repo())
            .map_err(|error| format!("{}: {error}", mirror.slug))?;
        let Some(branch) = info.default_branch else {
            continue;
        };
        let mut lock = mirror.lock.clone().expect("checked above");
        lock.branch = Some(branch.clone());
        let path = root
            .join(&mirror.dir)
            .join(crate::domain::catalog::LOCK_FILE);
        crate::infra::fs::write_atomic(&path, &crate::infra::yaml::emit::lock(&lock))
            .map_err(|error| error.to_string())?;
        progress(&format!("{}: branch set to `{branch}`", mirror.slug));
        fixed.push(mirror.slug.to_string());
    }
    Ok(fixed)
}

/// An unavailable tool is a warning in the doctor, not a failure.
trait Severed {
    fn severed(self) -> Finding;
}

impl Severed for Finding {
    fn severed(self) -> Finding {
        Finding {
            severity: Severity::Warning,
            ..self
        }
    }
}
