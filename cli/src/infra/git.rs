//! Local Git repository operations, executed via the `git` CLI.
//!
//! All calls go through [`process::run`], so prompts and localization are
//! disabled. Use cases depend on [`GitOps`] so unit tests can run against
//! [`FakeGit`] without spawning processes when desired.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Mutex;

use crate::domain::release::is_work_branch;
use crate::infra::process;

/// Operations on the local working repository required by the release workflow.
pub trait GitOps: Send + Sync {
    fn current_branch(&self, root: &Path) -> Result<String, String>;
    fn is_dirty(&self, root: &Path) -> Result<bool, String>;
    fn changed_files(&self, root: &Path) -> Result<Vec<String>, String>;
    fn file_at_head(&self, root: &Path, rel_path: &str) -> Result<Option<String>, String>;
    /// Ensures HEAD is on a `feat/*` branch: reuses current `feat/*`, or creates/switches to
    /// `desired_branch` when on `main`/`master`.
    fn ensure_work_branch(&self, root: &Path, desired_branch: &str) -> Result<String, String>;
    /// Stages `paths` (all changes when empty) and creates a commit, returning the new HEAD SHA.
    fn stage_and_commit(
        &self,
        root: &Path,
        paths: &[String],
        message: &str,
    ) -> Result<String, String>;
    /// Puts `paths` back as they are in `HEAD`, deleting untracked files inside them.
    fn restore_paths(&self, root: &Path, paths: &[&str]) -> Result<(), String>;
    /// Removes `rel_path` from the index, leaving the file on disk alone.
    fn unstage(&self, root: &Path, rel_path: &str) -> Result<(), String>;
    fn head_sha(&self, root: &Path) -> Result<String, String>;
    fn ahead_count(&self, root: &Path, base: &str) -> Result<usize, String>;
    fn commit_subjects_since(&self, root: &Path, base: &str) -> Result<Vec<String>, String>;
    /// How many of the commits ahead of `main` are not on `origin/<branch>` yet.
    fn unpushed_count(&self, root: &Path, branch: &str) -> Result<usize, String>;
    fn is_head_pushed(&self, root: &Path, branch: &str) -> Result<bool, String>;
    fn reset_last_commit(&self, root: &Path) -> Result<(), String>;
    fn push_branch(&self, root: &Path, branch: &str) -> Result<(), String>;
    fn checkout_pr_branch(&self, root: &Path, branch: &str) -> Result<(), String>;
    fn sync_main(&self, root: &Path) -> Result<String, String>;
    /// The latest first-parent commits of `main` as `(sha, subject)`, newest first.
    fn recent_main_commits(&self, root: &Path) -> Result<Vec<(String, String)>, String>;
    fn tags(&self, root: &Path) -> Result<Vec<String>, String>;
}

/// Real `git` subprocess adapter.
#[derive(Debug, Clone, Default)]
pub struct GitCli;

impl GitCli {
    fn git(&self, root: &Path, args: &[&str]) -> Result<String, String> {
        let out = process::run(Some(root), "git", args).map_err(|error| error.to_string())?;
        if !out.ok {
            return Err(format!("git {}: {}", args.join(" "), out.details()));
        }
        Ok(out.stdout)
    }

    fn ref_exists(&self, root: &Path, reference: &str) -> bool {
        process::run(
            Some(root),
            "git",
            &["rev-parse", "--verify", "--quiet", reference],
        )
        .is_ok_and(|out| out.ok)
    }

    fn has_origin(&self, root: &Path) -> bool {
        process::run(Some(root), "git", &["remote", "get-url", "origin"]).is_ok_and(|out| out.ok)
    }

    fn resolve_base(&self, root: &Path, base: &str) -> String {
        let remote_base = format!("origin/{base}");
        if self.ref_exists(root, &remote_base) {
            remote_base
        } else {
            base.to_string()
        }
    }
}

impl GitOps for GitCli {
    fn current_branch(&self, root: &Path) -> Result<String, String> {
        let symbolic = process::run(
            Some(root),
            "git",
            &["symbolic-ref", "--quiet", "--short", "HEAD"],
        )
        .map_err(|error| error.to_string())?;
        if symbolic.ok {
            return Ok(symbolic.stdout.trim().to_string());
        }
        let rev = self.git(root, &["rev-parse", "--short", "HEAD"])?;
        Ok(rev.trim().to_string())
    }

    fn is_dirty(&self, root: &Path) -> Result<bool, String> {
        let out = self.git(root, &["status", "--porcelain"])?;
        Ok(!out.trim().is_empty())
    }

    fn changed_files(&self, root: &Path) -> Result<Vec<String>, String> {
        let mut paths = BTreeSet::new();
        if self.ref_exists(root, "HEAD") {
            let tracked = self.git(root, &["diff", "--name-only", "HEAD"])?;
            for line in tracked.lines().map(str::trim).filter(|l| !l.is_empty()) {
                paths.insert(line.to_string());
            }
        }
        let staged = self.git(root, &["diff", "--cached", "--name-only"])?;
        for line in staged.lines().map(str::trim).filter(|l| !l.is_empty()) {
            paths.insert(line.to_string());
        }
        let untracked = self.git(root, &["ls-files", "--others", "--exclude-standard"])?;
        for line in untracked.lines().map(str::trim).filter(|l| !l.is_empty()) {
            paths.insert(line.to_string());
        }
        Ok(paths.into_iter().collect())
    }

    fn file_at_head(&self, root: &Path, rel_path: &str) -> Result<Option<String>, String> {
        let spec = format!("HEAD:{rel_path}");
        let out = process::run(Some(root), "git", &["show", &spec]).map_err(|e| e.to_string())?;
        if !out.ok {
            return Ok(None);
        }
        Ok(Some(out.stdout))
    }

    fn ensure_work_branch(&self, root: &Path, desired_branch: &str) -> Result<String, String> {
        let current = self.current_branch(root)?;
        if is_work_branch(&current) {
            return Ok(current);
        }
        if current != "main" && current != "master" {
            return Err(format!(
                "current branch `{current}` is neither `main` nor a `feat/*` work branch; \
                 switch to `main` or a `feat/*` branch first"
            ));
        }
        let branch_ref = format!("refs/heads/{desired_branch}");
        if self.has_origin(root) {
            // Offline, the last known `origin/main` is still the best base.
            let _ = self.git(root, &["fetch", "origin", "main"]);
        }
        // A local `main` with commits of its own is kept as the base.
        let remote_main = "refs/remotes/origin/main";
        let behind = self.ref_exists(root, remote_main)
            && self
                .git(root, &["merge-base", "--is-ancestor", "HEAD", remote_main])
                .is_ok();
        let base = match behind {
            true => "origin/main",
            false => "HEAD",
        };
        if self.ref_exists(root, &branch_ref) {
            self.git(root, &["checkout", desired_branch])?;
            // Left over from a batch that was already merged: start from the current `main`.
            if behind && self.ahead_count(root, "main")? == 0 {
                self.git(root, &["merge", "--ff-only", base])?;
            }
        } else {
            self.git(
                root,
                &["checkout", "--no-track", "-b", desired_branch, base],
            )?;
        }
        Ok(desired_branch.to_string())
    }

    fn stage_and_commit(
        &self,
        root: &Path,
        paths: &[String],
        message: &str,
    ) -> Result<String, String> {
        if paths.is_empty() {
            self.git(root, &["add", "-A"])?;
        } else {
            let mut args: Vec<&str> = vec!["add", "-A", "--"];
            args.extend(paths.iter().map(String::as_str));
            self.git(root, &args)?;
        }
        self.git(root, &["commit", "-m", message])?;
        self.head_sha(root)
    }

    fn restore_paths(&self, root: &Path, paths: &[&str]) -> Result<(), String> {
        let mut restore = vec!["restore", "--source=HEAD", "--staged", "--worktree", "--"];
        restore.extend(paths);
        self.git(root, &restore)?;
        let mut clean = vec!["clean", "-fdq", "--"];
        clean.extend(paths);
        self.git(root, &clean)?;
        Ok(())
    }

    fn unstage(&self, root: &Path, rel_path: &str) -> Result<(), String> {
        self.git(root, &["reset", "--quiet", "HEAD", "--", rel_path])?;
        Ok(())
    }

    fn head_sha(&self, root: &Path) -> Result<String, String> {
        Ok(self.git(root, &["rev-parse", "HEAD"])?.trim().to_string())
    }

    fn ahead_count(&self, root: &Path, base: &str) -> Result<usize, String> {
        let resolved = self.resolve_base(root, base);
        if !self.ref_exists(root, &resolved) {
            return Ok(0);
        }
        let range = format!("{resolved}..HEAD");
        let out = self.git(root, &["rev-list", "--count", &range])?;
        out.trim()
            .parse::<usize>()
            .map_err(|error| format!("invalid rev-list count: {error}"))
    }

    fn commit_subjects_since(&self, root: &Path, base: &str) -> Result<Vec<String>, String> {
        let resolved = self.resolve_base(root, base);
        if !self.ref_exists(root, &resolved) {
            return Ok(Vec::new());
        }
        let range = format!("{resolved}..HEAD");
        let out = self.git(root, &["log", "--reverse", "--format=%s", &range])?;
        Ok(out
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_string)
            .collect())
    }

    fn unpushed_count(&self, root: &Path, branch: &str) -> Result<usize, String> {
        let remote_ref = format!("origin/{branch}");
        match self.ref_exists(root, &remote_ref) {
            true => {
                let out = self.git(
                    root,
                    &["rev-list", "--count", &format!("{remote_ref}..HEAD")],
                )?;
                out.trim()
                    .parse()
                    .map_err(|error| format!("invalid rev-list count: {error}"))
            }
            false => self.ahead_count(root, "main"),
        }
    }

    fn is_head_pushed(&self, root: &Path, branch: &str) -> Result<bool, String> {
        let remote_ref = format!("refs/remotes/origin/{branch}");
        if !self.ref_exists(root, &remote_ref) {
            return Ok(false);
        }
        let out = process::run(
            Some(root),
            "git",
            &["merge-base", "--is-ancestor", "HEAD", &remote_ref],
        )
        .map_err(|error| error.to_string())?;
        Ok(out.ok)
    }

    fn reset_last_commit(&self, root: &Path) -> Result<(), String> {
        // `--keep` refuses to overwrite edits made since the last dirty check.
        self.git(root, &["reset", "--keep", "HEAD~1"])?;
        Ok(())
    }

    fn push_branch(&self, root: &Path, branch: &str) -> Result<(), String> {
        self.git(root, &["push", "-u", "origin", branch])?;
        Ok(())
    }

    fn checkout_pr_branch(&self, root: &Path, branch: &str) -> Result<(), String> {
        if self.has_origin(root) {
            self.git(root, &["fetch", "origin", branch])?;
            let remote_ref = format!("origin/{branch}");
            if self.ref_exists(root, &format!("refs/heads/{branch}")) {
                let range = format!("{remote_ref}..{branch}");
                let unpushed = self.git(root, &["rev-list", "--count", &range])?;
                if unpushed.trim() != "0" {
                    return Err(format!(
                        "local `{branch}` has {} commit(s) that are not on origin; \
                         push them with `harness-tui pr` (or drop them) and try again",
                        unpushed.trim()
                    ));
                }
                self.git(root, &["checkout", branch])?;
                self.git(root, &["merge", "--ff-only", &remote_ref])?;
            } else {
                self.git(root, &["checkout", "-b", branch, &remote_ref])?;
            }
        } else {
            self.git(root, &["checkout", branch])?;
        }
        Ok(())
    }

    fn sync_main(&self, root: &Path) -> Result<String, String> {
        if self.has_origin(root) {
            self.git(root, &["fetch", "origin", "main", "--tags"])?;
        }
        self.git(root, &["checkout", "main"])?;
        if self.ref_exists(root, "origin/main") {
            self.git(root, &["merge", "--ff-only", "origin/main"])?;
        }
        self.head_sha(root)
    }

    fn recent_main_commits(&self, root: &Path) -> Result<Vec<(String, String)>, String> {
        let base = self.resolve_base(root, "main");
        if !self.ref_exists(root, &base) {
            return Ok(Vec::new());
        }
        let out = self.git(
            root,
            &["log", "--first-parent", "-n", "50", "--format=%H %s", &base],
        )?;
        Ok(out
            .lines()
            .filter_map(|line| line.split_once(' '))
            .map(|(sha, subject)| (sha.to_string(), subject.to_string()))
            .collect())
    }

    fn tags(&self, root: &Path) -> Result<Vec<String>, String> {
        if self.has_origin(root) {
            let _ = process::run(Some(root), "git", &["fetch", "origin", "--tags", "--quiet"]);
        }
        let out = self.git(root, &["tag", "--list", "v*"])?;
        Ok(out
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_string)
            .collect())
    }
}

/// In-memory test double for [`GitOps`], recording commits, pushes and branch switches.
#[derive(Debug)]
pub struct FakeGitState {
    pub branch: String,
    pub dirty: bool,
    pub changed_files: Vec<String>,
    pub head_files: BTreeMap<String, String>,
    /// Commits ahead of `main`: `(sha, subject)`.
    pub commits: Vec<(String, String)>,
    pub pushed_shas: BTreeSet<String>,
    pub pushed_branches: Vec<String>,
    pub tags: Vec<String>,
    pub main_sha: String,
    /// First-parent history of `main`, newest first: `(sha, subject)`.
    pub main_commits: Vec<(String, String)>,
    /// When set, `push_branch` fails with this message.
    pub push_error: Option<String>,
    pub next_seq: usize,
}

impl Default for FakeGitState {
    fn default() -> Self {
        Self {
            branch: "main".to_string(),
            dirty: false,
            changed_files: Vec::new(),
            head_files: BTreeMap::new(),
            commits: Vec::new(),
            pushed_shas: BTreeSet::new(),
            pushed_branches: Vec::new(),
            tags: Vec::new(),
            main_sha: "0000000000000000000000000000000000000001".to_string(),
            main_commits: Vec::new(),
            push_error: None,
            next_seq: 1,
        }
    }
}

#[derive(Debug, Default)]
pub struct FakeGit {
    state: Mutex<FakeGitState>,
}

impl FakeGit {
    pub fn new(initial_branch: &str) -> Self {
        Self {
            state: Mutex::new(FakeGitState {
                branch: initial_branch.to_string(),
                ..FakeGitState::default()
            }),
        }
    }

    pub fn with_state<R>(&self, f: impl FnOnce(&mut FakeGitState) -> R) -> R {
        let mut guard = self.state.lock().expect("fake git mutex");
        f(&mut guard)
    }
}

impl GitOps for FakeGit {
    fn current_branch(&self, _root: &Path) -> Result<String, String> {
        Ok(self.state.lock().unwrap().branch.clone())
    }

    fn is_dirty(&self, root: &Path) -> Result<bool, String> {
        let state = self.state.lock().unwrap();
        if state.dirty || !state.changed_files.is_empty() {
            return Ok(true);
        }
        if let Some(head_manifest) = state.head_files.get("mirrors.yaml")
            && let Ok(disk_manifest) = std::fs::read_to_string(root.join("mirrors.yaml"))
            && &disk_manifest != head_manifest
        {
            return Ok(true);
        }
        Ok(false)
    }

    fn changed_files(&self, _root: &Path) -> Result<Vec<String>, String> {
        Ok(self.state.lock().unwrap().changed_files.clone())
    }

    fn file_at_head(&self, _root: &Path, rel_path: &str) -> Result<Option<String>, String> {
        Ok(self.state.lock().unwrap().head_files.get(rel_path).cloned())
    }

    fn ensure_work_branch(&self, _root: &Path, desired_branch: &str) -> Result<String, String> {
        let mut state = self.state.lock().unwrap();
        if is_work_branch(&state.branch) {
            return Ok(state.branch.clone());
        }
        if state.branch != "main" && state.branch != "master" {
            return Err(format!(
                "current branch `{}` is neither `main` nor a `feat/*` work branch",
                state.branch
            ));
        }
        state.branch = desired_branch.to_string();
        Ok(state.branch.clone())
    }

    fn stage_and_commit(
        &self,
        root: &Path,
        _paths: &[String],
        message: &str,
    ) -> Result<String, String> {
        let mut state = self.state.lock().unwrap();
        let seq = state.next_seq;
        state.next_seq += 1;
        let sha = format!("{seq:040x}");
        // Snapshot current disk files into head_files so subsequent commits see the new HEAD.
        for rel in ["mirrors.yaml", "CHANGELOG.md"] {
            let p = root.join(rel);
            if let Ok(text) = std::fs::read_to_string(&p) {
                state.head_files.insert(rel.to_string(), text);
            }
        }
        state.commits.push((sha.clone(), message.to_string()));
        state.dirty = false;
        state.changed_files.clear();
        Ok(sha)
    }

    fn restore_paths(&self, root: &Path, paths: &[&str]) -> Result<(), String> {
        let state = self.state.lock().unwrap();
        for path in paths {
            if let Some(text) = state.head_files.get(*path) {
                std::fs::write(root.join(path), text).map_err(|error| error.to_string())?;
            }
        }
        Ok(())
    }

    fn unstage(&self, _root: &Path, _rel_path: &str) -> Result<(), String> {
        Ok(())
    }

    fn head_sha(&self, _root: &Path) -> Result<String, String> {
        let state = self.state.lock().unwrap();
        Ok(state
            .commits
            .last()
            .map(|(sha, _)| sha.clone())
            .unwrap_or_else(|| state.main_sha.clone()))
    }

    fn ahead_count(&self, _root: &Path, _base: &str) -> Result<usize, String> {
        Ok(self.state.lock().unwrap().commits.len())
    }

    fn commit_subjects_since(&self, _root: &Path, _base: &str) -> Result<Vec<String>, String> {
        Ok(self
            .state
            .lock()
            .unwrap()
            .commits
            .iter()
            .map(|(_, subject)| subject.clone())
            .collect())
    }

    fn unpushed_count(&self, _root: &Path, _branch: &str) -> Result<usize, String> {
        let state = self.state.lock().unwrap();
        Ok(state
            .commits
            .iter()
            .filter(|(sha, _)| !state.pushed_shas.contains(sha))
            .count())
    }

    fn is_head_pushed(&self, _root: &Path, _branch: &str) -> Result<bool, String> {
        let state = self.state.lock().unwrap();
        let Some((head_sha, _)) = state.commits.last() else {
            return Ok(true);
        };
        Ok(state.pushed_shas.contains(head_sha))
    }

    fn reset_last_commit(&self, _root: &Path) -> Result<(), String> {
        let mut state = self.state.lock().unwrap();
        if state.commits.pop().is_none() {
            return Err("no commits to reset".to_string());
        }
        Ok(())
    }

    fn push_branch(&self, _root: &Path, branch: &str) -> Result<(), String> {
        let mut state = self.state.lock().unwrap();
        if let Some(error) = &state.push_error {
            return Err(error.clone());
        }
        let shas: Vec<String> = state.commits.iter().map(|(sha, _)| sha.clone()).collect();
        state.pushed_shas.extend(shas);
        state.pushed_branches.push(branch.to_string());
        Ok(())
    }

    fn checkout_pr_branch(&self, _root: &Path, branch: &str) -> Result<(), String> {
        self.state.lock().unwrap().branch = branch.to_string();
        Ok(())
    }

    fn sync_main(&self, _root: &Path) -> Result<String, String> {
        let mut state = self.state.lock().unwrap();
        state.branch = "main".to_string();
        state.commits.clear();
        Ok(state.main_sha.clone())
    }

    fn recent_main_commits(&self, _root: &Path) -> Result<Vec<(String, String)>, String> {
        Ok(self.state.lock().unwrap().main_commits.clone())
    }

    fn tags(&self, _root: &Path) -> Result<Vec<String>, String> {
        Ok(self.state.lock().unwrap().tags.clone())
    }
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    fn init_repo_with_origin() -> (TempDir, std::path::PathBuf) {
        let temp = TempDir::new().expect("tempdir");
        let bare = temp.path().join("origin.git");
        let work = temp.path().join("work");
        std::fs::create_dir_all(&bare).unwrap();
        std::fs::create_dir_all(&work).unwrap();

        assert!(
            process::run(Some(&bare), "git", &["init", "--bare", "-b", "main"])
                .unwrap()
                .ok
        );
        assert!(
            process::run(Some(&work), "git", &["init", "-b", "main"])
                .unwrap()
                .ok
        );
        assert!(
            process::run(Some(&work), "git", &["config", "user.name", "Test"])
                .unwrap()
                .ok
        );
        assert!(
            process::run(
                Some(&work),
                "git",
                &["config", "user.email", "test@example.com"]
            )
            .unwrap()
            .ok
        );
        assert!(
            process::run(
                Some(&work),
                "git",
                &["remote", "add", "origin", bare.to_str().unwrap()]
            )
            .unwrap()
            .ok
        );
        std::fs::write(work.join("mirrors.yaml"), "mirrors: {}\n").unwrap();
        let cli = GitCli;
        cli.stage_and_commit(&work, &[], "chore: initial").unwrap();
        cli.push_branch(&work, "main").unwrap();
        (temp, work)
    }

    #[test]
    fn git_cli_manages_work_branches_commits_pushes_and_undo() {
        let (_temp, work) = init_repo_with_origin();
        let git = GitCli;

        assert_eq!(git.current_branch(&work).unwrap(), "main");
        assert!(!git.is_dirty(&work).unwrap());
        assert_eq!(
            git.file_at_head(&work, "mirrors.yaml").unwrap().as_deref(),
            Some("mirrors: {}\n")
        );

        let branch = git.ensure_work_branch(&work, "feat/20261202").unwrap();
        assert_eq!(branch, "feat/20261202");
        // Calling ensure_work_branch while already on feat/20261202 preserves it even on a new day.
        assert_eq!(
            git.ensure_work_branch(&work, "feat/20261203").unwrap(),
            "feat/20261202"
        );

        std::fs::write(work.join("mirrors.yaml"), "mirrors:\n  a/b: {}\n").unwrap();
        assert!(git.is_dirty(&work).unwrap());
        assert_eq!(git.changed_files(&work).unwrap(), vec!["mirrors.yaml"]);

        let sha1 = git
            .stage_and_commit(&work, &[], "feat(mirror): add a/b@v1.0.0")
            .unwrap();
        assert_eq!(sha1.len(), 40);
        assert_eq!(git.ahead_count(&work, "main").unwrap(), 1);
        assert!(!git.is_head_pushed(&work, "feat/20261202").unwrap());

        git.push_branch(&work, "feat/20261202").unwrap();
        assert!(git.is_head_pushed(&work, "feat/20261202").unwrap());

        // Add a second local unpushed commit, verify subjects, then undo it.
        std::fs::write(work.join("mirrors.yaml"), "mirrors:\n  a/b: {ref: v2}\n").unwrap();
        git.stage_and_commit(&work, &[], "feat(mirror): bump a/b from v1.0.0 to v2.0.0")
            .unwrap();
        assert_eq!(git.ahead_count(&work, "main").unwrap(), 2);
        assert!(!git.is_head_pushed(&work, "feat/20261202").unwrap());
        assert_eq!(git.unpushed_count(&work, "feat/20261202").unwrap(), 1);
        assert_eq!(git.unpushed_count(&work, "feat/never-pushed").unwrap(), 2);
        assert_eq!(
            git.commit_subjects_since(&work, "main").unwrap(),
            vec![
                "feat(mirror): add a/b@v1.0.0".to_string(),
                "feat(mirror): bump a/b from v1.0.0 to v2.0.0".to_string(),
            ]
        );

        git.reset_last_commit(&work).unwrap();
        assert_eq!(git.ahead_count(&work, "main").unwrap(), 1);
        assert!(git.is_head_pushed(&work, "feat/20261202").unwrap());

        let main_sha = git.sync_main(&work).unwrap();
        assert_eq!(git.current_branch(&work).unwrap(), "main");
        assert_eq!(main_sha.len(), 40);
    }

    #[test]
    fn checking_out_a_pr_branch_never_discards_unpushed_commits() {
        let (_temp, work) = init_repo_with_origin();
        let git = GitCli;
        let branch = "feat/20261202";
        git.ensure_work_branch(&work, branch).unwrap();
        std::fs::write(work.join("a.txt"), "a\n").unwrap();
        git.stage_and_commit(&work, &[], "chore: pushed").unwrap();
        git.push_branch(&work, branch).unwrap();
        std::fs::write(work.join("b.txt"), "b\n").unwrap();
        let unpushed = git.stage_and_commit(&work, &[], "chore: local").unwrap();

        let error = git.checkout_pr_branch(&work, branch).unwrap_err();
        assert!(error.contains("1 commit(s)"), "{error}");
        assert_eq!(git.head_sha(&work).unwrap(), unpushed);

        // Once pushed, a local branch left behind origin is fast-forwarded.
        git.push_branch(&work, branch).unwrap();
        git.reset_last_commit(&work).unwrap();
        git.checkout_pr_branch(&work, branch).unwrap();
        assert_eq!(git.head_sha(&work).unwrap(), unpushed);

        // A branch that only exists on origin is created locally.
        git.sync_main(&work).unwrap();
        git.git(&work, &["branch", "-D", branch]).unwrap();
        git.checkout_pr_branch(&work, branch).unwrap();
        assert_eq!(git.head_sha(&work).unwrap(), unpushed);
    }

    #[test]
    fn work_branches_start_from_the_current_remote_main() {
        let (temp, work) = init_repo_with_origin();
        let git = GitCli;
        // Someone else moves `main` on origin.
        let other = temp.path().join("other");
        let origin = temp.path().join("origin.git");
        git.git(
            temp.path(),
            &[
                "clone",
                "-q",
                origin.to_str().unwrap(),
                other.to_str().unwrap(),
            ],
        )
        .unwrap();
        for (key, value) in [("user.name", "Test"), ("user.email", "test@example.com")] {
            git.git(&other, &["config", key, value]).unwrap();
        }
        let advance = |name: &str| {
            std::fs::write(other.join(name), "x\n").unwrap();
            let sha = git.stage_and_commit(&other, &[], "chore: remote").unwrap();
            git.push_branch(&other, "main").unwrap();
            sha
        };

        let first = advance("one.txt");
        git.ensure_work_branch(&work, "feat/20261202").unwrap();
        assert_eq!(git.head_sha(&work).unwrap(), first);

        // An already merged branch of the same day catches up as well.
        let second = advance("two.txt");
        git.git(&work, &["checkout", "main"]).unwrap();
        git.ensure_work_branch(&work, "feat/20261202").unwrap();
        assert_eq!(git.head_sha(&work).unwrap(), second);

        // Local commits on `main` are never left behind.
        git.git(&work, &["checkout", "main"]).unwrap();
        std::fs::write(work.join("local.txt"), "x\n").unwrap();
        let local = git.stage_and_commit(&work, &[], "chore: local").unwrap();
        git.ensure_work_branch(&work, "feat/20261203").unwrap();
        assert_eq!(git.head_sha(&work).unwrap(), local);
    }

    #[test]
    fn restoring_paths_leaves_the_rest_of_the_tree_alone() {
        let (_temp, work) = init_repo_with_origin();
        let git = GitCli;
        std::fs::create_dir(work.join("mirror")).unwrap();
        std::fs::write(work.join("mirror/kept"), "old\n").unwrap();
        git.stage_and_commit(&work, &[], "chore: mirror").unwrap();
        std::fs::write(work.join("mirrors.yaml"), "changed\n").unwrap();
        std::fs::remove_file(work.join("mirror/kept")).unwrap();
        std::fs::write(work.join("mirror/new"), "new\n").unwrap();
        std::fs::write(work.join("mine.txt"), "mine\n").unwrap();

        git.restore_paths(&work, &["mirrors.yaml", "mirror"])
            .unwrap();
        assert_eq!(git.changed_files(&work).unwrap(), vec!["mine.txt"]);
    }

    #[test]
    fn undo_refuses_to_overwrite_edits_made_since_the_commit() {
        let (_temp, work) = init_repo_with_origin();
        let git = GitCli;
        std::fs::write(work.join("mirrors.yaml"), "mirrors: {a: 1}\n").unwrap();
        git.stage_and_commit(&work, &[], "chore: edit").unwrap();
        std::fs::write(work.join("mirrors.yaml"), "in progress\n").unwrap();
        assert!(git.reset_last_commit(&work).is_err());
        assert_eq!(
            std::fs::read_to_string(work.join("mirrors.yaml")).unwrap(),
            "in progress\n"
        );
    }

    #[test]
    fn fake_git_tracks_branch_ahead_push_and_reset() {
        let temp = TempDir::new().unwrap();
        let fake = FakeGit::new("main");
        assert_eq!(
            fake.ensure_work_branch(temp.path(), "feat/20261202")
                .unwrap(),
            "feat/20261202"
        );
        fake.stage_and_commit(temp.path(), &[], "feat(mirror): remove a/b")
            .unwrap();
        assert_eq!(fake.ahead_count(temp.path(), "main").unwrap(), 1);
        assert!(!fake.is_head_pushed(temp.path(), "feat/20261202").unwrap());

        fake.push_branch(temp.path(), "feat/20261202").unwrap();
        assert!(fake.is_head_pushed(temp.path(), "feat/20261202").unwrap());
    }
}
