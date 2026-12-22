//! GitHub metadata and repository workflow operations, executed through `gh`.
//!
//! `gh` carries the user's authentication and host configuration (`GH_HOST`), so
//! no token handling lives here. The [`GitHubApi`] trait exists so use cases and
//! tests can run against a fake; `gh` is just the default implementation.

use std::path::Path;

use serde_json::Value;

use crate::infra::process;

/// One upstream tag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tag {
    pub name: String,
    /// The commit the tag points at, with annotated tags peeled.
    pub sha: String,
    /// Commit date, `YYYY-MM-DD` when known.
    pub date: Option<String>,
}

/// The default branch of a repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoInfo {
    pub default_branch: Option<String>,
    /// The SPDX id GitHub reports for the repository, when it recognizes one.
    pub license: Option<String>,
}

/// One commit in a compare range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commit {
    pub sha: String,
    pub date: Option<String>,
    pub author: Option<String>,
    /// The first line of the message.
    pub subject: String,
}

/// One file change in a compare range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileChange {
    pub name: String,
    pub status: String,
}

/// What changed between two refs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comparison {
    pub commits: Vec<Commit>,
    pub files: Vec<FileChange>,
    pub html_url: String,
    /// Whether the range is too large for the compare API to list commits.
    pub truncated: bool,
}

/// GitHub's merge conflict assessment for an open Pull Request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mergeability {
    Mergeable,
    Conflicting,
    Unknown,
}

impl Mergeability {
    pub fn from_gh(value: Option<&str>) -> Self {
        match value.unwrap_or("UNKNOWN") {
            "MERGEABLE" => Self::Mergeable,
            "CONFLICTING" => Self::Conflicting,
            _ => Self::Unknown,
        }
    }
}

/// An open Pull Request on this catalog repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequest {
    pub number: u64,
    pub title: String,
    pub head_ref: String,
    pub base_ref: String,
    pub head_sha: String,
    pub author: String,
    pub mergeable: Mergeability,
    pub url: String,
    pub commit_subjects: Vec<String>,
}

/// The GitHub metadata and PR/Release operations the tool needs.
pub trait GitHubApi: Send + Sync {
    fn repo(&self, owner: &str, repo: &str) -> Result<RepoInfo, String>;
    /// Every tag, newest convention first as upstream returns them.
    fn tags(&self, owner: &str, repo: &str) -> Result<Vec<Tag>, String>;
    /// The commit a ref resolves to.
    fn commit_of(&self, owner: &str, repo: &str, reference: &str)
    -> Result<Option<Commit>, String>;
    fn compare(
        &self,
        owner: &str,
        repo: &str,
        base: &str,
        head: &str,
    ) -> Result<Comparison, String>;
    /// The URL of the newest release, when one exists.
    fn latest_release(&self, owner: &str, repo: &str) -> Result<Option<String>, String>;

    // --- Repository PR & Release workflow operations ---

    /// Login of the currently authenticated `gh` user.
    fn viewer_login(&self, root: &Path) -> Result<String, String>;
    /// Open Pull Requests targeting `base` (e.g., `main`).
    fn open_prs(&self, root: &Path, base: &str) -> Result<Vec<PullRequest>, String>;
    /// Detailed metadata (including commit subjects and fresh mergeability) for one PR.
    fn pr_details(&self, root: &Path, number: u64) -> Result<PullRequest, String>;
    /// Finds an open PR for `head_branch` targeting `base`, if one exists.
    fn find_open_pr(
        &self,
        root: &Path,
        head_branch: &str,
        base: &str,
    ) -> Result<Option<PullRequest>, String>;
    /// Opens a new Pull Request from `head` into `base`.
    fn create_pr(
        &self,
        root: &Path,
        base: &str,
        head: &str,
        title: &str,
        body: &str,
    ) -> Result<PullRequest, String>;
    /// Updates an existing Pull Request's title and body.
    fn edit_pr(&self, root: &Path, number: u64, title: &str, body: &str) -> Result<String, String>;
    /// Submits an approving review on a Pull Request (`gh pr review --approve`).
    fn approve_pr(&self, root: &Path, number: u64) -> Result<(), String>;
    /// Merges a Pull Request using a merge commit, deleting the remote head branch and
    /// verifying `expected_head_sha` via `--match-head-commit`.
    fn merge_pr(
        &self,
        root: &Path,
        number: u64,
        expected_head_sha: &str,
        subject: &str,
    ) -> Result<(), String>;
    /// Creates a Git tag + GitHub Release pointing at `target_sha` with `notes`, returning URL.
    fn create_release(
        &self,
        root: &Path,
        tag: &str,
        target_sha: &str,
        title: &str,
        notes: &str,
    ) -> Result<String, String>;
}

/// The real implementation: `gh`.
#[derive(Debug, Clone, Default)]
pub struct GhApi;

const PR_LIST_FIELDS: &str = "number,title,headRefName,baseRefName,headRefOid,author,mergeable,url";
const PR_VIEW_FIELDS: &str =
    "number,title,headRefName,baseRefName,headRefOid,author,mergeable,url,commits";

impl GhApi {
    fn api(&self, path: &str, paginate: bool) -> Result<Value, String> {
        let mut args: Vec<&str> = vec!["api", path, "--cache", "1h"];
        if paginate {
            args.push("--paginate");
        }
        let output = process::run(None, "gh", &args).map_err(|error| error.to_string())?;
        if !output.ok {
            return Err(output.problem());
        }
        parse_concatenated(&output.stdout).map_err(|error| format!("gh api {path}: {error}"))
    }

    fn gh_in(&self, root: &Path, args: &[&str]) -> Result<String, String> {
        let output = process::run(Some(root), "gh", args).map_err(|error| error.to_string())?;
        if !output.ok {
            return Err(output.details());
        }
        Ok(output.stdout)
    }
}

/// `gh api --paginate` prints concatenated JSON arrays; parse them all.
fn parse_concatenated(text: &str) -> Result<Value, String> {
    let empty = serde_json::from_str::<Value>(text).map_err(|error| error.to_string());
    if text.trim().is_empty() {
        return Ok(Value::Array(Vec::new()));
    }
    match empty {
        Ok(value) => Ok(value),
        Err(_) => {
            let mut items = Vec::new();
            for value in serde_json::Deserializer::from_str(text).into_iter::<Value>() {
                match value {
                    Ok(Value::Array(items_of_one)) => items.extend(items_of_one),
                    Ok(one) => items.push(one),
                    Err(error) => return Err(error.to_string()),
                }
            }
            Ok(Value::Array(items))
        }
    }
}

pub(crate) fn parse_pr_json(item: &Value) -> Option<PullRequest> {
    let number = item.get("number")?.as_u64()?;
    let title = item.get("title")?.as_str()?.to_string();
    let head_ref = item
        .get("headRefName")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let base_ref = item
        .get("baseRefName")
        .and_then(Value::as_str)
        .unwrap_or("main")
        .to_string();
    let head_sha = item
        .get("headRefOid")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let author = item
        .pointer("/author/login")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let mergeable = Mergeability::from_gh(item.get("mergeable").and_then(Value::as_str));
    let url = item
        .get("url")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let commit_subjects = item
        .get("commits")
        .and_then(Value::as_array)
        .map(|commits| {
            commits
                .iter()
                .filter_map(|c| {
                    let headline = c.get("messageHeadline").and_then(Value::as_str)?;
                    let body = c.get("messageBody").and_then(Value::as_str);
                    Some(full_subject(headline, body.unwrap_or_default()))
                })
                .collect()
        })
        .unwrap_or_default();

    Some(PullRequest {
        number,
        title,
        head_ref,
        base_ref,
        head_sha,
        author,
        mergeable,
        url,
        commit_subjects,
    })
}

/// GitHub cuts long subjects with `…` and continues them on the first line of the body.
fn full_subject(headline: &str, body: &str) -> String {
    let rest = body.lines().next().and_then(|line| line.strip_prefix('…'));
    match (headline.strip_suffix('…'), rest) {
        (Some(start), Some(rest)) => format!("{start}{rest}"),
        _ => headline.to_string(),
    }
}

pub(crate) fn parse_pr_list_json(text: &str) -> Result<Vec<PullRequest>, String> {
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    let value: Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
    let Value::Array(items) = value else {
        return Err("expected JSON array of pull requests".to_string());
    };
    Ok(items.iter().filter_map(parse_pr_json).collect())
}

fn sha_of(value: &Value) -> Option<String> {
    value.get("sha").and_then(Value::as_str).map(str::to_string)
}

impl GitHubApi for GhApi {
    fn repo(&self, owner: &str, repo: &str) -> Result<RepoInfo, String> {
        let value = self.api(&format!("repos/{owner}/{repo}"), false)?;
        Ok(RepoInfo {
            default_branch: value
                .get("default_branch")
                .and_then(Value::as_str)
                .map(str::to_string),
            license: value
                .pointer("/license/spdx_id")
                .and_then(Value::as_str)
                .filter(|spdx| *spdx != "NOASSERTION")
                .map(str::to_string),
        })
    }

    fn tags(&self, owner: &str, repo: &str) -> Result<Vec<Tag>, String> {
        let value = self.api(&format!("repos/{owner}/{repo}/tags?per_page=100"), true)?;
        let Value::Array(items) = value else {
            return Ok(Vec::new());
        };
        let mut tags = Vec::with_capacity(items.len());
        for item in &items {
            let Some(name) = item.get("name").and_then(Value::as_str) else {
                continue;
            };
            tags.push(Tag {
                name: name.to_string(),
                sha: sha_of(item).unwrap_or_default(),
                date: None,
            });
        }
        Ok(tags)
    }

    fn commit_of(
        &self,
        owner: &str,
        repo: &str,
        reference: &str,
    ) -> Result<Option<Commit>, String> {
        let path = format!("repos/{owner}/{repo}/commits/{}", encode(reference));
        let value = match self.api(&path, false) {
            Ok(value) => value,
            Err(error) if error.contains("404") || error.contains("422") => return Ok(None),
            Err(error) => return Err(error),
        };
        Ok(Some(Commit {
            sha: sha_of(&value).unwrap_or_default(),
            date: value
                .pointer("/commit/committer/date")
                .and_then(Value::as_str)
                .map(|date| date.chars().take(10).collect()),
            author: value
                .pointer("/commit/author/name")
                .and_then(Value::as_str)
                .map(str::to_string),
            subject: value
                .pointer("/commit/message")
                .and_then(Value::as_str)
                .and_then(|message| message.lines().next())
                .unwrap_or_default()
                .to_string(),
        }))
    }

    fn compare(
        &self,
        owner: &str,
        repo: &str,
        base: &str,
        head: &str,
    ) -> Result<Comparison, String> {
        let value = self.api(
            &format!("repos/{owner}/{repo}/compare/{base}...{}", encode(head)),
            false,
        )?;
        let commits: Vec<Commit> = value
            .get("commits")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .map(|item| Commit {
                        sha: sha_of(item).unwrap_or_default(),
                        date: item
                            .pointer("/commit/committer/date")
                            .and_then(Value::as_str)
                            .map(|date| date.chars().take(10).collect()),
                        author: item
                            .pointer("/commit/author/name")
                            .and_then(Value::as_str)
                            .map(str::to_string),
                        subject: item
                            .pointer("/commit/message")
                            .and_then(Value::as_str)
                            .and_then(|message| message.lines().next())
                            .unwrap_or_default()
                            .to_string(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let files: Vec<FileChange> = value
            .get("files")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| {
                        Some(FileChange {
                            name: item.get("filename")?.as_str()?.to_string(),
                            status: item
                                .get("status")
                                .and_then(Value::as_str)
                                .unwrap_or("changed")
                                .to_string(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        Ok(Comparison {
            truncated: value
                .get("total_commits")
                .and_then(Value::as_u64)
                .is_some_and(|total| total as usize > commits.len()),
            commits,
            files,
            html_url: value
                .get("html_url")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        })
    }

    fn latest_release(&self, owner: &str, repo: &str) -> Result<Option<String>, String> {
        match self.api(&format!("repos/{owner}/{repo}/releases/latest"), false) {
            Ok(value) => Ok(value
                .get("html_url")
                .and_then(Value::as_str)
                .map(str::to_string)),
            Err(error) if error.contains("404") => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn viewer_login(&self, root: &Path) -> Result<String, String> {
        let out = self.gh_in(root, &["api", "user"])?;
        let value: Value = serde_json::from_str(&out).map_err(|error| error.to_string())?;
        value
            .get("login")
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| "gh api user returned no `login` field".to_string())
    }

    fn open_prs(&self, root: &Path, base: &str) -> Result<Vec<PullRequest>, String> {
        let out = self.gh_in(
            root,
            &[
                "pr",
                "list",
                "--state",
                "open",
                "--base",
                base,
                "--json",
                PR_LIST_FIELDS,
            ],
        )?;
        parse_pr_list_json(&out)
    }

    fn pr_details(&self, root: &Path, number: u64) -> Result<PullRequest, String> {
        let num = number.to_string();
        let out = self.gh_in(root, &["pr", "view", &num, "--json", PR_VIEW_FIELDS])?;
        let value: Value = serde_json::from_str(&out).map_err(|error| error.to_string())?;
        parse_pr_json(&value).ok_or_else(|| format!("malformed PR payload for #{number}"))
    }

    fn find_open_pr(
        &self,
        root: &Path,
        head_branch: &str,
        base: &str,
    ) -> Result<Option<PullRequest>, String> {
        let out = self.gh_in(
            root,
            &[
                "pr",
                "list",
                "--state",
                "open",
                "--head",
                head_branch,
                "--base",
                base,
                "--json",
                PR_LIST_FIELDS,
            ],
        )?;
        Ok(parse_pr_list_json(&out)?.into_iter().next())
    }

    fn create_pr(
        &self,
        root: &Path,
        base: &str,
        head: &str,
        title: &str,
        body: &str,
    ) -> Result<PullRequest, String> {
        let out = self.gh_in(
            root,
            &[
                "pr", "create", "--base", base, "--head", head, "--title", title, "--body", body,
            ],
        )?;
        if let Some(found) = self.find_open_pr(root, head, base)? {
            return Ok(found);
        }
        let url = out.lines().last().unwrap_or_default().trim().to_string();
        let number = url
            .rsplit('/')
            .next()
            .and_then(|seg| seg.parse::<u64>().ok())
            .unwrap_or(0);
        Ok(PullRequest {
            number,
            title: title.to_string(),
            head_ref: head.to_string(),
            base_ref: base.to_string(),
            head_sha: String::new(),
            author: String::new(),
            mergeable: Mergeability::Mergeable,
            url,
            commit_subjects: Vec::new(),
        })
    }

    fn edit_pr(&self, root: &Path, number: u64, title: &str, body: &str) -> Result<String, String> {
        let num = number.to_string();
        let out = self.gh_in(
            root,
            &["pr", "edit", &num, "--title", title, "--body", body],
        )?;
        Ok(out.trim().to_string())
    }

    fn approve_pr(&self, root: &Path, number: u64) -> Result<(), String> {
        let num = number.to_string();
        self.gh_in(root, &["pr", "review", &num, "--approve"])?;
        Ok(())
    }

    fn merge_pr(
        &self,
        root: &Path,
        number: u64,
        expected_head_sha: &str,
        subject: &str,
    ) -> Result<(), String> {
        let num = number.to_string();
        self.gh_in(
            root,
            &[
                "pr",
                "merge",
                &num,
                "--merge",
                "--delete-branch",
                "--match-head-commit",
                expected_head_sha,
                "--subject",
                subject,
            ],
        )?;
        Ok(())
    }

    fn create_release(
        &self,
        root: &Path,
        tag: &str,
        target_sha: &str,
        title: &str,
        notes: &str,
    ) -> Result<String, String> {
        let out = self.gh_in(
            root,
            &[
                "release", "create", tag, "--target", target_sha, "--title", title, "--notes",
                notes,
            ],
        )?;
        Ok(out.trim().to_string())
    }
}

/// Percent-encodes a ref for an API path.
fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(char::from(byte))
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concatenated_arrays_parse_into_one_list() {
        let value = parse_concatenated("[1,2][3]").expect("concatenated");
        assert_eq!(value, serde_json::json!([1, 2, 3]));
        let value = parse_concatenated("{\"a\": 1}").expect("single object");
        assert_eq!(value, serde_json::json!({"a": 1}));
        assert_eq!(
            parse_concatenated("   ").expect("empty"),
            serde_json::json!([])
        );
    }

    #[test]
    fn refs_are_encoded_for_api_paths() {
        assert_eq!(encode("v1.0.0"), "v1.0.0");
        assert_eq!(encode("release/v2"), "release%2Fv2");
        assert_eq!(encode("a b"), "a%20b");
    }

    #[test]
    fn pull_request_list_and_view_payloads_parse_cleanly() {
        let list_json = r#"[
            {
                "number": 14,
                "title": "chore(catalog): updates from feat/20261202",
                "headRefName": "feat/20261202",
                "baseRefName": "main",
                "headRefOid": "abc123",
                "author": {"login": "alice"},
                "mergeable": "MERGEABLE",
                "url": "https://github.example.com/acme/git-hooks/pull/14"
            },
            {
                "number": 15,
                "title": "chore(catalog): updates from feat/20261201",
                "headRefName": "feat/20261201",
                "baseRefName": "main",
                "headRefOid": "def456",
                "author": {"login": "bob"},
                "mergeable": "CONFLICTING",
                "url": "https://github.example.com/acme/git-hooks/pull/15"
            }
        ]"#;
        let prs = parse_pr_list_json(list_json).expect("valid pr list");
        assert_eq!(prs.len(), 2);
        assert_eq!(prs[0].number, 14);
        assert_eq!(prs[0].author, "alice");
        assert_eq!(prs[0].mergeable, Mergeability::Mergeable);
        assert_eq!(prs[1].mergeable, Mergeability::Conflicting);

        let view_json: Value = serde_json::from_str(
            r#"{
                "number": 14,
                "title": "chore(catalog): updates from feat/20261202",
                "headRefName": "feat/20261202",
                "baseRefName": "main",
                "headRefOid": "abc123",
                "author": {"login": "alice"},
                "mergeable": "MERGEABLE",
                "url": "https://github.example.com/acme/git-hooks/pull/14",
                "commits": [
                    {"messageHeadline": "feat(mirror): add a/b@v1.0.0"},
                    {"messageHeadline": "feat(mirror): remove c/d", "messageBody": "Unused."},
                    {
                        "messageHeadline": "feat(mirror): bump shellcheck-py/shellcheck-py from v0.11.0.1 to v0.1…",
                        "messageBody": "…2.0.1\n\nCo-Authored-By: x"
                    }
                ]
            }"#,
        )
        .unwrap();
        let detail = parse_pr_json(&view_json).expect("valid pr detail");
        assert_eq!(
            detail.commit_subjects,
            vec![
                "feat(mirror): add a/b@v1.0.0".to_string(),
                "feat(mirror): remove c/d".to_string(),
                "feat(mirror): bump shellcheck-py/shellcheck-py from v0.11.0.1 to v0.12.0.1"
                    .to_string(),
            ]
        );
    }
}
