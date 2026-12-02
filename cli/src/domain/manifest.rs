//! `mirrors.yaml`: the hand-maintained mirror catalog.
//!
//! This file is the source of truth. Every entry states an intent (which
//! upstream, which category, which ref, which adaptations); what that intent
//! resolves to on a given day lives in the mirror's [`LockFile`](super::lock).

use std::collections::BTreeSet;
use std::path::PathBuf;

use indexmap::IndexMap;
use serde::Deserialize;
use serde::de::Error as _;
use serde_json::Value;

use super::finding::{Code, Finding};
use super::ids::{Category, HookId, RefName, Slug};

/// `ref` used by entries that declare none, when the file itself sets no
/// `default_ref`.
pub const DEFAULT_REF: &str = "main";

/// Download from GitHub itself when no mirror is configured.
pub const GITHUB: &str = "https://github.com";

/// The hand-maintained mirror catalog.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MirrorsFile {
    /// Replaces `https://github.com` in every archive URL.
    pub github_mirror_url: Option<String>,
    /// `ref` for entries that do not declare one.
    pub default_ref: Option<RefName>,
    /// Original (hand-authored) hooks toggled off from the exported catalog.
    #[serde(default)]
    pub disabled_hooks: Vec<HookId>,
    /// Keyed by slug; the file's order is preserved for display.
    pub mirrors: IndexMap<Slug, MirrorEntry>,
}

const fn default_enabled() -> bool {
    true
}

/// One mirrored upstream repository.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MirrorEntry {
    pub category: Category,
    /// Whether this mirror is active. Disabled mirrors keep their manifest
    /// settings (`ref`, `pins`, `drop`, ...) while omitting local files and
    /// exported hooks.
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    /// Defaults to `https://github.com/<slug>`.
    pub upstream: Option<String>,
    /// Overrides the file-level `github_mirror_url` for this mirror.
    pub github_mirror_url: Option<String>,
    /// Tag, branch or commit to mirror. Absent means "follow `default_ref`".
    #[serde(rename = "ref")]
    pub reference: Option<RefName>,
    /// Overrides the license detected at sync time, for when detection is
    /// wrong or gives up (`NOASSERTION`).
    pub license: Option<String>,
    /// Replaces `additional_dependencies` of the given hooks when generating.
    #[serde(default)]
    pub pins: Pins,
    /// Hooks toggled off from export while keeping their `pins`/`overrides`.
    #[serde(default)]
    pub disabled_hooks: Vec<HookId>,
    /// Hooks that are permanently excluded, each with the reason.
    #[serde(default)]
    pub drop: Vec<DropEntry>,
    /// Any other hook key to replace when generating.
    #[serde(default)]
    pub overrides: IndexMap<HookId, Value>,
    /// Extra top-level files to mirror besides the hooks and license files.
    #[serde(default)]
    pub extra_files: Vec<String>,
}

/// Hook id to pinned dependency (or dependencies).
pub type Pins = IndexMap<HookId, PinValue>;

/// A pin is one requirement or a list of them; both read the same to the build.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PinValue {
    One(String),
    Many(Vec<String>),
}

impl PinValue {
    pub fn to_list(&self) -> Vec<String> {
        match self {
            Self::One(one) => vec![one.clone()],
            Self::Many(many) => many.clone(),
        }
    }

    /// The pin with `map` applied to every requirement, or `None` when no
    /// requirement changed.
    pub fn try_map_each(&self, map: &dyn Fn(&str) -> Option<String>) -> Option<Self> {
        let mut changed = false;
        let mapped: Vec<String> = self
            .to_list()
            .into_iter()
            .map(|item| match map(&item) {
                Some(next) => {
                    changed = true;
                    next
                }
                None => item,
            })
            .collect();
        if !changed {
            return None;
        }
        Some(match self {
            Self::One(_) => Self::One(mapped.into_iter().next().unwrap_or_default()),
            Self::Many(_) => Self::Many(mapped),
        })
    }
}

impl<'de> Deserialize<'de> for PinValue {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        match value {
            Value::String(one) => Ok(Self::One(one)),
            Value::Array(items) => items
                .into_iter()
                .map(|item| match item {
                    Value::String(item) => Ok(item),
                    other => Err(D::Error::custom(format!(
                        "a pin list must contain strings, found {other}"
                    ))),
                })
                .collect::<Result<Vec<_>, _>>()
                .map(Self::Many),
            other => Err(D::Error::custom(format!(
                "a pin must be a string or a list of strings, found {other}"
            ))),
        }
    }
}

/// A hook that is not exported.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DropEntry {
    pub id: HookId,
    #[serde(default)]
    pub reason: Option<String>,
}

impl MirrorsFile {
    /// Rules the type system cannot express, such as "a dropped hook is not
    /// pinned". Call it right after deserializing.
    pub fn validate(&self) -> Result<(), ManifestError> {
        let findings: Vec<Finding> = self
            .mirrors
            .iter()
            .flat_map(|(slug, entry)| entry.findings(slug))
            .collect();
        match findings.is_empty() {
            true => Ok(()),
            false => Err(ManifestError { findings }),
        }
    }

    /// The ref an entry follows: its own, else the file default, else `main`.
    pub fn effective_ref(&self, slug: &Slug) -> &str {
        self.mirrors
            .get(slug)
            .and_then(|entry| entry.reference.as_ref().map(RefName::as_str))
            .or_else(|| self.default_ref.as_ref().map(RefName::as_str))
            .unwrap_or(DEFAULT_REF)
    }

    /// The archive host for a mirror: its own, else the file's, else GitHub.
    pub fn effective_mirror(&self, slug: &Slug) -> String {
        self.mirrors
            .get(slug)
            .and_then(|entry| entry.github_mirror_url.as_deref())
            .or(self.github_mirror_url.as_deref())
            .unwrap_or(GITHUB)
            .trim_end_matches('/')
            .to_string()
    }

    /// `{mirror}/{owner}/{repo}/archive/{ref}.zip`: the way repositories are
    /// downloaded where GitHub cannot be reached directly.
    pub fn archive_url(&self, slug: &Slug) -> String {
        self.archive_url_for(slug, self.effective_ref(slug))
    }

    /// The archive URL at an explicit ref, for syncing a mirror at a version
    /// that is not in the manifest yet (a `update` in flight).
    pub fn archive_url_for(&self, slug: &Slug, reference: &str) -> String {
        format!(
            "{}/{slug}/archive/{}.zip",
            self.effective_mirror(slug),
            encode_segment(reference)
        )
    }
}

impl MirrorEntry {
    fn findings(&self, slug: &Slug) -> Vec<Finding> {
        let pinned: BTreeSet<&HookId> = self.pins.keys().collect();
        self.drop
            .iter()
            .filter(|drop| pinned.contains(&drop.id))
            .map(|drop| {
                Finding::error(
                    Code::DropConflicts,
                    slug.clone(),
                    format!("`{}` is dropped and also pinned in the manifest", drop.id),
                )
                .with_hint("remove the pin or the `drop` entry")
            })
            .collect()
    }

    pub fn upstream_url(&self, slug: &Slug) -> String {
        self.upstream
            .clone()
            .unwrap_or_else(|| format!("{GITHUB}/{slug}"))
    }

    /// `<source_root>/<category>/<owner>/<repo>`, relative to the root.
    pub fn relative_dir(&self, slug: &Slug, source_root: &str) -> PathBuf {
        PathBuf::from(source_root)
            .join(self.category.as_str())
            .join(slug.owner())
            .join(slug.repo())
    }

    pub fn dropped_ids(&self) -> BTreeSet<&HookId> {
        self.drop.iter().map(|entry| &entry.id).collect()
    }

    pub fn disabled_hook_ids(&self) -> BTreeSet<&HookId> {
        self.disabled_hooks.iter().collect()
    }
}

/// An invalid manifest, carrying every finding that explains it.
#[derive(Debug, thiserror::Error)]
#[error(
    "{}",
    self.findings
        .iter()
        .map(Finding::line)
        .collect::<Vec<_>>()
        .join("\n")
)]
pub struct ManifestError {
    pub findings: Vec<Finding>,
}

/// Percent-encodes one URL path segment, leaving unreserved characters alone.
fn encode_segment(segment: &str) -> String {
    let mut out = String::with_capacity(segment.len());
    for byte in segment.bytes() {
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

    fn entry(text: &str) -> MirrorsFile {
        crate::infra::yaml::parse_manifest(text).expect("valid manifest")
    }

    fn slug(text: &str) -> Slug {
        Slug::parse(text).expect("slug")
    }

    #[test]
    fn minimal_entry_follows_the_default_ref() {
        let file = entry("mirrors:\n  org/tool:\n    category: python\n");
        assert_eq!(file.effective_ref(&slug("org/tool")), "main");
        assert_eq!(
            file.effective_mirror(&slug("org/tool")),
            "https://github.com"
        );
        assert_eq!(
            file.archive_url(&slug("org/tool")),
            "https://github.com/org/tool/archive/main.zip"
        );
    }

    #[test]
    fn ref_mirror_and_category_compose_the_archive_url() {
        let file = entry(concat!(
            "github_mirror_url: https://artifactory.example.com/github/\n",
            "default_ref: develop\n",
            "mirrors:\n",
            "  org/tool:\n",
            "    category: python\n",
            "    ref: v1.2.3\n",
            "  org/other:\n",
            "    category: rust\n",
            "    github_mirror_url: https://mirror.example.com\n",
        ));
        let tool = slug("org/tool");
        let other = slug("org/other");
        assert_eq!(
            file.archive_url(&tool),
            "https://artifactory.example.com/github/org/tool/archive/v1.2.3.zip"
        );
        assert_eq!(file.effective_ref(&other), "develop");
        assert_eq!(
            file.archive_url(&other),
            "https://mirror.example.com/org/other/archive/develop.zip"
        );
        assert_eq!(
            file.mirrors[&other].relative_dir(&other, "pre_commit_hooks"),
            PathBuf::from("pre_commit_hooks/rust/org/other")
        );
    }

    #[test]
    fn pins_read_as_one_requirement_or_a_list() {
        let file = entry(concat!(
            "mirrors:\n",
            "  org/tool:\n",
            "    category: python\n",
            "    pins:\n",
            "      a: x==1.0.0\n",
            "      b: [y==2.0.0, z==3.0.0]\n",
        ));
        let entry = &file.mirrors[&slug("org/tool")];
        let hook = HookId::parse("a").expect("hook id");
        let list = HookId::parse("b").expect("hook id");
        assert_eq!(entry.pins[&hook].to_list(), ["x==1.0.0"]);
        assert_eq!(entry.pins[&list].to_list(), ["y==2.0.0", "z==3.0.0"]);
    }

    #[test]
    fn unknown_keys_and_bad_values_are_rejected_with_a_reason() {
        let typo = crate::infra::yaml::parse_manifest(
            "mirrors:\n  org/tool:\n    category: python\n    licence: MIT\n",
        )
        .expect_err("typo must fail")
        .to_string();
        assert!(typo.contains("licence"), "{typo}");
        assert!(
            crate::infra::yaml::parse_manifest(
                "mirrors:\n  org/../../etc:\n    category: python\n"
            )
            .is_err()
        );
        assert!(
            crate::infra::yaml::parse_manifest(
                "mirrors:\n  org/tool:\n    category: python\n    pins:\n      a: 42\n"
            )
            .is_err()
        );
    }

    #[test]
    fn dropping_and_pinning_the_same_hook_is_an_error() {
        let error = crate::infra::yaml::parse_manifest(concat!(
            "mirrors:\n",
            "  org/tool:\n",
            "    category: python\n",
            "    pins:\n",
            "      a: x==1.0.0\n",
            "    drop:\n",
            "      - id: a\n",
        ))
        .expect_err("conflict must fail");
        assert!(
            error
                .findings
                .iter()
                .any(|finding| finding.code == Code::DropConflicts)
        );
    }

    #[test]
    fn pin_values_map_only_when_something_changed() {
        let pin = PinValue::Many(vec!["a==1.0.0".into(), "b==2.0.0".into()]);
        assert!(pin.try_map_each(&|_| None).is_none());
        let bumped = pin
            .try_map_each(&|item| item.starts_with("a==").then(|| "a==1.1.0".to_string()))
            .expect("one item changes");
        assert_eq!(bumped.to_list(), ["a==1.1.0", "b==2.0.0"]);
    }

    #[test]
    fn archive_url_percent_encodes_the_ref() {
        assert_eq!(encode_segment("release 1.0"), "release%201.0");
        assert_eq!(encode_segment("v1.2.3"), "v1.2.3");
        assert_eq!(encode_segment("feat/x"), "feat%2Fx");
    }
}
