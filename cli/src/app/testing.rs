//! Fakes for the network traits, so use cases are tested offline.
//!
//! `FakeGitHub` answers from canned data; `FakeDownloader` serves in-memory
//! zip archives, built with the same `zip` crate the real extraction uses.

/// A repository on disk with one tag-pinned mirror and one branch-follower,
/// ready for the network use cases.
#[cfg(test)]
pub(crate) fn catalog_fixture(dir: &std::path::Path) -> crate::domain::catalog::Catalog {
    use crate::infra::fs as files;

    files::write_atomic(
        &dir.join("catalog.yaml"),
        "owner: ACME\nrepository_url: https://git.example.com/acme/git-hooks\nsource_root: pre_commit_hooks\noutput: .pre-commit-hooks.yaml\ndocs_output: docs/HOOKS.md\n",
    )
    .expect("config");
    files::write_atomic(
        &dir.join("mirrors.yaml"),
        "github_mirror_url: https://mirror.example.com\ndefault_ref: main\nmirrors:\n  org/tagged:\n    category: python\n    ref: v1.0.0\n    pins:\n      check: tool==1.0.0\n  org/branchy:\n    category: rust\n    pins:\n      check: tool==2.0.0\n",
    )
    .expect("manifest");
    files::write_atomic(
        &dir.join("pre_commit_hooks/python/org/tagged/.pre-commit-hooks.yaml"),
        "- id: check\n  language: python\n",
    )
    .expect("hooks");
    files::write_atomic(
        &dir.join("pre_commit_hooks/python/org/tagged/LICENSE"),
        "MIT License\n",
    )
    .expect("license");
    files::write_atomic(
        &dir.join("pre_commit_hooks/rust/org/branchy/.pre-commit-hooks.yaml"),
        "- id: check\n  language: python\n",
    )
    .expect("hooks");
    files::write_atomic(
        &dir.join("pre_commit_hooks/rust/org/branchy/LICENSE"),
        "MIT License\n",
    )
    .expect("license");

    let tagged_lock = crate::domain::lock::LockFile {
        reference: crate::domain::ids::RefName::parse("v1.0.0").expect("ref"),
        commit: Some(
            crate::domain::ids::Sha::parse("1111111111111111111111111111111111111111")
                .expect("sha"),
        ),
        synced: None,
        branch: Some("main".to_string()),
        license: Some("MIT".to_string()),
        files: std::collections::BTreeMap::from([
            (
                ".pre-commit-hooks.yaml".to_string(),
                files::sha256_hex(b"- id: check\n  language: python\n"),
            ),
            ("LICENSE".to_string(), files::sha256_hex(b"MIT License\n")),
            ("NOTICE".to_string(), files::sha256_hex(b"old notice\n")),
        ]),
    };
    files::write_atomic(
        &dir.join("pre_commit_hooks/python/org/tagged/sync.lock.yaml"),
        &crate::infra::yaml::emit::lock(&tagged_lock),
    )
    .expect("lock");
    files::write_atomic(
        &dir.join("pre_commit_hooks/python/org/tagged/NOTICE"),
        "old notice\n",
    )
    .expect("notice file");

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
                files::sha256_hex(b"- id: check\n  language: python\n"),
            ),
            ("LICENSE".to_string(), files::sha256_hex(b"MIT License\n")),
        ]),
    };
    files::write_atomic(
        &dir.join("pre_commit_hooks/rust/org/branchy/sync.lock.yaml"),
        &crate::infra::yaml::emit::lock(&branchy_lock),
    )
    .expect("lock");

    crate::app::load::catalog(dir).expect("catalog loads")
}

/// The archive URL the mirror configuration produces for one slug+ref.
#[cfg(test)]
pub(crate) fn archive_url(slug: &str, reference: &str) -> String {
    format!("https://mirror.example.com/{slug}/archive/{reference}.zip")
}

#[cfg(test)]
pub(crate) mod fakes {
    use std::collections::BTreeMap;
    use std::io::Write as _;
    use std::path::Path;
    use std::sync::Mutex;

    use crate::infra::github::{
        Commit, Comparison, FileChange, GitHubApi, Mergeability, PullRequest, RepoInfo, Tag,
    };

    #[derive(Debug)]
    pub struct FakeWorkflowState {
        pub viewer: String,
        pub prs: Vec<PullRequest>,
        pub approved: Vec<u64>,
        pub merged: Vec<(u64, String, String)>,
        pub merged_prs: Vec<PullRequest>,
        pub edited: Vec<(u64, String, String)>,
        pub created_releases: Vec<(String, String, String, String)>,
        pub next_pr_number: u64,
    }

    impl Default for FakeWorkflowState {
        fn default() -> Self {
            Self {
                viewer: "maintainer".to_string(),
                prs: Vec::new(),
                approved: Vec::new(),
                merged: Vec::new(),
                merged_prs: Vec::new(),
                edited: Vec::new(),
                created_releases: Vec::new(),
                next_pr_number: 10,
            }
        }
    }

    /// Canned GitHub answers, keyed by `owner/repo`, plus mutable PR/Release state.
    #[derive(Default)]
    pub struct FakeGitHub {
        pub repos: BTreeMap<String, RepoInfo>,
        pub tags: BTreeMap<String, Vec<Tag>>,
        pub commits: BTreeMap<String, Commit>,
        pub compare: BTreeMap<String, Comparison>,
        pub releases: BTreeMap<String, String>,
        pub failing: BTreeMap<String, String>,
        pub workflow: Mutex<FakeWorkflowState>,
    }

    impl FakeGitHub {
        pub fn repo(mut self, slug: &str, default_branch: &str) -> Self {
            self.repos.insert(
                slug.to_string(),
                RepoInfo {
                    default_branch: Some(default_branch.to_string()),
                    license: Some("MIT".to_string()),
                },
            );
            self
        }

        pub fn tags(mut self, slug: &str, names: &[&str]) -> Self {
            self.tags.insert(
                slug.to_string(),
                names
                    .iter()
                    .map(|name| Tag {
                        name: (*name).to_string(),
                        sha: format!("sha-of-{name}"),
                        date: None,
                    })
                    .collect(),
            );
            self
        }

        pub fn commit(mut self, reference: &str, sha: &str, date: &str, subject: &str) -> Self {
            self.commits.insert(
                reference.to_string(),
                Commit {
                    sha: sha.to_string(),
                    date: Some(date.to_string()),
                    author: Some("upstream author".to_string()),
                    subject: subject.to_string(),
                },
            );
            self
        }

        #[allow(dead_code)]
        pub fn compare(mut self, base: &str, head: &str, subjects: &[&str]) -> Self {
            self.compare.insert(
                format!("{base}...{head}"),
                Comparison {
                    commits: subjects
                        .iter()
                        .enumerate()
                        .map(|(index, subject)| Commit {
                            sha: format!("c{index:04}000000000000000000000000000000000000"),
                            date: Some("2026-11-30".to_string()),
                            author: Some("author".to_string()),
                            subject: (*subject).to_string(),
                        })
                        .collect(),
                    files: vec![
                        FileChange {
                            name: ".pre-commit-hooks.yaml".to_string(),
                            status: "modified".to_string(),
                        },
                        FileChange {
                            name: "LICENSE".to_string(),
                            status: "unchanged".to_string(),
                        },
                    ],
                    html_url: format!("https://github.com/compare/{base}...{head}"),
                    truncated: false,
                },
            );
            self
        }

        pub fn unreachable(mut self, slug: &str, reason: &str) -> Self {
            self.failing.insert(slug.to_string(), reason.to_string());
            self
        }

        pub fn with_viewer(self, login: &str) -> Self {
            self.workflow.lock().unwrap().viewer = login.to_string();
            self
        }

        pub fn with_pr(self, pr: PullRequest) -> Self {
            self.workflow.lock().unwrap().prs.push(pr);
            self
        }
    }

    impl GitHubApi for FakeGitHub {
        fn repo(&self, owner: &str, repo: &str) -> Result<RepoInfo, String> {
            let slug = format!("{owner}/{repo}");
            self.failing
                .get(&slug)
                .cloned()
                .map(Err)
                .unwrap_or_else(|| {
                    self.repos
                        .get(&slug)
                        .cloned()
                        .ok_or_else(|| format!("no repo {slug}"))
                })
        }

        fn tags(&self, owner: &str, repo: &str) -> Result<Vec<Tag>, String> {
            let slug = format!("{owner}/{repo}");
            self.failing
                .get(&slug)
                .cloned()
                .map(Err)
                .unwrap_or_else(|| Ok(self.tags.get(&slug).cloned().unwrap_or_default()))
        }

        fn commit_of(
            &self,
            owner: &str,
            repo: &str,
            reference: &str,
        ) -> Result<Option<Commit>, String> {
            Ok(self
                .commits
                .get(&format!("{owner}/{repo}:{reference}"))
                .or_else(|| self.commits.get(reference))
                .cloned())
        }

        fn compare(
            &self,
            owner: &str,
            repo: &str,
            base: &str,
            head: &str,
        ) -> Result<Comparison, String> {
            self.compare
                .get(&format!("{base}...{head}"))
                .or_else(|| self.compare.get(&format!("{owner}/{repo}:{base}...{head}")))
                .cloned()
                .ok_or_else(|| format!("no compare for {base}...{head}"))
        }

        fn latest_release(&self, owner: &str, repo: &str) -> Result<Option<String>, String> {
            Ok(self.repos.get(&format!("{owner}/{repo}")).map(|_| {
                self.releases
                    .get(&format!("{owner}/{repo}"))
                    .cloned()
                    .unwrap_or_else(|| format!("https://github.com/{owner}/{repo}/releases"))
            }))
        }

        fn viewer_login(&self, _root: &Path) -> Result<String, String> {
            Ok(self.workflow.lock().unwrap().viewer.clone())
        }

        fn open_prs(&self, _root: &Path, base: &str) -> Result<Vec<PullRequest>, String> {
            Ok(self
                .workflow
                .lock()
                .unwrap()
                .prs
                .iter()
                .filter(|pr| pr.base_ref == base)
                .cloned()
                .collect())
        }

        fn pr_details(&self, _root: &Path, number: u64) -> Result<PullRequest, String> {
            let wf = self.workflow.lock().unwrap();
            wf.prs
                .iter()
                .chain(&wf.merged_prs)
                .find(|pr| pr.number == number)
                .cloned()
                .ok_or_else(|| format!("no open PR #{number}"))
        }

        fn find_open_pr(
            &self,
            _root: &Path,
            head_branch: &str,
            base: &str,
        ) -> Result<Option<PullRequest>, String> {
            Ok(self
                .workflow
                .lock()
                .unwrap()
                .prs
                .iter()
                .find(|pr| pr.head_ref == head_branch && pr.base_ref == base)
                .cloned())
        }

        fn create_pr(
            &self,
            _root: &Path,
            base: &str,
            head: &str,
            title: &str,
            _body: &str,
        ) -> Result<PullRequest, String> {
            let mut wf = self.workflow.lock().unwrap();
            let number = wf.next_pr_number;
            wf.next_pr_number += 1;
            let pr = PullRequest {
                number,
                title: title.to_string(),
                head_ref: head.to_string(),
                base_ref: base.to_string(),
                head_sha: String::new(),
                author: wf.viewer.clone(),
                mergeable: Mergeability::Mergeable,
                url: format!("https://github.example.com/acme/git-hooks/pull/{number}"),
                commit_subjects: Vec::new(),
            };
            wf.prs.push(pr.clone());
            Ok(pr)
        }

        fn edit_pr(
            &self,
            _root: &Path,
            number: u64,
            title: &str,
            body: &str,
        ) -> Result<String, String> {
            let mut wf = self.workflow.lock().unwrap();
            wf.edited
                .push((number, title.to_string(), body.to_string()));
            let Some(pr) = wf.prs.iter_mut().find(|pr| pr.number == number) else {
                return Err(format!("no open PR #{number}"));
            };
            pr.title = title.to_string();
            Ok(pr.url.clone())
        }

        fn approve_pr(&self, _root: &Path, number: u64) -> Result<(), String> {
            let mut wf = self.workflow.lock().unwrap();
            let viewer = wf.viewer.clone();
            let Some(pr) = wf.prs.iter().find(|pr| pr.number == number) else {
                return Err(format!("no open PR #{number}"));
            };
            if pr.author == viewer {
                return Err("Can not approve your own pull request".to_string());
            }
            wf.approved.push(number);
            Ok(())
        }

        fn merge_pr(
            &self,
            _root: &Path,
            number: u64,
            expected_head_sha: &str,
            subject: &str,
        ) -> Result<(), String> {
            if let Some(error) = self.failing.get("merge") {
                return Err(error.clone());
            }
            let mut wf = self.workflow.lock().unwrap();
            let Some(idx) = wf.prs.iter().position(|pr| pr.number == number) else {
                return Err(format!("no open PR #{number}"));
            };
            if !wf.prs[idx].head_sha.is_empty() && wf.prs[idx].head_sha != expected_head_sha {
                return Err(format!(
                    "head commit mismatch: expected {expected_head_sha}, got {}",
                    wf.prs[idx].head_sha
                ));
            }
            let pr = wf.prs.remove(idx);
            wf.merged_prs.push(pr);
            wf.merged
                .push((number, expected_head_sha.to_string(), subject.to_string()));
            Ok(())
        }

        fn create_release(
            &self,
            _root: &Path,
            tag: &str,
            target_sha: &str,
            title: &str,
            notes: &str,
        ) -> Result<String, String> {
            if let Some(error) = self.failing.get("release") {
                return Err(error.clone());
            }
            let mut wf = self.workflow.lock().unwrap();
            wf.created_releases.push((
                tag.to_string(),
                target_sha.to_string(),
                title.to_string(),
                notes.to_string(),
            ));
            Ok(format!(
                "https://github.example.com/acme/git-hooks/releases/tag/{tag}"
            ))
        }
    }

    /// A tiny zip builder for downloader fakes.
    pub fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut buffer = std::io::Cursor::new(Vec::new());
        {
            let mut archive = zip::ZipWriter::new(&mut buffer);
            for (name, bytes) in entries {
                archive
                    .start_file(*name, zip::write::SimpleFileOptions::default())
                    .expect("entry");
                archive.write_all(bytes).expect("bytes");
            }
            archive.finish().expect("finish");
        }
        buffer.into_inner()
    }

    /// Serves canned archives by URL.
    pub struct FakeDownloader {
        pub by_url: BTreeMap<String, Vec<u8>>,
        pub failing: BTreeMap<String, String>,
    }

    impl FakeDownloader {
        pub fn serving(url: &str, entries: &[(&str, &[u8])]) -> Self {
            Self {
                by_url: BTreeMap::from([(url.to_string(), zip(entries))]),
                failing: BTreeMap::new(),
            }
        }

        pub fn failing(url: &str, reason: &str) -> Self {
            Self {
                by_url: BTreeMap::new(),
                failing: BTreeMap::from([(url.to_string(), reason.to_string())]),
            }
        }
    }

    impl crate::infra::http::Downloader for FakeDownloader {
        fn get(&self, url: &str) -> Result<Vec<u8>, String> {
            self.failing.get(url).cloned().map(Err).unwrap_or_else(|| {
                self.by_url
                    .get(url)
                    .cloned()
                    .ok_or_else(|| format!("no archive for {url}"))
            })
        }
    }
}
