//! `profiles.yaml`: recommended hook selections. Only their references to the
//! catalog are checked here; prek validates the `builtin` ids.

use std::collections::HashSet;
use std::path::Path;

use indexmap::IndexMap;
use serde::Deserialize;

use crate::domain::finding::{Code, Finding};
use crate::infra::{fs, yaml};

pub const PROFILES_FILE: &str = "profiles.yaml";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProfilesFile {
    profiles: IndexMap<String, Profile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    #[serde(rename = "detect")]
    _detect: Vec<String>,
    #[serde(rename = "ask")]
    _ask: Vec<String>,
    light: Level,
    default: Level,
    strict: Level,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Level {
    #[serde(default)]
    builtin: Vec<HookUse>,
    #[serde(default)]
    catalog: Vec<HookUse>,
}

/// A consumer hook entry; its other keys are prek's business.
#[derive(Deserialize)]
struct HookUse {
    id: String,
    alias: Option<String>,
}

/// Problems in `profiles.yaml`, given the hook ids the catalog exports. A
/// repository without the file has none.
pub fn findings(root: &Path, exported: &HashSet<&str>) -> Vec<Finding> {
    let path = root.join(PROFILES_FILE);
    if !path.exists() {
        return Vec::new();
    }
    let parsed = fs::read(&path)
        .map_err(|error| error.to_string())
        .and_then(|text| yaml::from_str::<ProfilesFile>(&text).map_err(|error| error.to_string()));
    let file = match parsed {
        Ok(file) => file,
        Err(error) => {
            return vec![Finding::error(Code::ProfileInvalid, PROFILES_FILE, error)];
        }
    };

    let mut findings = Vec::new();
    for (name, profile) in &file.profiles {
        for (label, level) in [
            ("light", &profile.light),
            ("default", &profile.default),
            ("strict", &profile.strict),
        ] {
            for hook in &level.catalog {
                if !exported.contains(hook.id.as_str()) {
                    findings.push(
                        Finding::error(
                            Code::ProfileInvalid,
                            PROFILES_FILE,
                            format!("{name}.{label}: the catalog exports no hook `{}`", hook.id),
                        )
                        .with_hint("replace or remove the hook in profiles.yaml"),
                    );
                }
            }
            let mut seen = HashSet::new();
            for hook in level.builtin.iter().chain(&level.catalog) {
                let key = hook.alias.as_ref().unwrap_or(&hook.id);
                if !seen.insert(key) {
                    findings.push(Finding::error(
                        Code::ProfileInvalid,
                        PROFILES_FILE,
                        format!("{name}.{label}: `{key}` is listed twice"),
                    ));
                }
            }
        }
    }
    findings
}

#[cfg(test)]
mod tests {
    use super::*;

    fn messages(text: &str) -> Vec<String> {
        let dir = tempfile::tempdir().expect("tempdir");
        fs::write_atomic(&dir.path().join(PROFILES_FILE), text).expect("profiles");
        findings(dir.path(), &HashSet::from(["ruff", "task-run"]))
            .into_iter()
            .map(|finding| finding.message)
            .collect()
    }

    #[test]
    fn unknown_and_repeated_hooks_are_errors() {
        let text = concat!(
            "profiles:\n  python:\n    detect: []\n    ask: []\n",
            "    light:\n      catalog:\n        - id: gone\n        - id: ruff\n          args: [x]\n        - id: ruff\n",
            "    default:\n      builtin:\n        - id: only-prek-knows\n",
            "    strict:\n      catalog:\n        - {id: task-run, alias: a}\n        - {id: task-run, alias: b}\n",
        );
        assert_eq!(
            messages(text),
            [
                "python.light: the catalog exports no hook `gone`",
                "python.light: `ruff` is listed twice",
            ]
        );
    }

    #[test]
    fn a_misspelled_key_is_an_error_and_a_missing_file_is_not() {
        assert_eq!(messages("profiles:\n  a:\n    lite: {}\n").len(), 1);
        let empty = tempfile::tempdir().expect("tempdir");
        assert!(findings(empty.path(), &HashSet::new()).is_empty());
    }
}
