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

    use crate::infra::github::{Commit, Comparison, FileChange, GitHubApi, RepoInfo, Tag};

    /// Canned GitHub answers, keyed by `owner/repo`.
    #[derive(Default)]
    pub struct FakeGitHub {
        pub repos: BTreeMap<String, RepoInfo>,
        pub tags: BTreeMap<String, Vec<Tag>>,
        pub commits: BTreeMap<String, Commit>,
        pub compare: BTreeMap<String, Comparison>,
        pub releases: BTreeMap<String, String>,
        pub failing: BTreeMap<String, String>,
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
