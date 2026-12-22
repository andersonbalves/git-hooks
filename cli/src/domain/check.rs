//! Deciding whether a mirror has an update upstream. Pure.
//!
//! Inputs are what GitHub reported (tags, the head of a branch); the output is
//! a [`Decision`] the interface can render without knowing any rules.

use super::ids::is_commit_like;
use super::version::newer_tags;

/// What upstream offers, after comparing with the pinned state.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "decision", rename_all = "snake_case")]
pub enum Decision {
    /// The pinned ref is the newest of its kind.
    UpToDate,
    /// There is a newer target, with its commit when known.
    UpdateAvailable {
        target: String,
        commit: Option<String>,
        date: Option<String>,
    },
    /// The ref cannot be compared (no network, unknown ref...).
    Unreachable { reason: String },
}

/// What kind a ref is, decided against the tag list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RefKind {
    Tag,
    Branch,
    Commit,
}

pub fn classify(reference: &str, tags: &[&str]) -> RefKind {
    if is_commit_like(reference) {
        RefKind::Commit
    } else if tags.contains(&reference) {
        RefKind::Tag
    } else {
        RefKind::Branch
    }
}

/// Inputs for [`evaluate`], in plain strings so the caller does not need the
/// domain types.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Inputs<'a> {
    /// All upstream tag names.
    pub tags: &'a [&'a str],
    /// The commit `reference` points to now, when the ref is movable (a
    /// branch, or a commit we need to re-read).
    pub head: Option<&'a str>,
    /// The commit recorded in the lock, when synced.
    pub locked_commit: Option<&'a str>,
}

/// Compares the pinned ref with the upstream state.
pub fn evaluate(reference: &str, inputs: &Inputs<'_>) -> Decision {
    match classify(reference, inputs.tags) {
        RefKind::Tag => {
            let newer = newer_tags(reference, inputs.tags);
            match newer.last() {
                None => Decision::UpToDate,
                Some(target) => Decision::UpdateAvailable {
                    target: (*target).to_string(),
                    commit: None,
                    date: None,
                },
            }
        }
        RefKind::Branch => match inputs.head {
            None => Decision::Unreachable {
                reason: format!("could not resolve the head of `{reference}`"),
            },
            Some(head) if inputs.locked_commit == Some(head) => Decision::UpToDate,
            Some(_) => Decision::UpdateAvailable {
                target: reference.to_string(),
                commit: inputs.head.map(str::to_string),
                date: None,
            },
        },
        // A pinned commit cannot move; the question becomes whether a newer
        // release exists at all.
        RefKind::Commit => match newest_stable_tag(inputs.tags) {
            None => Decision::UpToDate,
            Some(target) => Decision::UpdateAvailable {
                target: target.to_string(),
                commit: None,
                date: None,
            },
        },
    }
}

/// The highest stable version among all tags, regardless of family: used when
/// a mirror is pinned by raw commit and has no family of its own.
pub(crate) fn newest_stable_tag(tags: &[&str]) -> Option<String> {
    let candidates: Vec<&str> = tags.iter().map(|tag| tag.as_ref()).collect();
    let mut best: Option<(&str, semver::Version)> = None;
    for tag in candidates {
        if let Some((_, version)) = super::version::split_version(tag) {
            if !version.pre.is_empty() {
                continue;
            }
            let better = best.as_ref().is_none_or(|(_, current)| {
                super::version::compare(&version, current) == std::cmp::Ordering::Greater
            });
            if better {
                best = Some((tag, version));
            }
        }
    }
    best.map(|(tag, _)| tag.to_string())
}

/// The tag family prefix of the current ref, if any: `v1.2.3` is in family
/// `v`, `1.2.3` in ``. Mirrors on a family never hear about another family.
pub fn family(reference: &str) -> Option<String> {
    super::version::split_version(reference)
        .map(|(prefix, _)| prefix.to_string())
        .or_else(|| {
            is_commit_like(reference)
                .then(String::new)
                .filter(|family| !family.is_empty())
        })
}

/// Whether `target` would count as newer for a mirror pinned at `current` —
/// used by the update wizard to validate a manually chosen `--to`.
pub fn accepts(current: &str, target: &str, tags: &[&str]) -> bool {
    match classify(current, tags) {
        RefKind::Tag => newer_tags(current, tags).contains(&target),
        RefKind::Branch => true,
        RefKind::Commit => latest_tag_any(current, target, tags),
    }
}

fn latest_tag_any(current: &str, target: &str, tags: &[&str]) -> bool {
    match newest_stable_tag(tags) {
        Some(newest) => target == newest && target != current,
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inputs<'a>(
        tags: &'a [&'a str],
        head: Option<&'a str>,
        locked: Option<&'a str>,
    ) -> Inputs<'a> {
        Inputs {
            tags,
            head,
            locked_commit: locked,
        }
    }

    #[test]
    fn tag_mirrors_are_compared_within_their_family() {
        let tags = ["v0.17.6", "v0.18.0", "cli-v9.0.0"];
        assert_eq!(
            evaluate("v0.17.6", &inputs(&tags, None, None)),
            Decision::UpdateAvailable {
                target: "v0.18.0".into(),
                commit: None,
                date: None
            }
        );
        assert_eq!(
            evaluate("v0.18.0", &inputs(&tags, None, None)),
            Decision::UpToDate
        );
    }

    #[test]
    fn branch_mirrors_compare_the_head_with_the_locked_commit() {
        let tags = ["v1.0.0"];
        assert_eq!(
            evaluate("main", &inputs(&tags, Some("abc"), Some("abc"))),
            Decision::UpToDate
        );
        assert_eq!(
            evaluate("main", &inputs(&tags, Some("def"), Some("abc"))),
            Decision::UpdateAvailable {
                target: "main".into(),
                commit: Some("def".into()),
                date: None
            }
        );
        assert!(matches!(
            evaluate("main", &inputs(&tags, None, None)),
            Decision::Unreachable { .. }
        ));
    }

    #[test]
    fn commit_pinned_mirrors_hear_about_the_newest_stable_release() {
        let tags = ["v1.0.0", "v1.2.0", "v2.0.0-rc.1", "release-9"];
        assert_eq!(
            evaluate(
                "f10ac2774dac100dfdbf014647487520a8ffe08d",
                &inputs(&tags, None, None)
            ),
            Decision::UpdateAvailable {
                target: "v1.2.0".into(),
                commit: None,
                date: None
            }
        );
        // A repository without parseable versions stays quiet.
        assert_eq!(
            evaluate(
                "f10ac2774dac100dfdbf014647487520a8ffe08d",
                &inputs(&["latest"], None, None)
            ),
            Decision::UpToDate
        );
    }

    #[test]
    fn classification_and_family_follow_the_tag_list() {
        assert_eq!(classify("v1.0.0", &["v1.0.0"]), RefKind::Tag);
        assert_eq!(classify("main", &[]), RefKind::Branch);
        assert_eq!(
            classify("f10ac2774dac100dfdbf014647487520a8ffe08d", &[]),
            RefKind::Commit
        );
        assert_eq!(family("v1.2.3"), Some("v".to_string()));
        assert_eq!(family("main"), None);
    }

    #[test]
    fn a_chosen_target_must_be_accepted_for_the_current_kind() {
        let tags = ["v1.0.0", "v1.1.0", "v2.0.0"];
        assert!(accepts("v1.0.0", "v2.0.0", &tags));
        assert!(!accepts("v2.0.0", "v1.1.0", &tags), "backwards is refused");
        assert!(accepts("main", "main", &tags), "branches re-sync at will");
        assert!(accepts(
            "f10ac2774dac100dfdbf014647487520a8ffe08d",
            "v2.0.0",
            &tags
        ));
    }
}
