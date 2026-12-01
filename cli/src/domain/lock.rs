//! `sync.lock.yaml`: what a manifest entry resolved to the last time it was
//! synchronized. Only the tool writes it; people read it to know what is
//! mirrored and fix drift by syncing again, never by editing.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use super::ids::{RefName, Sha};

/// What `sync` resolved a manifest entry into.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LockFile {
    /// The manifest ref at sync time. Differing from the manifest means the
    /// lock is stale.
    #[serde(rename = "ref")]
    pub reference: RefName,
    /// `None` only when the upstream commit could not be resolved.
    pub commit: Option<Sha>,
    #[serde(default, with = "optional_date")]
    pub synced: Option<NaiveDate>,
    /// The upstream's default branch, as reported by GitHub.
    pub branch: Option<String>,
    /// Detected from the mirrored license files. The manifest's `license`
    /// overrides it when set.
    pub license: Option<String>,
    /// Mirrored file name to sha256 of its bytes.
    pub files: BTreeMap<String, String>,
}

impl LockFile {
    /// The names in `files` that are license files.
    pub fn license_files(&self) -> impl Iterator<Item = &String> {
        self.files
            .keys()
            .filter(|name| super::license::is_license_file(name))
    }
}

/// Dates travel as `YYYY-MM-DD` strings whatever the YAML library makes of
/// the bare scalar.
mod optional_date {
    use super::*;

    pub fn serialize<S: serde::Serializer>(
        value: &Option<NaiveDate>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match value {
            Some(date) => serializer.serialize_some(&date.format("%Y-%m-%d").to_string()),
            None => serializer.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<NaiveDate>, D::Error> {
        let text: Option<String> = Deserialize::deserialize(deserializer)?;
        text.map(|text| {
            NaiveDate::parse_from_str(text.trim(), "%Y-%m-%d").map_err(serde::de::Error::custom)
        })
        .transpose()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_round_trips_with_a_bare_date_scalar() {
        let lock: LockFile = crate::infra::yaml::from_str(
            "ref: v1.0.0\ncommit: 9026c9127e153371d7a78dfcb0c45ae2046a3d10\n\
             synced: 2026-11-28\nlicense: MIT\nfiles:\n  LICENSE: abc\n",
        )
        .expect("valid lock");
        assert_eq!(lock.synced, NaiveDate::from_ymd_opt(2026, 11, 28));
        assert_eq!(
            lock.license_files().map(String::as_str).collect::<Vec<_>>(),
            ["LICENSE"]
        );
        let text = crate::infra::yaml::to_string(&lock).expect("serializes");
        assert!(text.contains("synced: \"2026-11-28\""), "{text}");
    }

    #[test]
    fn a_lock_without_a_commit_is_allowed_but_must_say_so() {
        let lock: LockFile =
            crate::infra::yaml::from_str("ref: main\ncommit: null\nfiles: {}\n").expect("valid");
        assert!(lock.commit.is_none());
        assert!(lock.synced.is_none());
    }

    #[test]
    fn unknown_keys_and_malformed_fields_are_rejected() {
        assert!(
            crate::infra::yaml::from_str::<LockFile>("ref: main\ncommmit: abc\nfiles: {}\n")
                .is_err()
        );
        assert!(
            crate::infra::yaml::from_str::<LockFile>("ref: main\ncommit: not-a-sha\nfiles: {}\n")
                .is_err()
        );
    }
}
