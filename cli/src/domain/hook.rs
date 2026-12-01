//! One hook definition as found in a `.pre-commit-hooks.yaml`.
//!
//! Hooks keep every key upstream wrote, in upstream order: the generated
//! manifest and the docs are built from them and must not lose information.
//! Typed accessors read the keys the catalog cares about.

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

use super::ids::HookId;

/// A hook mapping with its `id` promoted to a validated field.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(try_from = "HookMap")]
pub struct Hook {
    pub id: HookId,
    /// Every key in file order, including `id`.
    pub fields: IndexMap<String, serde_json::Value>,
}

/// A raw hook mapping, before `id` has been checked.
pub type HookMap = IndexMap<String, serde_json::Value>;

#[derive(Debug, thiserror::Error)]
pub enum HookError {
    #[error("every hook needs a string `id`, found {found}")]
    MissingId { found: String },
}

impl TryFrom<HookMap> for Hook {
    type Error = HookError;

    fn try_from(fields: HookMap) -> Result<Self, Self::Error> {
        let found = fields.get("id").cloned().unwrap_or(serde_json::Value::Null);
        let id = string_of(&found)
            .ok_or_else(|| HookError::MissingId {
                found: found.to_string(),
            })?
            .parse()
            .map_err(|_| HookError::MissingId {
                found: found.to_string(),
            })?;
        Ok(Self { id, fields })
    }
}

impl Serialize for Hook {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;

        let mut map = serializer.serialize_map(Some(self.fields.len()))?;
        map.serialize_entry("id", self.id.as_str())?;
        for (key, value) in &self.fields {
            if key != "id" {
                map.serialize_entry(key, value)?;
            }
        }
        map.end()
    }
}

/// Scalars as pre-commit would read them: strings stay, numbers and booleans
/// become their textual form, anything else is not a scalar.
pub fn string_of(value: &serde_json::Value) -> Option<String> {
    match value {
        serde_json::Value::String(text) => Some(text.clone()),
        serde_json::Value::Number(number) => Some(number.to_string()),
        serde_json::Value::Bool(flag) => Some(flag.to_string()),
        _ => None,
    }
}

/// A hook key read as a list: absent or null is empty, a list is itself, a
/// scalar is a single item. Non-scalars inside a list are skipped.
pub fn list_of(value: Option<&serde_json::Value>) -> Vec<String> {
    match value {
        None | Some(serde_json::Value::Null) => Vec::new(),
        Some(serde_json::Value::Array(items)) => items.iter().filter_map(string_of).collect(),
        Some(scalar) => string_of(scalar).into_iter().collect(),
    }
}

impl Hook {
    /// Builds hooks from parsed mappings, rejecting any without a usable id.
    pub fn from_maps(maps: Vec<HookMap>) -> Result<Vec<Self>, HookError> {
        maps.into_iter().map(Self::try_from).collect()
    }

    pub fn language(&self) -> &str {
        self.string("language").unwrap_or("system")
    }

    pub fn entry(&self) -> Option<&str> {
        self.string("entry")
    }

    pub fn name(&self) -> &str {
        self.string("name").unwrap_or(self.id.as_str())
    }

    pub fn description(&self) -> &str {
        self.string("description").unwrap_or("")
    }

    pub fn args(&self) -> Vec<String> {
        self.list("args")
    }

    pub fn stages(&self) -> Vec<String> {
        self.list("stages")
    }

    pub fn additional_dependencies(&self) -> Vec<String> {
        self.list("additional_dependencies")
    }

    pub fn pass_filenames(&self) -> bool {
        self.flag("pass_filenames").unwrap_or(true)
    }

    pub fn always_run(&self) -> bool {
        self.flag("always_run").unwrap_or(false)
    }

    fn string(&self, key: &str) -> Option<&str> {
        match self.fields.get(key) {
            Some(serde_json::Value::String(text)) => Some(text),
            _ => None,
        }
    }

    fn flag(&self, key: &str) -> Option<bool> {
        self.fields.get(key).and_then(serde_json::Value::as_bool)
    }

    fn list(&self, key: &str) -> Vec<String> {
        list_of(self.fields.get(key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hook(fields: &[(&str, serde_json::Value)]) -> Hook {
        Hook::try_from(
            fields
                .iter()
                .map(|(key, value)| (key.to_string(), value.clone()))
                .collect::<HookMap>(),
        )
        .expect("valid hook")
    }

    #[test]
    fn accessors_apply_pre_commit_defaults() {
        let hook = hook(&[
            ("id", "x".into()),
            ("stages", serde_json::json!(["pre-commit", "pre-push"])),
            ("types_or", serde_json::json!(["jupyter", "markdown"])),
        ]);
        assert_eq!(hook.language(), "system");
        assert_eq!(hook.name(), "x");
        assert!(hook.pass_filenames());
        assert!(!hook.always_run());
        assert_eq!(hook.stages(), ["pre-commit", "pre-push"]);
        assert_eq!(hook.additional_dependencies(), Vec::<String>::new());
    }

    #[test]
    fn numbers_and_booleans_read_as_text() {
        let hook = hook(&[
            ("id", "x".into()),
            ("verbose", serde_json::json!(true)),
            ("language_version", serde_json::json!(3.12)),
        ]);
        assert_eq!(hook.fields["verbose"], serde_json::json!(true));
        assert_eq!(
            string_of(&hook.fields["language_version"]).as_deref(),
            Some("3.12")
        );
    }

    #[test]
    fn a_hook_without_an_id_is_rejected() {
        assert!(Hook::try_from(HookMap::new()).is_err());
        assert!(
            Hook::try_from(
                [("id".to_string(), serde_json::json!(["a", "b"]))]
                    .into_iter()
                    .collect::<HookMap>(),
            )
            .is_err()
        );
    }

    #[test]
    fn serialization_keeps_id_first_and_every_other_key() -> serde_json::Result<()> {
        let hook = hook(&[("language", "python".into()), ("id", "x".into())]);
        let json = serde_json::to_value(&hook)?;
        assert_eq!(json, serde_json::json!({"id": "x", "language": "python"}));
        let keys: Vec<&String> = json
            .as_object()
            .map(|o| o.keys().collect())
            .unwrap_or_default();
        assert_eq!(keys, ["id", "language"]);
        Ok(())
    }
}
