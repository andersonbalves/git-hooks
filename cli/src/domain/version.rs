//! Deciding what "there is an update" means for a mirror's ref.
//!
//! A ref is a tag, a branch or a commit, but which one is a fact about the
//! upstream, not about the string (except for full SHAs). Everything here is
//! pure: callers pass the tags and heads GitHub reported and get a decision.

use std::cmp::Ordering;

use semver::{Prerelease, Version};

use super::ids::is_commit_like;

/// Version order as these repositories mean it.
///
/// Strict semver sorts numeric pre-release identifiers below alphanumeric
/// ones, which makes `4.0.0-alpha.8` sort *below* `4.0.0-alpha.3-1`: the
/// `-1` re-publication suffix then looks like a newer version. The rule here
/// keeps semver order except that a numeric identifier compares against the
/// leading digits of an alphanumeric one, so `alpha.8` stays above
/// `alpha.3-1` and below `alpha.10`.
pub fn compare(a: &Version, b: &Version) -> Ordering {
    a.major
        .cmp(&b.major)
        .then(a.minor.cmp(&b.minor))
        .then(a.patch.cmp(&b.patch))
        .then_with(|| compare_prerelease(&a.pre, &b.pre))
}

fn compare_prerelease(a: &Prerelease, b: &Prerelease) -> Ordering {
    match (a.is_empty(), b.is_empty()) {
        (true, true) => Ordering::Equal,
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
        (false, false) => {
            let mut left = a.as_str().split('.');
            let mut right = b.as_str().split('.');
            loop {
                match (left.next(), right.next()) {
                    (None, None) => return Ordering::Equal,
                    (None, Some(_)) => return Ordering::Less,
                    (Some(_), None) => return Ordering::Greater,
                    (Some(x), Some(y)) => {
                        let order = compare_identifier(x, y);
                        if order != Ordering::Equal {
                            return order;
                        }
                    }
                }
            }
        }
    }
}

fn compare_identifier(x: &str, y: &str) -> Ordering {
    let xn = x.parse::<u64>();
    let yn = y.parse::<u64>();
    match (xn, yn) {
        (Ok(xn), Ok(yn)) => return xn.cmp(&yn),
        // One side is a plain number. When the other starts with digits, the
        // leading numbers decide and a longer tail is the later re-release:
        // `3` < `3-1` < `4` < `8` < `10`, which is what publishers mean by
        // those tags. Without leading digits the word sorts after, as semver
        // spells it.
        (Ok(xn), Err(_)) => {
            return leading_number(y).map_or(Ordering::Less, |yn| xn.cmp(&yn).then(Ordering::Less));
        }
        (Err(_), Ok(yn)) => {
            return leading_number(x)
                .map_or(Ordering::Greater, |xn| xn.cmp(&yn).then(Ordering::Greater));
        }
        (Err(_), Err(_)) => {}
    }
    x.cmp(y)
}

fn leading_number(text: &str) -> Option<u64> {
    match digits_len(text) {
        0 => None,
        digits => text[..digits].parse::<u64>().ok(),
    }
}

fn digits_len(text: &str) -> usize {
    text.chars()
        .take_while(|character| character.is_ascii_digit())
        .count()
}

/// The first point in `tag` from which the rest parses as `major.minor.patch`.
/// The text before it is the tag family's prefix (`v`, `cli-v`, nothing...).
pub fn split_version(tag: &str) -> Option<(&str, Version)> {
    (0..tag.len()).find_map(|start| {
        let rest = tag.get(start..)?;
        Version::parse(rest)
            .ok()
            .map(|version| (&tag[..start], version))
    })
}

/// The version part of a ref, without its prefix: `v1.2.3` gives `1.2.3`.
pub fn version_text(tag: &str) -> Option<&str> {
    split_version(tag).map(|(prefix, _)| &tag[prefix.len()..])
}

/// Whether a ref is pinned by its full commit SHA rather than a movable name.
pub fn is_commit_ref(reference: &str) -> bool {
    is_commit_like(reference)
}

/// Tags newer than `current`, ascending.
///
/// Only tags of the same family count: the prefix before the version must be
/// identical, so `cli-v2.0.0` is never proposed for a mirror on `v1.9.0`.
/// Pre-releases are only proposed to mirrors already on a pre-release.
pub fn newer_tags<'a>(current: &str, tags: &[&'a str]) -> Vec<&'a str> {
    let Some((prefix, current_version)) = split_version(current) else {
        return Vec::new();
    };
    let accept_pre_releases = !current_version.pre.is_empty();
    let mut newer: Vec<(Version, &'a str)> = tags
        .iter()
        .filter(|tag| **tag != current)
        .filter_map(|tag| {
            let (tag_prefix, version) = split_version(tag)?;
            let eligible = tag_prefix == prefix
                && compare(&version, &current_version) == Ordering::Greater
                && (accept_pre_releases || version.pre.is_empty());
            eligible.then_some((version, *tag))
        })
        .collect();
    newer.sort_by(|(a, ta), (b, tb)| compare(a, b).then(ta.cmp(tb)));
    newer.into_iter().map(|(_, tag)| tag).collect()
}

/// The newest eligible tag for a mirror, if any.
pub fn latest_tag<'a>(current: &str, tags: &[&'a str]) -> Option<&'a str> {
    newer_tags(current, tags).pop()
}

/// What the upstream says a ref is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefKind {
    Tag,
    Branch,
    Commit,
}

impl RefKind {
    /// A full SHA is a commit; otherwise the tag list decides, and anything
    /// that is not a tag is resolved as a branch upstream.
    pub fn classify(reference: &str, tags: &[&str]) -> Self {
        if is_commit_ref(reference) {
            Self::Commit
        } else if tags.contains(&reference) {
            Self::Tag
        } else {
            Self::Branch
        }
    }
}

/// Whether moving between two versions may break users under semver: a new
/// major, or a new minor while still on `0.x`.
pub fn may_break(from: &str, to: &str) -> bool {
    match (split_version(from), split_version(to)) {
        (Some((_, from)), Some((_, to))) => {
            from.major != to.major || (from.major == 0 && from.minor != to.minor)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_semver_breaking_moves_are_flagged() {
        assert!(may_break("v1.9.0", "v2.0.0"));
        assert!(may_break("v0.24.2", "v0.25.0"));
        assert!(!may_break("v2.6.9", "v2.7.0"));
        assert!(!may_break("0.22.2", "0.22.3"));
        assert!(!may_break("main", "main"));
    }

    fn tags<'a>(values: &[&'a str]) -> Vec<&'a str> {
        values.to_vec()
    }

    #[test]
    fn dbg_order() {
        let all = vec![
            "v4.0.0-alpha.3",
            "v4.0.0-alpha.3-1",
            "v4.0.0-alpha.8",
            "v4.0.0-alpha.10",
        ];
        let cur = super::split_version("v4.0.0-alpha.3").unwrap().1;
        for tag in &all {
            let v = super::split_version(tag).unwrap().1;
            eprintln!("{tag}: {:?} vs current", super::compare(&v, &cur));
        }
        let a = super::split_version("v4.0.0-alpha.3-1").unwrap().1;
        let b = super::split_version("v4.0.0-alpha.8").unwrap().1;
        eprintln!("3-1 vs 8: {:?}", super::compare(&a, &b));
        let c = super::split_version("v4.0.0-alpha.10").unwrap().1;
        eprintln!("10 vs 3-1: {:?}", super::compare(&c, &a));
        eprintln!("8 vs 3: {:?}", super::compare(&b, &cur));
    }

    #[test]
    fn version_is_found_after_any_prefix() {
        assert_eq!(split_version("v0.17.6").map(|(p, _)| p), Some("v"));
        assert_eq!(split_version("1.10.0").map(|(p, _)| p), Some(""));
        assert_eq!(split_version("cli-v1.7.0").map(|(p, _)| p), Some("cli-v"));
        assert_eq!(version_text("v3.14.1-1"), Some("3.14.1-1"));
        assert_eq!(version_text("v4.0.0-alpha.8"), Some("4.0.0-alpha.8"));
        assert_eq!(split_version("latest"), None);
        assert_eq!(
            split_version("v1.0"),
            None,
            "two components are not a release"
        );
    }

    #[test]
    fn newer_tags_stay_in_the_family_and_prefer_stable() {
        let all = tags(&[
            "v0.17.6",
            "v0.17.10",
            "v0.18.0",
            "v0.9.0",
            "cli-v9.0.0",
            "v1.0.0-rc.1",
            "v0.18.1",
        ]);
        assert_eq!(
            newer_tags("v0.17.6", &all),
            ["v0.17.10", "v0.18.0", "v0.18.1"]
        );
        assert_eq!(latest_tag("v0.17.6", &all), Some("v0.18.1"));
        assert_eq!(newer_tags("v0.18.1", &all), Vec::<&str>::new());
    }

    #[test]
    fn pre_releases_are_only_proposed_to_pre_releases() {
        let all = tags(&[
            "v3.5.0",
            "v4.0.0-alpha.8",
            "v4.0.0-beta.1",
            "v4.0.0",
            "v5.0.0-rc.1",
        ]);
        assert_eq!(newer_tags("v3.5.0", &all), ["v4.0.0"]);
        assert_eq!(
            newer_tags("v4.0.0-alpha.8", &all),
            ["v4.0.0-beta.1", "v4.0.0", "v5.0.0-rc.1"]
        );
    }

    fn newest_stable(tags: &[&str]) -> Option<String> {
        super::super::check::newest_stable_tag(tags)
    }

    #[test]
    fn a_dash_suffix_is_a_re_release_not_a_newer_version() {
        // mirrors-prettier publishes `v4.0.0-alpha.3-1` as a rebuilt alpha.3;
        // strict semver would rank it above alpha.8.
        let all = tags(&[
            "v4.0.0-alpha.3",
            "v4.0.0-alpha.3-1",
            "v4.0.0-alpha.8",
            "v4.0.0-alpha.10",
        ]);
        assert_eq!(newer_tags("v4.0.0-alpha.8", &all), ["v4.0.0-alpha.10"]);
        assert_eq!(
            newer_tags("v4.0.0-alpha.3", &all),
            ["v4.0.0-alpha.3-1", "v4.0.0-alpha.8", "v4.0.0-alpha.10"]
        );
        assert_eq!(
            newest_stable(&all),
            None,
            "newest_stable ignores pre-releases"
        );
        let stable = tags(&["v1.0.0", "v1.0.0-2", "v2.0.0"]);
        assert_eq!(newest_stable(&stable), Some("v2.0.0".to_string()));
        let suffixed = tags(&["1.0.0", "1.0.0-1", "1.0.1"]);
        assert_eq!(newest_stable(&suffixed), Some("1.0.1".to_string()));
    }

    #[test]
    fn unversioned_and_unparsable_refs_never_compare() {
        assert!(newer_tags("main", &tags(&["v1.0.0"])).is_empty());
        assert!(
            newer_tags(
                "f10ac2774dac100dfdbf014647487520a8ffe08d",
                &tags(&["v1.0.0"])
            )
            .is_empty()
        );
    }

    #[test]
    fn refs_are_classified_against_the_tag_list() {
        assert_eq!(
            RefKind::classify("v6.0.0", &tags(&["v6.0.0"])),
            RefKind::Tag
        );
        assert_eq!(RefKind::classify("v6.0.0", &tags(&[])), RefKind::Branch);
        assert_eq!(RefKind::classify("main", &tags(&[])), RefKind::Branch);
        assert_eq!(
            RefKind::classify("f10ac2774dac100dfdbf014647487520a8ffe08d", &tags(&[])),
            RefKind::Commit
        );
    }
}
