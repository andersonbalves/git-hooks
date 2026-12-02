//! The `README.md` of each mirror directory: what is mirrored, how it was
//! adapted, and how to move it to a new version.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use indexmap::IndexMap;
use serde_json::Value;

use crate::domain::catalog::HOOKS_FILE;
use crate::domain::ids::{HookId, Sha, Slug};
use crate::domain::manifest::{DropEntry, PinValue, Pins};

/// Everything one mirror's README states.
#[derive(Debug, Clone, PartialEq)]
pub struct ReadmeInput {
    pub slug: Slug,
    pub upstream: String,
    pub reference: String,
    pub commit: Option<Sha>,
    pub synced: Option<NaiveDate>,
    /// The license the catalog exports (manifest override, else detected).
    pub license: String,
    /// The upstream default branch, when known.
    pub branch: Option<String>,
    pub pins: Pins,
    pub disabled_hooks: Vec<HookId>,
    pub dropped: Vec<DropEntry>,
    pub overrides: IndexMap<HookId, Value>,
    /// Mirrored files by name; only the names are listed.
    pub mirrored: BTreeMap<String, String>,
}

pub fn render(input: &ReadmeInput) -> String {
    let ReadmeInput {
        slug,
        upstream,
        reference,
        commit,
        synced,
        license,
        branch,
        pins,
        disabled_hooks,
        dropped,
        overrides,
        mirrored,
    } = input;

    let mut out = vec![
        format!("# {slug} (internal mirror)"),
        String::new(),
        format!("Upstream pre-commit hook definitions mirrored from [`{upstream}`]({upstream})."),
        String::new(),
        "## Upstream Sync Metadata".to_string(),
        String::new(),
        "| Field | Value |".to_string(),
        "| :--- | :--- |".to_string(),
        format!("| **Upstream Repository** | {upstream} |"),
        format!("| **Synced Version / Tag** | `{reference}` |"),
        format!(
            "| **Synced Commit SHA** | `{}` |",
            commit.as_ref().map_or("unknown", Sha::short)
        ),
        format!(
            "| **Last Synced Date** | {} |",
            synced.map_or("unknown".to_string(), |date| date
                .format("%Y-%m-%d")
                .to_string())
        ),
        format!("| **License** | `{license}` (mirrored `LICENSE*` files below) |"),
        String::new(),
        "## Quick Update Links".to_string(),
        String::new(),
        format!("- **Releases / Tags:** {upstream}/tags"),
    ];
    if let Some(branch) = branch.as_deref().filter(|branch| !branch.is_empty()) {
        out.push(format!(
            "- **Diff since last sync:** {upstream}/compare/{reference}...{branch}"
        ));
    }
    out.extend([
        format!("- **Upstream `{HOOKS_FILE}` history:** {upstream}/commits?path={HOOKS_FILE}"),
        String::new(),
        "## Synced Files & Local Modifications".to_string(),
        String::new(),
        format!(
            "- `{HOOKS_FILE}` — verbatim copy from upstream `{reference}` \
             (checksum recorded in `sync.lock.yaml`)."
        ),
    ]);
    for name in mirrored.keys().filter(|name| name.as_str() != HOOKS_FILE) {
        out.push(format!(
            "- `{name}` — verbatim copy from upstream `{reference}`."
        ));
    }
    out.extend([
        "- `sync.lock.yaml` — the commit, checksums and license that `harness-tui sync` \
         recorded; do not edit by hand."
            .to_string(),
        "- `README.md` — generated from `mirrors.yaml` and `sync.lock.yaml` by \
         `harness-tui build`; do not edit by hand."
            .to_string(),
        String::new(),
    ]);

    if !pins.is_empty() {
        out.extend(["### Pins".to_string(), String::new()]);
        for (hook, pin) in pins {
            out.push(format!("- `{hook}`: {}", requirements(pin)));
        }
        out.extend([
            String::new(),
            "Injected as `additional_dependencies` when consolidating the root \
             manifest, because the upstream repository installs its own tool \
             through its own package, which is not mirrored here."
                .to_string(),
            String::new(),
        ]);
    }
    if !disabled_hooks.is_empty() {
        out.extend(["### Disabled hooks".to_string(), String::new()]);
        for hook in disabled_hooks {
            out.push(format!("- `{hook}`"));
        }
        out.push(String::new());
    }
    if !dropped.is_empty() {
        out.extend(["### Dropped hooks".to_string(), String::new()]);
        for drop in dropped {
            let reason = drop.reason.as_deref().unwrap_or("no reason given");
            out.push(format!("- `{}` — {reason}", drop.id));
        }
        out.push(String::new());
    }
    if !overrides.is_empty() {
        out.extend(["### Overrides".to_string(), String::new()]);
        for (hook, value) in overrides {
            let Value::Object(fields) = value else {
                continue;
            };
            let keys = fields
                .keys()
                .map(|key| format!("`{key}`"))
                .collect::<Vec<_>>()
                .join(", ");
            out.push(format!("- `{hook}`: {keys}"));
        }
        out.push(String::new());
    }
    if pins.is_empty() && disabled_hooks.is_empty() && dropped.is_empty() && overrides.is_empty() {
        out.extend([
            "None: the exported manifest is the verbatim upstream definition.".to_string(),
            String::new(),
        ]);
    }
    out.extend([
        "## How to Update".to_string(),
        String::new(),
        format!(
            "1. Open the **Diff since last sync** link above and inspect changes to \
             `{HOOKS_FILE}` (and license files)."
        ),
        format!(
            "2. Run `harness-tui update {slug}` to move to a newer version (it moves \
             `ref` and the pins in `mirrors.yaml`, syncs and rebuilds)."
        ),
        "3. Review the **Pins** above against the upstream change (tool versions may \
         need a bump)."
            .to_string(),
        "4. Run `harness-tui build`.".to_string(),
    ]);
    format!("{}\n", out.join("\n"))
}

/// Pin requirements as inline code, or `(none)` for an empty list.
fn requirements(pin: &PinValue) -> String {
    let items = pin.to_list();
    if items.is_empty() {
        return "(none)".to_string();
    }
    items
        .iter()
        .map(|item| format!("`{item}`"))
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slug() -> Slug {
        Slug::parse("astral-sh/ruff-pre-commit").unwrap()
    }

    fn base(
        pins: Pins,
        dropped: Vec<DropEntry>,
        overrides: IndexMap<HookId, Value>,
    ) -> ReadmeInput {
        ReadmeInput {
            slug: slug(),
            upstream: "https://github.com/astral-sh/ruff-pre-commit".to_string(),
            reference: "v0.17.6".to_string(),
            commit: Some(Sha::parse("9026c9127e153371d7a78dfcb0c45ae2046a3d10").unwrap()),
            synced: Some(NaiveDate::from_ymd_opt(2026, 11, 28).unwrap()),
            license: "Apache-2.0 OR MIT".to_string(),
            branch: None,
            pins,
            disabled_hooks: Vec::new(),
            dropped,
            overrides,
            mirrored: BTreeMap::from([
                (HOOKS_FILE.to_string(), "de4d".to_string()),
                ("LICENSE-MIT".to_string(), "5df3".to_string()),
            ]),
        }
    }

    #[test]
    fn a_mirror_without_adaptations_says_so() {
        let out = render(&base(Pins::new(), Vec::new(), IndexMap::new()));
        assert!(out.starts_with("# astral-sh/ruff-pre-commit (internal mirror)\n\n"));
        assert!(out.contains("| **Synced Commit SHA** | `9026c9127e15` |"));
        assert!(out.contains("| **Last Synced Date** | 2026-11-28 |"));
        assert!(!out.contains("/compare/"), "no branch, no compare link");
        assert!(out.contains("- `LICENSE-MIT` — verbatim copy from upstream `v0.17.6`."));
        assert!(out.contains("None: the exported manifest is the verbatim upstream definition."));
        assert!(out.ends_with("4. Run `harness-tui build`.\n"));
    }

    #[test]
    fn pins_drops_and_overrides_are_listed() {
        let pins: Pins = [(
            HookId::parse("nbqa-black").unwrap(),
            PinValue::Many(vec!["black==25.1.0".into(), "flake8==7.0.0".into()]),
        )]
        .into_iter()
        .collect();
        let dropped = vec![DropEntry {
            id: HookId::parse("lychee").unwrap(),
            reason: None,
        }];
        let overrides: IndexMap<HookId, Value> = [(
            HookId::parse("nbqa").unwrap(),
            serde_json::json!({"args": ["--x"], "stages": ["pre-push"]}),
        )]
        .into_iter()
        .collect();
        let out = render(&base(pins, dropped, overrides));
        assert!(
            out.contains("### Pins\n\n- `nbqa-black`: `black==25.1.0`, `flake8==7.0.0`\n"),
            "{out}"
        );
        assert!(out.contains("### Dropped hooks\n\n- `lychee` — no reason given\n"));
        assert!(out.contains("### Overrides\n\n- `nbqa`: `args`, `stages`\n"));
        assert!(!out.contains("None: the exported"));
    }

    #[test]
    fn a_known_branch_adds_the_compare_link_and_an_empty_pin_says_none() {
        let pins: Pins = [(HookId::parse("a").unwrap(), PinValue::Many(Vec::new()))]
            .into_iter()
            .collect();
        let mut input = base(pins, Vec::new(), IndexMap::new());
        input.branch = Some("main".to_string());
        let out = render(&input);
        assert!(out.contains(
            "- **Diff since last sync:** https://github.com/astral-sh/ruff-pre-commit/compare/v0.17.6...main\n"
        ));
        assert!(out.contains("- `a`: (none)\n"));
    }
}
