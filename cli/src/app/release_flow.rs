//! Pull Request finalization (`Finalize branch`) and Mode 4B CalVer release
//! orchestration (`Generate Release`).

use std::path::Path;

use chrono::NaiveDate;

use crate::domain::release::{
    CalVer, CatalogCommit, is_work_branch, merge_commit_subject, pr_title, prepend_changelog,
    render_changelog_section, render_pr_body, render_release_notes,
};
use crate::infra::fs as files;
use crate::infra::git::GitOps;
use crate::infra::github::{GitHubApi, Mergeability, PullRequest};

/// Prepared plan for `Finalize branch` (`harness-tui pr`), used by `--dry-run`
/// and the TUI confirmation preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrPlan {
    pub branch: String,
    pub commit_subjects: Vec<String>,
    pub title: String,
    pub body: String,
    pub existing_pr: Option<PullRequest>,
}

/// Result of executing a [`PrPlan`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrOutcome {
    pub number: u64,
    pub url: String,
    pub updated_existing: bool,
}

/// Prepared plan for `Generate Release` (`harness-tui release`), used by
/// `--dry-run` and the TUI scrollable confirmation preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleasePlan {
    pub pr: PullRequest,
    pub version: CalVer,
    pub commit_subjects: Vec<String>,
    pub changelog_section: String,
    pub release_notes: String,
}

/// Result of executing a Mode 4B [`ReleasePlan`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseOutcome {
    pub version: CalVer,
    pub pr_number: u64,
    pub merge_sha: String,
    pub release_url: String,
    pub approved: bool,
}

/// Builds the previewable [`PrPlan`] for the active `feat/*` branch without mutating Git/GitHub.
pub fn plan_pr(root: &Path, git: &dyn GitOps, github: &dyn GitHubApi) -> Result<PrPlan, String> {
    if git.is_dirty(root)? {
        return Err(
            "working tree has uncommitted changes; commit or clean them before finalizing the branch"
                .to_string(),
        );
    }
    let branch = git.current_branch(root)?;
    if !is_work_branch(&branch) {
        return Err(format!(
            "`Finalize branch` requires an active `feat/*` work branch (currently on `{branch}`)"
        ));
    }
    let commit_subjects = git.commit_subjects_since(root, "main")?;
    if commit_subjects.is_empty() {
        return Err(format!("`{branch}` has no commits ahead of `main`"));
    }

    let existing_pr = github.find_open_pr(root, &branch, "main")?;
    let title = pr_title(&branch);
    let body = render_pr_body(&branch, &commit_subjects);

    Ok(PrPlan {
        branch,
        commit_subjects,
        title,
        body,
        existing_pr,
    })
}

/// Pushes the `feat/*` branch and opens—or idempotently updates—the Pull Request targeting `main`.
pub fn execute_pr(
    root: &Path,
    plan: &PrPlan,
    git: &dyn GitOps,
    github: &dyn GitHubApi,
    progress: &mut dyn FnMut(&str),
) -> Result<PrOutcome, String> {
    progress(&format!("pushing `{}` to origin...", plan.branch));
    git.push_branch(root, &plan.branch)?;

    if let Some(existing) = &plan.existing_pr {
        progress(&format!("updating existing PR #{}...", existing.number));
        let url = github.edit_pr(root, existing.number, &plan.title, &plan.body)?;
        Ok(PrOutcome {
            number: existing.number,
            url: if url.is_empty() {
                existing.url.clone()
            } else {
                url
            },
            updated_existing: true,
        })
    } else {
        progress("creating pull request against `main`...");
        let created = github.create_pr(root, "main", &plan.branch, &plan.title, &plan.body)?;
        Ok(PrOutcome {
            number: created.number,
            url: created.url,
            updated_existing: false,
        })
    }
}

/// Lists open Pull Requests targeting `main`.
pub fn open_release_prs(root: &Path, github: &dyn GitHubApi) -> Result<Vec<PullRequest>, String> {
    github.open_prs(root, "main")
}

/// Validates a selected open PR, checks conflict state, computes `vYYYY.MM.DD.N` on `main`, and
/// prepares the rendered `CHANGELOG.md` and release notes preview.
pub fn plan_release(
    root: &Path,
    pr_number: u64,
    today: NaiveDate,
    git: &dyn GitOps,
    github: &dyn GitHubApi,
) -> Result<ReleasePlan, String> {
    if git.is_dirty(root)? {
        return Err(
            "working tree has uncommitted changes; clean or commit them before generating a release"
                .to_string(),
        );
    }

    let pr = github.pr_details(root, pr_number)?;
    if pr.base_ref != "main" {
        return Err(format!(
            "PR #{pr_number} targets `{}` instead of `main`",
            pr.base_ref
        ));
    }
    if pr.mergeable == Mergeability::Conflicting {
        return Err(format!(
            "PR #{pr_number} (`{}`) has merge conflicts with `main`; resolve conflicts first",
            pr.head_ref
        ));
    }

    let existing_tags = git.tags(root)?;
    let version = CalVer::next_for_date(today, &existing_tags);

    let commit_subjects = if !pr.commit_subjects.is_empty() {
        pr.commit_subjects.clone()
    } else {
        git.commit_subjects_since(root, "main")?
    };

    let changelog_section = render_changelog_section(&version, &commit_subjects);
    let release_notes = render_release_notes(&version, &commit_subjects);

    Ok(ReleasePlan {
        pr,
        version,
        commit_subjects,
        changelog_section,
        release_notes,
    })
}

/// Executes Mode 4B release:
/// 1. Checks out the PR's head branch.
/// 2. Updates `CHANGELOG.md` and commits `chore(release): vYYYY.MM.DD.N`.
/// 3. Pushes the changelog commit to the PR branch.
/// 4. Approves the PR when authored by a different GitHub user.
/// 5. Merges via merge commit (`--merge --delete-branch --match-head-commit`).
/// 6. Syncs local `main`, tags and creates GitHub Release Notes on `main`.
pub fn execute_release(
    root: &Path,
    plan: &ReleasePlan,
    git: &dyn GitOps,
    github: &dyn GitHubApi,
    progress: &mut dyn FnMut(&str),
) -> Result<ReleaseOutcome, String> {
    progress(&format!("checking out `{}`...", plan.pr.head_ref));
    git.checkout_pr_branch(root, &plan.pr.head_ref)?;

    let changelog_path = root.join("CHANGELOG.md");
    let existing = std::fs::read_to_string(&changelog_path).ok();
    let updated_changelog =
        prepend_changelog(existing.as_deref(), &plan.version, &plan.commit_subjects);
    files::write_atomic(&changelog_path, &updated_changelog).map_err(|e| e.to_string())?;

    let commit_subject = CatalogCommit::Release {
        version: plan.version,
    }
    .subject();
    progress(&format!("committing CHANGELOG.md (`{commit_subject}`)..."));
    let changelog_head_sha =
        git.stage_and_commit(root, &["CHANGELOG.md".to_string()], &commit_subject)?;

    progress(&format!("pushing `{}`...", plan.pr.head_ref));
    git.push_branch(root, &plan.pr.head_ref)?;

    let viewer = github.viewer_login(root).unwrap_or_default();
    let approved = if !viewer.is_empty() && !plan.pr.author.is_empty() && viewer != plan.pr.author {
        progress(&format!("approving PR #{}...", plan.pr.number));
        github.approve_pr(root, plan.pr.number)?;
        true
    } else {
        false
    };

    let merge_subject = merge_commit_subject(&plan.version, plan.pr.number);
    progress(&format!(
        "merging PR #{} into `main` and deleting remote `{}`...",
        plan.pr.number, plan.pr.head_ref
    ));
    github.merge_pr(root, plan.pr.number, &changelog_head_sha, &merge_subject)?;

    progress("syncing local `main`...");
    let merge_sha = git.sync_main(root)?;

    let tag_name = plan.version.to_string();
    progress(&format!("creating tag `{tag_name}` and GitHub Release..."));
    let release_url =
        github.create_release(root, &tag_name, &merge_sha, &tag_name, &plan.release_notes)?;
    let _ = git.tags(root);

    Ok(ReleaseOutcome {
        version: plan.version,
        pr_number: plan.pr.number,
        merge_sha,
        release_url,
        approved,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::testing::fakes::FakeGitHub;
    use crate::infra::git::FakeGit;

    fn dec2() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 2).unwrap()
    }

    #[test]
    fn finalize_branch_opens_pr_and_updates_existing_pr_idempotently() {
        let dir = tempfile::tempdir().unwrap();
        let git = FakeGit::new("feat/20261202");
        git.stage_and_commit(dir.path(), &[], "feat(mirror): add a/b@v1.0.0")
            .unwrap();
        let github = FakeGitHub::default().with_viewer("alice");

        // First run opens a new PR.
        let plan1 = plan_pr(dir.path(), &git, &github).unwrap();
        assert!(plan1.existing_pr.is_none());
        let out1 = execute_pr(dir.path(), &plan1, &git, &github, &mut |_| {}).unwrap();
        assert!(!out1.updated_existing);
        assert_eq!(out1.number, 10);

        // Add one more commit on the same branch and finalize again -> edits PR #10!
        git.stage_and_commit(
            dir.path(),
            &[],
            "feat(mirror): bump c/d from v1.0.0 to v1.1.0",
        )
        .unwrap();
        let plan2 = plan_pr(dir.path(), &git, &github).unwrap();
        assert_eq!(plan2.existing_pr.as_ref().map(|p| p.number), Some(10));
        let out2 = execute_pr(dir.path(), &plan2, &git, &github, &mut |_| {}).unwrap();
        assert!(out2.updated_existing);
        assert_eq!(out2.number, 10);
        assert!(plan2.body.contains("2 commits"));
    }

    #[test]
    fn release_blocks_conflicting_pr_before_touching_changelog() {
        let dir = tempfile::tempdir().unwrap();
        let git = FakeGit::new("main");
        let github = FakeGitHub::default().with_pr(PullRequest {
            number: 22,
            title: "chore(catalog): updates from feat/20261202".to_string(),
            head_ref: "feat/20261202".to_string(),
            base_ref: "main".to_string(),
            head_sha: String::new(),
            author: "bob".to_string(),
            mergeable: Mergeability::Conflicting,
            url: "https://example.com/pull/22".to_string(),
            commit_subjects: vec!["feat(mirror): remove a/b".to_string()],
        });

        let err = plan_release(dir.path(), 22, dec2(), &git, &github).unwrap_err();
        assert!(err.contains("merge conflicts"));
        assert!(!dir.path().join("CHANGELOG.md").exists());
    }

    #[test]
    fn release_mode_4b_skips_self_approval_increments_calver_and_returns_to_main() {
        let dir = tempfile::tempdir().unwrap();
        let git = FakeGit::new("feat/20261202");
        git.with_state(|s| {
            s.tags = vec!["v2026.12.02.1".to_string()];
            s.main_sha = "main999900000000000000000000000000000000".to_string();
        });
        let github = FakeGitHub::default()
            .with_viewer("alice")
            .with_pr(PullRequest {
                number: 30,
                title: "chore(catalog): updates from feat/20261202".to_string(),
                head_ref: "feat/20261202".to_string(),
                base_ref: "main".to_string(),
                head_sha: String::new(), // empty in FakeGitHub skips pre-push mismatch
                author: "alice".to_string(), // same as viewer -> must NOT call approve_pr!
                mergeable: Mergeability::Mergeable,
                url: "https://example.com/pull/30".to_string(),
                commit_subjects: vec![
                    "feat(mirror): bump astral-sh/ruff-pre-commit from v0.17.6 to v0.18.0"
                        .to_string(),
                ],
            });

        let plan = plan_release(dir.path(), 30, dec2(), &git, &github).unwrap();
        assert_eq!(plan.version.to_string(), "v2026.12.02.2");

        let outcome = execute_release(dir.path(), &plan, &git, &github, &mut |_| {}).unwrap();
        assert!(!outcome.approved, "self-authored PR skips self-approval");
        assert_eq!(outcome.version.to_string(), "v2026.12.02.2");
        assert_eq!(git.current_branch(dir.path()).unwrap(), "main");

        let changelog = std::fs::read_to_string(dir.path().join("CHANGELOG.md")).unwrap();
        assert!(changelog.contains("## [v2026.12.02.2] - 2026-12-02"));
        assert!(changelog.contains("astral-sh/ruff-pre-commit"));

        let wf = github.workflow.lock().unwrap();
        assert!(wf.approved.is_empty());
        assert_eq!(wf.merged.len(), 1);
        assert_eq!(wf.merged[0].0, 30);
        assert_eq!(wf.merged[0].2, "chore(release): v2026.12.02.2 (#30)");
        assert_eq!(wf.created_releases.len(), 1);
        assert_eq!(wf.created_releases[0].0, "v2026.12.02.2");
        assert_eq!(wf.created_releases[0].1, outcome.merge_sha);
    }

    #[test]
    fn release_approves_pr_when_authored_by_another_user() {
        let dir = tempfile::tempdir().unwrap();
        let git = FakeGit::new("main");
        let github = FakeGitHub::default()
            .with_viewer("reviewer")
            .with_pr(PullRequest {
                number: 31,
                title: "chore(catalog): updates from feat/20261202".to_string(),
                head_ref: "feat/20261202".to_string(),
                base_ref: "main".to_string(),
                head_sha: String::new(),
                author: "contributor".to_string(),
                mergeable: Mergeability::Mergeable,
                url: "https://example.com/pull/31".to_string(),
                commit_subjects: vec!["feat(mirror): add a/b@v1.0.0".to_string()],
            });

        let plan = plan_release(dir.path(), 31, dec2(), &git, &github).unwrap();
        let outcome = execute_release(dir.path(), &plan, &git, &github, &mut |_| {}).unwrap();
        assert!(outcome.approved);
        assert_eq!(github.workflow.lock().unwrap().approved, vec![31]);
    }
}
