//! GitHub metadata, read through the `gh` CLI.
//!
//! `gh` carries the user's authentication and host configuration, so no token
//! handling lives here. The [`GitHubApi`] trait exists so use cases and tests
//! can run against a fake; `gh api` is just the default implementation.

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

/// The GitHub metadata the tool needs.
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
}

/// The real implementation: `gh api`.
#[derive(Debug, Clone, Default)]
pub struct GhApi;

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
        self::parse_concatenated(&output.stdout).map_err(|error| format!("gh api {path}: {error}"))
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
            // The listing's `sha` is the tag object for annotated tags; peel it
            // lazily: the pinned commit comes from `commit_of` when needed.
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
            // 404: a repository without releases.
            Err(error) if error.contains("404") => Ok(None),
            Err(error) => Err(error),
        }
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
}
