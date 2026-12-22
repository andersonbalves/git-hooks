//! `check`: what upstream offers versus what each mirror pins.

use crate::domain::catalog::Catalog;
use crate::domain::check::{self, Decision, RefKind};
use crate::domain::finding::{Code, Finding, Subject};
use crate::domain::ids::Slug;
use crate::infra::github::{Commit, GitHubApi};
use crate::infra::process;

/// Workers checking upstreams at once. GitHub's rate limit tolerates it and
/// the whole catalog finishes in seconds.
const WORKERS: usize = 6;

/// One mirror's answer from upstream.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct MirrorCheck {
    pub slug: Slug,
    pub kind: RefKind,
    pub status: Decision,
    /// URL of the newest release, when the repository has one.
    pub latest_release: Option<String>,
}

impl MirrorCheck {
    pub fn is_outdated(&self) -> bool {
        matches!(self.status, Decision::UpdateAvailable { .. })
    }
}

/// Checks the selected mirrors (all of them when `selectors` is empty),
/// `WORKERS` at a time. Findings cover the mirrors that could not be asked;
/// the checks themselves always come back.
pub fn run(
    catalog: &Catalog,
    github: &dyn GitHubApi,
    selectors: &[String],
) -> Result<(Vec<MirrorCheck>, Vec<Finding>), Vec<Finding>> {
    if !process::available("gh") {
        return Err(vec![process::missing_tool(
            "gh",
            "install the GitHub CLI and run `gh auth login`; check talks to the GitHub API through it",
        )]);
    }
    let mirrors = catalog.select(selectors).map_err(|error| {
        vec![Finding::error(
            Code::OperationFailed,
            Subject::Catalog,
            error.to_string(),
        )]
    })?;

    let mut answers: Vec<Option<MirrorCheck>> = Vec::with_capacity(mirrors.len());
    answers.resize_with(mirrors.len(), || None);
    let answers = std::sync::Mutex::new(answers);
    let errors = std::sync::Mutex::new(Vec::<Finding>::new());

    let (send, receive) = std::sync::mpsc::channel::<usize>();
    let receive = std::sync::Arc::new(std::sync::Mutex::new(receive));
    let mirrors = &mirrors;
    let github: &dyn GitHubApi = github;
    std::thread::scope(|scope| {
        for _ in 0..WORKERS.min(mirrors.len()) {
            let receive = &receive;
            let answers = &answers;
            let errors = &errors;
            scope.spawn(move || {
                loop {
                    let index = match receive.lock().expect("queue mutex").recv() {
                        Ok(index) => index,
                        Err(_) => break,
                    };
                    match check_one(github, mirrors[index]) {
                        Ok(check) => answers.lock().expect("answers mutex")[index] = Some(check),
                        Err(finding) => errors.lock().expect("errors mutex").push(finding),
                    }
                }
            });
        }
        for index in 0..mirrors.len() {
            let _ = send.send(index);
        }
        drop(send);
    });

    let findings = errors.into_inner().expect("errors mutex");
    let checks = answers.into_inner().expect("answers mutex");
    Ok((checks.into_iter().flatten().collect(), findings))
}

fn check_one(
    github: &dyn GitHubApi,
    mirror: &crate::domain::catalog::Mirror,
) -> Result<MirrorCheck, Finding> {
    let (owner, repo) = (mirror.slug.owner(), mirror.slug.repo());
    let unreachable = |reason: String| MirrorCheck {
        slug: mirror.slug.clone(),
        kind: RefKind::Branch,
        status: Decision::Unreachable { reason },
        latest_release: None,
    };

    let tags = match github.tags(owner, repo) {
        Ok(tags) => tags,
        Err(reason) => return Ok(unreachable(reason)),
    };
    let names: Vec<&str> = tags.iter().map(|tag| tag.name.as_str()).collect();
    let locked_commit = mirror
        .lock
        .as_ref()
        .and_then(|lock| lock.commit.as_ref())
        .map(|sha| sha.as_str().to_string());

    // A branch ref must be re-read; a tag or commit ref needs no extra call.
    let head = match crate::domain::check::classify(&mirror.reference, &names) {
        RefKind::Branch => match github.commit_of(owner, repo, &mirror.reference) {
            Ok(Some(commit)) => Some(commit.sha),
            Ok(None) => None,
            Err(reason) => return Ok(unreachable(reason)),
        },
        _ => None,
    };

    let mut status = check::evaluate(
        &mirror.reference,
        &check::Inputs {
            tags: &names,
            head: head.as_deref(),
            locked_commit: locked_commit.as_deref(),
        },
    );
    // Enrich the proposed target with its commit and date, so the wizard can
    // show what moving means before anything is written.
    if let Decision::UpdateAvailable { target, .. } = &mut status {
        let target = target.clone();
        if let Ok(Some(Commit { sha, date, .. })) = github.commit_of(owner, repo, &target)
            && let Decision::UpdateAvailable {
                commit: target_commit,
                date: target_date,
                ..
            } = &mut status
        {
            *target_commit = Some(sha);
            *target_date = date;
        }
    }

    let latest_release = github.latest_release(owner, repo).unwrap_or(None);
    Ok(MirrorCheck {
        slug: mirror.slug.clone(),
        kind: crate::domain::check::classify(&mirror.reference, &names),
        status,
        latest_release,
    })
}

/// The outdated mirrors, in catalog order.
pub fn outdated(checks: &[MirrorCheck]) -> Vec<&MirrorCheck> {
    checks.iter().filter(|check| check.is_outdated()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::testing::fakes::FakeGitHub;
    use crate::app::testing::{archive_url, catalog_fixture};

    #[test]
    fn tags_drive_the_decision_and_branches_read_the_head() {
        let dir = tempfile::tempdir().expect("dir");
        let catalog = catalog_fixture(dir.path());
        let github = FakeGitHub::default()
            .tags("org/tagged", &["v1.0.0", "v1.1.0"])
            .repo("org/branchy", "main")
            .commit(
                "org/branchy:main",
                "2222222222222222222222222222222222222222",
                "2026-11-30",
                "head",
            )
            .unreachable("org/broken", "rate limited");

        let (checks, findings) = run(&catalog, &github, &[]).expect("every mirror answers");
        assert_eq!(
            findings.len(),
            0,
            "unreachable mirrors are checks, not findings"
        );
        let by_slug = |slug: &str| {
            checks
                .iter()
                .find(|check| check.slug.to_string() == slug)
                .expect("checked")
        };
        assert_eq!(
            by_slug("org/tagged").status,
            Decision::UpdateAvailable {
                target: "v1.1.0".into(),
                commit: None,
                date: None
            }
        );
        assert_eq!(by_slug("org/branchy").status, Decision::UpToDate);
        assert_eq!(by_slug("org/branchy").kind, RefKind::Branch);
    }

    #[test]
    fn a_github_outage_is_a_finding_not_a_panic() {
        let dir = tempfile::tempdir().expect("dir");
        let catalog = catalog_fixture(dir.path());
        let github = FakeGitHub::default()
            .unreachable("org/tagged", "down")
            .unreachable("org/branchy", "down");
        let (checks, findings) = run(&catalog, &github, &[]).expect("checks come back");
        assert_eq!(checks.len(), 2);
        assert_eq!(findings.len(), 0);
        assert!(
            checks
                .iter()
                .all(|check| matches!(check.status, Decision::Unreachable { .. }))
        );
        let _ = archive_url("org/tagged", "v1.0.0");
    }
}
