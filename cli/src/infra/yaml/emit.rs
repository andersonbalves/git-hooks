//! Emitting the YAML this tool owns: new blocks in `mirrors.yaml` and whole
//! lock files.
//!
//! Everything here is written in one deterministic shape so that the editor
//! in `edit.rs` always finds what it expects, and callers parse the result
//! back to prove it means what was intended.

use std::sync::LazyLock;

use regex::Regex;

use crate::domain::hook::string_of;
use crate::domain::lock::LockFile;
use crate::domain::manifest::{MirrorEntry, PinValue, Pins};

static ALWAYS_QUOTED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^(?:y|yes|n|no|true|false|on|off|null|~|nan)$|^[+-]?(?:\d[\d_]*(?:\.\d*)?|\.\d+)(?:e[+-]?\d+)?$|^0[xob][0-9a-f_]+$",
    )
    .expect("valid regex")
});

/// A string as a YAML scalar: plain when nothing could misread it, double
/// quoted otherwise.
pub fn scalar(value: &str) -> String {
    let plain = !value.is_empty()
        && value.trim() == value
        && !value.contains(['\n', '\t'])
        && !value.contains(": ")
        && !value.contains(" #")
        && !value.ends_with(':')
        && leading_char_is_plain(value)
        && !ALWAYS_QUOTED.is_match(value);
    match plain {
        true => value.to_string(),
        false => serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_string()),
    }
}

/// Whether a plain scalar may start the way `value` does: a letter, a digit,
/// `_`, or a `-` that is not the start of a list item.
fn leading_char_is_plain(value: &str) -> bool {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) if first.is_alphanumeric() || first == '_' => true,
        Some('-') => chars.next().is_some_and(|second| !second.is_whitespace()),
        _ => false,
    }
}

/// `[a, b]` out of a list of scalars.
pub fn flow_list(items: &[String]) -> String {
    let items: Vec<String> = items.iter().map(|item| scalar(item)).collect();
    format!("[{}]", items.join(", "))
}

/// One pin as written after `hook: `.
pub fn pin(pin: &PinValue) -> String {
    match pin {
        PinValue::One(one) => scalar(one),
        PinValue::Many(many) => flow_list(many),
    }
}

/// The children of a `pins:` key.
pub fn pins(pins: &Pins) -> Vec<String> {
    pins.iter()
        .map(|(hook, value)| format!("{}: {}", scalar(hook.as_str()), pin(value)))
        .collect()
}

/// A manifest entry as the children of its `<slug>:` key.
pub fn manifest_entry(entry: &MirrorEntry) -> Vec<String> {
    let mut lines = vec![format!("category: {}", scalar(entry.category.as_str()))];
    if !entry.enabled {
        lines.push("enabled: false".to_string());
    }
    let optional = |lines: &mut Vec<String>, key: &str, value: &Option<String>| {
        if let Some(value) = value {
            lines.push(format!("{key}: {}", scalar(value)));
        }
    };
    optional(&mut lines, "upstream", &entry.upstream);
    optional(&mut lines, "github_mirror_url", &entry.github_mirror_url);
    if let Some(reference) = &entry.reference {
        lines.push(format!("ref: {}", scalar(reference.as_str())));
    }
    optional(&mut lines, "license", &entry.license);
    if !entry.pins.is_empty() {
        lines.push("pins:".to_string());
        lines.extend(pins(&entry.pins).into_iter().map(indent));
    }
    if !entry.disabled_hooks.is_empty() {
        let ids: Vec<String> = entry
            .disabled_hooks
            .iter()
            .map(ToString::to_string)
            .collect();
        lines.push(format!("disabled_hooks: {}", flow_list(&ids)));
    }
    if !entry.drop.is_empty() {
        lines.push("drop:".to_string());
        for drop in &entry.drop {
            lines.push(format!("  - id: {}", scalar(drop.id.as_str())));
            if let Some(reason) = &drop.reason {
                lines.push(format!("    reason: {}", scalar(reason)));
            }
        }
    }
    if !entry.overrides.is_empty() {
        lines.push("overrides:".to_string());
        for (hook, value) in &entry.overrides {
            lines.extend(
                key_value(&scalar(hook.as_str()), value)
                    .into_iter()
                    .map(indent),
            );
        }
    }
    if !entry.extra_files.is_empty() {
        lines.push(format!("extra_files: {}", flow_list(&entry.extra_files)));
    }
    lines
}

/// `key: value` as one line, or `key:` followed by an indented block.
pub fn key_value(key: &str, value: &serde_json::Value) -> Vec<String> {
    match value {
        serde_json::Value::Object(fields) if !fields.is_empty() => {
            let mut lines = vec![format!("{key}:")];
            for (name, field) in fields {
                lines.extend(key_value(&scalar(name), field).into_iter().map(indent));
            }
            lines
        }
        serde_json::Value::Array(items)
            if !items.is_empty() && items.iter().all(|i| string_of(i).is_some()) =>
        {
            let items: Vec<String> = items.iter().filter_map(string_of).collect();
            vec![format!("{key}: {}", flow_list(&items))]
        }
        serde_json::Value::Array(items) => {
            let mut lines = vec![format!("{key}:")];
            for item in items {
                lines.extend(
                    value_lines(item)
                        .into_iter()
                        .map(|line| format!("  {line}")),
                );
            }
            lines
        }
        serde_json::Value::Object(_) => vec![format!("{key}: {{}}")],
        other => vec![format!("{key}: {}", value_scalar(other))],
    }
}

fn value_lines(value: &serde_json::Value) -> Vec<String> {
    match value {
        serde_json::Value::Object(fields) => {
            let mut lines: Vec<String> = Vec::new();
            for (name, field) in fields {
                let nested = key_value(&scalar(name), field);
                lines.extend(nested.into_iter().enumerate().map(|(index, line)| {
                    if index == 0 {
                        format!("- {line}")
                    } else {
                        format!("  {line}")
                    }
                }));
            }
            lines
        }
        other => vec![format!("- {}", value_scalar(other))],
    }
}

fn value_scalar(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::String(text) => scalar(text),
        serde_json::Value::Null => "null".to_string(),
        other => other.to_string(),
    }
}

fn indent(line: String) -> String {
    if line.is_empty() {
        line
    } else {
        format!("  {line}")
    }
}

/// A whole lock file, header comment included.
pub fn lock(lock: &LockFile) -> String {
    let mut lines = vec![
        "# Managed by `harness-tui sync`. Do not edit by hand: change `ref` in".to_string(),
        "# mirrors.yaml, then run `harness-tui sync` again.".to_string(),
        format!("ref: {}", scalar(lock.reference.as_str())),
    ];
    lines.push(match &lock.commit {
        Some(sha) => format!("commit: {}", sha),
        None => "commit: null".to_string(),
    });
    if let Some(synced) = lock.synced {
        lines.push(format!("synced: \"{}\"", synced.format("%Y-%m-%d")));
    }
    if let Some(branch) = &lock.branch {
        lines.push(format!("branch: {}", scalar(branch)));
    }
    if let Some(license) = &lock.license {
        lines.push(format!("license: {}", scalar(license)));
    }
    lines.push("files:".to_string());
    for (name, digest) in &lock.files {
        lines.push(format!("  {}: {digest}", scalar(name)));
    }
    format!("{}\n", lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::ids::{Category, HookId, RefName, Slug};
    use chrono::NaiveDate;
    use indexmap::indexmap;

    #[test]
    fn scalars_are_quoted_only_when_yaml_could_misread_them() {
        assert_eq!(scalar("v0.17.6"), "v0.17.6");
        assert_eq!(scalar("ruff==0.17.6"), "ruff==0.17.6");
        assert_eq!(scalar("Apache-2.0 OR MIT"), "Apache-2.0 OR MIT");
        assert_eq!(scalar("https://github.com/a/b"), "https://github.com/a/b");
        assert_eq!(scalar("cli:typos-cli:1.52.2"), "cli:typos-cli:1.52.2");
        assert_eq!(scalar("1.0"), "\"1.0\"", "a float to YAML");
        assert_eq!(scalar("no"), "\"no\"", "a boolean to YAML 1.1");
        assert_eq!(scalar(""), "\"\"");
        assert_eq!(scalar("a: b"), "\"a: b\"");
        assert_eq!(scalar("x #y"), "\"x #y\"");
        assert_eq!(scalar("- item"), "\"- item\"");
        assert_eq!(scalar("--format"), "--format");
        assert_eq!(scalar("-"), "\"-\"");
    }

    #[test]
    fn every_scalar_survives_a_yaml_round_trip() {
        let values = [
            "v1.0", "1.0", "0644", "no", "NULL", "0x1f", "a b", "x:", "#c", "1e3", "é",
        ];
        let text = values
            .iter()
            .map(|value| format!("- {}\n", scalar(value)))
            .collect::<String>();
        let back: Vec<String> = crate::infra::yaml::from_str(&text).expect("yaml");
        assert_eq!(back, values);
    }

    #[test]
    fn a_lock_round_trips_through_its_own_text() {
        let value = LockFile {
            reference: RefName::parse("v1.0.0").unwrap(),
            commit: Some(
                crate::domain::ids::Sha::parse("9026c9127e153371d7a78dfcb0c45ae2046a3d10").unwrap(),
            ),
            synced: Some(NaiveDate::from_ymd_opt(2026, 11, 30).unwrap()),
            branch: Some("main".into()),
            license: Some("MIT".into()),
            files: indexmap! {
                ".pre-commit-hooks.yaml".to_string() => "de4d".to_string(),
                "LICENSE".to_string() => "cfc7".to_string(),
            }
            .into_iter()
            .collect(),
        };
        let text = lock(&value);
        assert!(text.starts_with("# Managed by `harness-tui sync`"));
        assert!(text.ends_with("  LICENSE: cfc7\n"));
        let back: LockFile = crate::infra::yaml::from_str(&text).expect("lock parses back");
        assert_eq!(back, value);
    }

    #[test]
    fn manifest_entries_render_the_shape_the_editor_expects() {
        let entry = MirrorEntry {
            category: Category::parse("commons").unwrap(),
            enabled: true,
            upstream: None,
            github_mirror_url: None,
            reference: Some(RefName::parse("v1.52.2").unwrap()),
            license: None,
            pins: indexmap! {
                HookId::parse("typos").unwrap() => PinValue::One("typos==1.52.2".into()),
                HookId::parse("nbqa").unwrap() => PinValue::Many(vec!["a==1".into(), "b==2".into()]),
            },
            disabled_hooks: Vec::new(),
            drop: Vec::new(),
            overrides: indexmap! {
                HookId::parse("typos").unwrap() => serde_json::json!({"args": ["--format", "long"]}),
            },
            extra_files: vec!["setup.py".into()],
        };
        let text = format!(
            "mirrors:\n  a/b:\n{}",
            manifest_entry(&entry)
                .into_iter()
                .map(|l| format!("    {l}\n"))
                .collect::<String>()
        );
        let back = crate::infra::yaml::parse_manifest(&text).expect("manifest parses back");
        assert_eq!(back.mirrors[&Slug::parse("a/b").unwrap()], entry);
        assert!(text.contains("nbqa: [a==1, b==2]\n"));
        assert!(
            text.contains("    overrides:\n      typos:\n        args: [--format, long]\n"),
            "{text}"
        );
    }
}
