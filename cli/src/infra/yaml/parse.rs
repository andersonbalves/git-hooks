//! YAML at the edge: text goes in, domain values come out.
//!
//! Parsing is a pure function, but it is still an adapter to the outside
//! world's formats, so it lives here rather than in `domain`.

use std::fmt;

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::domain::catalog::HOOKS_FILE;
use crate::domain::finding::{Code, Finding, Subject};
use crate::domain::hook::{Hook, HookMap};
use crate::domain::manifest::{ManifestError, MirrorsFile};

/// Longest YAML error message carried into a finding.
const MAX_ERROR_LEN: usize = 400;

#[derive(Debug, thiserror::Error)]
#[error("invalid YAML: {0}")]
pub struct ParseError(String);

impl ParseError {
    fn new(error: impl fmt::Display) -> Self {
        Self(clip(error.to_string()))
    }
}

/// Parses one YAML document into `T`.
pub fn from_str<T: DeserializeOwned>(text: &str) -> Result<T, ParseError> {
    serde_saphyr::from_str(text).map_err(ParseError::new)
}

/// Serializes `T` as YAML.
pub fn to_string<T: Serialize>(value: &T) -> Result<String, ParseError> {
    serde_saphyr::to_string(value).map_err(ParseError::new)
}

/// Parses `mirrors.yaml` and applies the manifest rules.
pub fn parse_manifest(text: &str) -> Result<MirrorsFile, ManifestError> {
    let file: MirrorsFile = from_str(text).map_err(|error| ManifestError {
        findings: vec![Finding::error(
            Code::ManifestInvalid,
            Subject::Catalog,
            format!("mirrors.yaml: {error}"),
        )],
    })?;
    file.validate()?;
    Ok(file)
}

/// Parses a `.pre-commit-hooks.yaml`: a list of hooks, each with a usable id.
pub fn parse_hooks(text: &str) -> Result<Vec<Hook>, String> {
    let maps: Vec<HookMap> = from_str(text)
        .map_err(|error| format!("{HOOKS_FILE}: {error}"))
        .map_err(clip)?;
    Hook::from_maps(maps).map_err(|error| clip(format!("{HOOKS_FILE}: {error}")))
}

fn clip(message: impl AsRef<str>) -> String {
    let message = message.as_ref();
    if message.len() <= MAX_ERROR_LEN {
        return message.to_string();
    }
    let mut end = MAX_ERROR_LEN;
    while !message.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &message[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hooks_parse_into_typed_values() {
        let hooks = parse_hooks("- id: a\n  language: python\n- id: b\n").expect("hooks");
        assert_eq!(
            hooks.iter().map(|h| h.id.as_str()).collect::<Vec<_>>(),
            ["a", "b"]
        );
        assert!(parse_hooks("- language: python\n").is_err());
        assert!(parse_hooks("not: a list\n").is_err());
    }

    #[test]
    fn error_messages_are_short_enough_for_a_finding() {
        let error = parse_manifest("mirrors: [\n")
            .expect_err("broken")
            .to_string();
        assert!(error.len() < 600, "{error}");
    }
}
