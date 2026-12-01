//! Proposing pin bumps.
//!
//! Pins carry the version of the tool a hook installs, and that version
//! usually tracks the mirror's own ref (`ref: v0.17.6` with
//! `ruff-check: ruff==0.17.6`). A bump is therefore proposed for every pin
//! that mentions the old ref's version, and only for those: a pin that does
//! not track the ref is somebody's deliberate choice and is left alone.

use super::ids::HookId;
use super::manifest::{PinValue, Pins};
use super::version::version_text;

/// One proposed pin change, shown for confirmation before it is applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinBump {
    pub hook: HookId,
    pub from: PinValue,
    pub to: PinValue,
}

impl PinBump {
    /// The hooks whose pins should move from `old_ref` to `new_ref`.
    pub fn propose(pins: &Pins, old_ref: &str, new_ref: &str) -> Vec<Self> {
        let Some(rewrite) = version_rewrite(old_ref, new_ref) else {
            return Vec::new();
        };
        pins.iter()
            .filter_map(|(hook, from)| {
                let to = from.try_map_each(&|item| rewrite(item))?;
                Some(Self {
                    hook: hook.clone(),
                    from: from.clone(),
                    to,
                })
            })
            .collect()
    }
}

/// A function that replaces the old version with the new one inside a
/// requirement, keeping the `v` if the requirement had one. `None` when
/// either ref has no version to speak of.
fn version_rewrite(old_ref: &str, new_ref: &str) -> Option<impl Fn(&str) -> Option<String>> {
    let old = version_text(old_ref)?;
    let new = version_text(new_ref)?;
    Some(move |text: &str| {
        [
            (format!("v{old}"), format!("v{new}")),
            (old.to_string(), new.to_string()),
        ]
        .into_iter()
        .find_map(|(from, to)| text.contains(&from).then(|| text.replace(&from, &to)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use indexmap::indexmap;

    #[test]
    fn pins_that_track_the_ref_are_bumped_with_or_without_the_v() {
        let pins: Pins = indexmap! {
            HookId::parse("ruff-check").unwrap() => PinValue::One("ruff==0.17.6".into()),
            HookId::parse("typos-src").unwrap() => PinValue::One("cli:typos-cli:0.17.6".into()),
        };
        let bumps = PinBump::propose(&pins, "v0.17.6", "v0.18.0");
        assert_eq!(bumps.len(), 2);
        assert_eq!(bumps[0].to.to_list(), ["ruff==0.18.0"]);
        assert_eq!(bumps[1].to.to_list(), ["cli:typos-cli:0.18.0"]);
    }

    #[test]
    fn pins_on_another_version_are_left_alone() {
        let pins: Pins = indexmap! {
            HookId::parse("nbqa-black").unwrap() => PinValue::Many(vec![
                "black==25.1.0".into(),
                "nbqa==1.10.0".into(),
            ]),
        };
        let bumps = PinBump::propose(&pins, "1.10.0", "1.11.0");
        assert_eq!(bumps.len(), 1);
        assert_eq!(
            bumps[0].to.to_list(),
            ["black==25.1.0", "nbqa==1.11.0"],
            "only the requirement that tracks the ref moves"
        );
    }

    #[test]
    fn nothing_is_proposed_for_branches_or_commits() {
        let pins: Pins = indexmap! {
            HookId::parse("a").unwrap() => PinValue::One("a==1.0.0".into()),
        };
        assert!(PinBump::propose(&pins, "main", "abc").is_empty());
        assert!(PinBump::propose(&pins, "v1.0", "v1.1").is_empty());
    }

    #[test]
    fn a_short_version_is_not_matched_inside_a_longer_one() {
        let pins: Pins = indexmap! {
            HookId::parse("a").unwrap() => PinValue::One("a==1.0.0".into()),
        };
        let bumps = PinBump::propose(&pins, "v1.0", "v1.1");
        assert!(bumps.is_empty(), "v1.0 is not a release version");
    }
}
