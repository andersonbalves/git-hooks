//! Pull Request finalization (`Finalize branch`) and Mode 4B CalVer release
//! orchestration (`Generate Release`).

use std::path::Path;

use chrono::NaiveDate;

use crate::domain::release::{
    CalVer, CatalogCommit, is_work_branch, merge_commit_subject, parse_merge_commit_subject,
    pr_title, prepend_changelog, render_changelog_section, render_pr_body, render_release_notes,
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
    /// Set when the PR is already merged and only the tag and GitHub Release are missing.
    pub merged_sha: Option<String>,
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

/// The version a branch would release as. A failed earlier run may have left its release commit
/// on the branch: that version is kept until it is tagged.
fn release_version(commit_subjects: &[String], tags: &[String], today: NaiveDate) -> CalVer {
    commit_subjects
        .iter()
        .rev()
        .find_map(|subject| match CatalogCommit::parse_subject(subject) {
            Some(CatalogCommit::Release { version }) => Some(version),
            _ => None,
        })
        .filter(|version| !tags.contains(&version.to_string()))
        .unwrap_or_else(|| CalVer::next_for_date(today, tags))
}

/// Where the current batch stands between the first commit and the published release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseOverview {
    pub branch: String,
    pub dirty: bool,
    /// Commits ahead of `main`, oldest first; the last `unpushed` are only local.
    pub commits: Vec<String>,
    pub unpushed: usize,
    pub open_prs: Vec<PullRequest>,
    /// A release merged into `main` but never tagged, with its PR.
    pub unfinished: Option<(CalVer, u64)>,
    pub version: CalVer,
    /// Empty when there is nothing to release yet.
    pub changelog: String,
    pub github_error: Option<String>,
}

/// The one action that moves the batch forward.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NextStep {
    CommitPending,
    PublishUnfinished,
    FinalizeBranch,
    Release(u64),
    ChooseRelease,
    Blocked(String),
    Nothing,
}

impl ReleaseOverview {
    /// The open PR of the current branch.
    pub fn pr(&self) -> Option<&PullRequest> {
        self.open_prs.iter().find(|pr| pr.head_ref == self.branch)
    }

    pub fn next_step(&self) -> NextStep {
        let on_work_branch = is_work_branch(&self.branch);
        if !on_work_branch
            && !matches!(self.branch.as_str(), "main" | "master")
            && self.open_prs.is_empty()
            && self.unfinished.is_none()
        {
            return NextStep::Blocked(format!(
                "`{}` is not a release branch; switch to `main` or `feat/*`",
                self.branch
            ));
        }
        if self.dirty {
            return NextStep::CommitPending;
        }
        if self.unfinished.is_some() {
            return NextStep::PublishUnfinished;
        }
        if on_work_branch {
            if self.commits.is_empty() {
                return NextStep::Nothing;
            }
            if self.unpushed > 0 {
                return NextStep::FinalizeBranch;
            }
        }
        if let Some(error) = &self.github_error {
            return NextStep::Blocked(format!("GitHub did not answer: {error}"));
        }
        let candidate = match (on_work_branch, self.open_prs.as_slice()) {
            (true, _) => match self.pr() {
                Some(pr) => pr,
                None => return NextStep::FinalizeBranch,
            },
            (false, []) => return NextStep::Nothing,
            (false, [only]) => only,
            (false, _) => return NextStep::ChooseRelease,
        };
        match candidate.mergeable {
            Mergeability::Conflicting => NextStep::Blocked(format!(
                "PR #{} conflicts with `main`; resolve the conflicts first",
                candidate.number
            )),
            _ => NextStep::Release(candidate.number),
        }
    }
}

/// Reads the state of the batch. GitHub failures are part of the answer, so the local half
/// stays useful offline.
pub fn overview(
    root: &Path,
    today: NaiveDate,
    git: &dyn GitOps,
    github: &dyn GitHubApi,
) -> Result<ReleaseOverview, String> {
    let branch = git.current_branch(root)?;
    let dirty = git.is_dirty(root)?;
    let tags = git.tags(root)?;
    let (commits, unpushed) = match is_work_branch(&branch) {
        true => (
            git.commit_subjects_since(root, "main")?,
            git.unpushed_count(root, &branch)?,
        ),
        false => (Vec::new(), 0),
    };

    let mut github_error = None;
    let open_prs = github.open_prs(root, "main").unwrap_or_else(|error| {
        github_error = Some(error);
        Vec::new()
    });
    let unfinished = plan_unfinished_release(root, git, github).unwrap_or_else(|error| {
        github_error.get_or_insert(error);
        None
    });
    let subjects = match open_prs.as_slice() {
        [only] if commits.is_empty() => github
            .pr_details(root, only.number)
            .map(|pr| pr.commit_subjects)
            .unwrap_or_default(),
        _ => commits.clone(),
    };
    let version = release_version(&subjects, &tags, today);
    Ok(ReleaseOverview {
        branch,
        dirty,
        commits,
        unpushed,
        open_prs,
        unfinished: unfinished.map(|plan| (plan.version, plan.pr.number)),
        version,
        changelog: match subjects.is_empty() {
            true => String::new(),
            false => render_changelog_section(&version, &subjects),
        },
        github_error,
    })
}

/// Lists open Pull Requests targeting `main`.
pub fn open_release_prs(root: &Path, github: &dyn GitHubApi) -> Result<Vec<PullRequest>, String> {
    github.open_prs(root, "main")
}

/// Finds a release that was merged into `main` but never tagged, because an earlier run failed
/// in between. Only the newest release merge counts, so old deleted tags are left alone.
pub fn plan_unfinished_release(
    root: &Path,
    git: &dyn GitOps,
    github: &dyn GitHubApi,
) -> Result<Option<ReleasePlan>, String> {
    let tags = git.tags(root)?;
    let latest = git
        .recent_main_commits(root)?
        .into_iter()
        .find_map(|(sha, subject)| parse_merge_commit_subject(&subject).map(|found| (sha, found)));
    let Some((sha, (version, pr_number))) = latest else {
        return Ok(None);
    };
    if tags.contains(&version.to_string()) {
        return Ok(None);
    }
    let pr = github.pr_details(root, pr_number)?;
    let commit_subjects = pr.commit_subjects.clone();
    Ok(Some(ReleasePlan {
        changelog_section: render_changelog_section(&version, &commit_subjects),
        release_notes: render_release_notes(&version, &commit_subjects),
        pr,
        version,
        commit_subjects,
        merged_sha: Some(sha),
    }))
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

    // An untagged release would hand its version out twice, so it goes first.
    if let Some(unfinished) = plan_unfinished_release(root, git, github)? {
        if unfinished.pr.number == pr_number {
            return Ok(unfinished);
        }
        return Err(format!(
            "release {} was merged but never published; finish it first with \
             `harness-tui release --pr {}`",
            unfinished.version, unfinished.pr.number
        ));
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

    let commit_subjects = if !pr.commit_subjects.is_empty() {
        pr.commit_subjects.clone()
    } else {
        git.commit_subjects_since(root, "main")?
    };

    let existing_tags = git.tags(root)?;
    let version = release_version(&commit_subjects, &existing_tags, today);

    let changelog_section = render_changelog_section(&version, &commit_subjects);
    let release_notes = render_release_notes(&version, &commit_subjects);

    Ok(ReleasePlan {
        pr,
        version,
        commit_subjects,
        changelog_section,
        release_notes,
        merged_sha: None,
    })
}

/// Executes Mode 4B release:
/// 1. Checks out the PR's head branch.
/// 2. Updates `CHANGELOG.md` and commits `chore(release): vYYYY.MM.DD.N`.
/// 3. Pushes the changelog commit to the PR branch.
/// 4. Approves the PR when authored by a different GitHub user.
/// 5. Merges via merge commit (`--merge --delete-branch --match-head-commit`).
/// 6. Syncs local `main`, tags and creates GitHub Release Notes on `main`.
///
/// Every step can fail and be retried: planning again reuses the release commit already on the
/// branch, and a merged but untagged release skips straight to step 6.
pub fn execute_release(
    root: &Path,
    plan: &ReleasePlan,
    git: &dyn GitOps,
    github: &dyn GitHubApi,
    progress: &mut dyn FnMut(&str),
) -> Result<ReleaseOutcome, String> {
    if git.is_dirty(root)? {
        return Err("working tree has uncommitted changes; commit or clean them first".to_string());
    }

    let approved = match plan.merged_sha {
        Some(_) => false,
        None => merge_release_pr(root, plan, git, github, progress)?,
    };

    progress("syncing local `main`...");
    let main_sha = git.sync_main(root)?;
    let merge_sha = plan.merged_sha.clone().unwrap_or(main_sha);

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

/// Steps 1-5 of [`execute_release`]. Returns whether the PR was approved here.
fn merge_release_pr(
    root: &Path,
    plan: &ReleasePlan,
    git: &dyn GitOps,
    github: &dyn GitHubApi,
    progress: &mut dyn FnMut(&str),
) -> Result<bool, String> {
    progress(&format!("checking out `{}`...", plan.pr.head_ref));
    git.checkout_pr_branch(root, &plan.pr.head_ref)?;

    let head_sha = commit_and_push_changelog(root, plan, git, progress)?;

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
    github.merge_pr(root, plan.pr.number, &head_sha, &merge_subject)?;
    Ok(approved)
}

/// Commits and pushes the changelog, undoing its own commit when either step fails so a retry
/// starts clean. Returns the head to merge; an up-to-date changelog needs no new commit.
fn commit_and_push_changelog(
    root: &Path,
    plan: &ReleasePlan,
    git: &dyn GitOps,
    progress: &mut dyn FnMut(&str),
) -> Result<String, String> {
    let path = root.join("CHANGELOG.md");
    let existing = std::fs::read_to_string(&path).ok();
    let updated = prepend_changelog(existing.as_deref(), &plan.version, &plan.commit_subjects);
    if existing.as_ref() == Some(&updated) {
        return git.head_sha(root);
    }
    files::write_atomic(&path, &updated).map_err(|e| e.to_string())?;

    let subject = CatalogCommit::Release {
        version: plan.version,
    }
    .subject();
    progress(&format!("committing CHANGELOG.md (`{subject}`)..."));
    let sha = match git.stage_and_commit(root, &["CHANGELOG.md".to_string()], &subject) {
        Ok(sha) => sha,
        Err(error) => {
            let unstaged = git.unstage(root, "CHANGELOG.md");
            let restored = match &existing {
                Some(text) => files::write_atomic(&path, text).map_err(|e| e.to_string()),
                None => std::fs::remove_file(&path).map_err(|e| e.to_string()),
            };
            return Err(match unstaged.and(restored) {
                Ok(()) => error,
                Err(cleanup) => format!("{error}\nCHANGELOG.md was left modified: {cleanup}"),
            });
        }
    };

    progress(&format!("pushing `{}`...", plan.pr.head_ref));
    if let Err(error) = git.push_branch(root, &plan.pr.head_ref) {
        return Err(match git.reset_last_commit(root) {
            Ok(()) => error,
            Err(cleanup) => format!("{error}\nthe release commit was left unpushed: {cleanup}"),
        });
    }
    Ok(sha)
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

    fn release_pr() -> PullRequest {
        PullRequest {
            number: 40,
            title: "chore(catalog): updates from feat/20261202".to_string(),
            head_ref: "feat/20261202".to_string(),
            base_ref: "main".to_string(),
            head_sha: String::new(),
            author: "alice".to_string(),
            mergeable: Mergeability::Mergeable,
            url: "https://example.com/pull/40".to_string(),
            commit_subjects: vec!["feat(mirror): add a/b@v1.0.0".to_string()],
        }
    }

    #[test]
    fn failed_merge_resumes_with_the_same_version_and_a_single_changelog_commit() {
        let dir = tempfile::tempdir().unwrap();
        let git = FakeGit::new("main");
        let mut github = FakeGitHub::default()
            .with_viewer("alice")
            .with_pr(release_pr())
            .unreachable("merge", "review required");

        let plan = plan_release(dir.path(), 40, dec2(), &git, &github).unwrap();
        let error = execute_release(dir.path(), &plan, &git, &github, &mut |_| {}).unwrap_err();
        assert_eq!(error, "review required");
        assert_eq!(git.with_state(|s| s.commits.len()), 1);

        // GitHub now lists the pushed release commit; the retry happens a day later.
        github.failing.clear();
        github.workflow.lock().unwrap().prs[0]
            .commit_subjects
            .push("chore(release): v2026.12.02.1".to_string());
        let dec3 = dec2().succ_opt().unwrap();
        let plan = plan_release(dir.path(), 40, dec3, &git, &github).unwrap();
        assert_eq!(plan.version.to_string(), "v2026.12.02.1");
        let head = git.head_sha(dir.path()).unwrap();
        execute_release(dir.path(), &plan, &git, &github, &mut |_| {}).unwrap();
        let wf = github.workflow.lock().unwrap();
        assert_eq!(wf.merged[0].1, head, "no second changelog commit");
        assert_eq!(wf.created_releases[0].0, "v2026.12.02.1");
    }

    #[test]
    fn failed_push_undoes_the_changelog_commit() {
        let dir = tempfile::tempdir().unwrap();
        let git = FakeGit::new("main");
        git.with_state(|s| s.push_error = Some("rejected".to_string()));
        let github = FakeGitHub::default().with_pr(release_pr());
        let plan = plan_release(dir.path(), 40, dec2(), &git, &github).unwrap();
        let error = execute_release(dir.path(), &plan, &git, &github, &mut |_| {}).unwrap_err();
        assert_eq!(error, "rejected");
        assert!(git.with_state(|s| s.commits.is_empty()));
        assert!(github.workflow.lock().unwrap().merged.is_empty());
    }

    #[test]
    fn merged_but_unpublished_release_is_finished_before_any_other() {
        let dir = tempfile::tempdir().unwrap();
        let git = FakeGit::new("main");
        let mut github = FakeGitHub::default()
            .with_viewer("alice")
            .with_pr(release_pr())
            .with_pr(PullRequest {
                number: 41,
                ..release_pr()
            })
            .unreachable("release", "HTTP 502");
        let plan = plan_release(dir.path(), 40, dec2(), &git, &github).unwrap();
        execute_release(dir.path(), &plan, &git, &github, &mut |_| {}).unwrap_err();

        github.failing.clear();
        git.with_state(|s| {
            s.main_commits = vec![
                ("later".to_string(), "chore: unrelated".to_string()),
                (
                    "merge40".to_string(),
                    "chore(release): v2026.12.02.1 (#40)".to_string(),
                ),
            ];
        });
        let error = plan_release(dir.path(), 41, dec2(), &git, &github).unwrap_err();
        assert!(error.contains("--pr 40"), "{error}");

        let plan = plan_release(dir.path(), 40, dec2(), &git, &github).unwrap();
        let outcome = execute_release(dir.path(), &plan, &git, &github, &mut |_| {}).unwrap();
        assert_eq!(outcome.merge_sha, "merge40");
        assert_eq!(github.workflow.lock().unwrap().merged.len(), 1);

        git.with_state(|s| s.tags = vec!["v2026.12.02.1".to_string()]);
        assert_eq!(
            plan_unfinished_release(dir.path(), &git, &github).unwrap(),
            None
        );
    }

    #[test]
    fn overview_walks_the_batch_one_step_at_a_time() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let git = FakeGit::new("feat/20261202");
        let github = FakeGitHub::default().with_viewer("alice");
        let step = |github: &FakeGitHub| {
            overview(root, dec2(), &git, github)
                .expect("overview")
                .next_step()
        };

        assert_eq!(step(&github), NextStep::Nothing);
        git.with_state(|s| s.dirty = true);
        assert_eq!(step(&github), NextStep::CommitPending);
        git.stage_and_commit(root, &[], "feat(mirror): add a/b@v1.0.0")
            .unwrap();
        assert_eq!(step(&github), NextStep::FinalizeBranch);

        let plan = plan_pr(root, &git, &github).unwrap();
        execute_pr(root, &plan, &git, &github, &mut |_| {}).unwrap();
        assert_eq!(step(&github), NextStep::Release(10));
        let seen = overview(root, dec2(), &git, &github).unwrap();
        assert_eq!(seen.version.to_string(), "v2026.12.02.1");
        assert!(seen.changelog.contains("a/b"));

        // A commit on top of the open PR has to be pushed before releasing.
        git.stage_and_commit(root, &[], "feat(mirror): remove c/d")
            .unwrap();
        assert_eq!(step(&github), NextStep::FinalizeBranch);
        git.push_branch(root, "feat/20261202").unwrap();
        github.workflow.lock().unwrap().prs[0].mergeable = Mergeability::Conflicting;
        assert!(matches!(step(&github), NextStep::Blocked(_)));

        git.with_state(|s| s.branch = "feature/other".to_string());
        github.workflow.lock().unwrap().prs.clear();
        assert!(matches!(step(&github), NextStep::Blocked(_)));
    }
}
