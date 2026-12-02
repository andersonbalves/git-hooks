//! Validated identifiers.
//!
//! Raw strings are never passed around: everything that becomes a path, a map
//! key or a commit is parsed once, at the boundary, into a type that can no
//! longer hold an invalid value. Every type here serializes as a plain string.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// Longest segment accepted inside a [`Slug`] and as a [`Category`].
const MAX_SEGMENT_LEN: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum IdError {
    #[error("{value:?} is not a mirror slug: expected `<owner>/<repo>`")]
    Slug { value: String },
    #[error(
        "{value:?} is not a category: expected lowercase letters, digits and `-`, \
         starting with a letter"
    )]
    Category { value: String },
    #[error("{value:?} is not a commit SHA: expected 40 hexadecimal characters")]
    Sha { value: String },
    #[error("{value:?} is not a hook id: expected a non-empty string without whitespace")]
    HookId { value: String },
    #[error("{value:?} is not a ref: expected a non-empty tag, branch or commit")]
    Ref { value: String },
}

/// The boilerplate shared by every identifier: a newtype over `String` that
/// parses on the way in and serializes as a plain string.
macro_rules! id_newtype {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(try_from = "String", into = "String")]
        pub struct $name(String);

        impl $name {
            /// The identifier exactly as written in the catalog files.
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl FromStr for $name {
            type Err = IdError;

            fn from_str(value: &str) -> Result<Self, Self::Err> {
                Self::parse(value)
            }
        }

        impl TryFrom<String> for $name {
            type Error = IdError;

            fn try_from(value: String) -> Result<Self, Self::Error> {
                Self::parse(value)
            }
        }

        impl From<$name> for String {
            fn from(value: $name) -> Self {
                value.0
            }
        }
    };
}

id_newtype!(
    /// An upstream repository, written `<owner>/<repo>`.
    ///
    /// The name doubles as the mirror's directory under
    /// `<source_root>/<category>/`, so neither segment may contain a path
    /// separator or be `.`/`..`.
    Slug
);

id_newtype!(
    /// A catalog category (`python`, `commons`, ...), also a directory name.
    Category
);

id_newtype!(
    /// A full 40-hexadecimal commit SHA, lowercased.
    Sha
);

id_newtype!(
    /// A hook id as defined in a `.pre-commit-hooks.yaml`.
    HookId
);

id_newtype!(
    /// A ref as written in the manifest or a lock: a tag, a branch or a SHA.
    ///
    /// Which of the three it is can only be told apart against the upstream,
    /// see [`crate::domain::version`].
    RefName
);

impl Slug {
    pub fn parse(value: impl Into<String>) -> Result<Self, IdError> {
        let value = value.into();
        match value.split_once('/') {
            Some((owner, repo)) if is_segment_ok(owner) && is_segment_ok(repo) => Ok(Self(value)),
            _ => Err(IdError::Slug { value }),
        }
    }

    pub fn owner(&self) -> &str {
        self.0.split_once('/').map_or("", |(owner, _)| owner)
    }

    pub fn repo(&self) -> &str {
        self.0.split_once('/').map_or("", |(_, repo)| repo)
    }

    /// Whether `text` names this mirror unambiguously enough for a command
    /// line selector: the full slug, or a unique-looking repo name.
    pub fn matches_selector(&self, text: &str) -> bool {
        self.0 == text || self.repo() == text
    }
}

impl Category {
    pub fn parse(value: impl Into<String>) -> Result<Self, IdError> {
        let value = value.into();
        let mut chars = value.chars();
        let valid = matches!(chars.next(), Some(c) if c.is_ascii_lowercase())
            && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
            && value.len() <= MAX_SEGMENT_LEN;
        if valid {
            Ok(Self(value))
        } else {
            Err(IdError::Category { value })
        }
    }
}

impl Sha {
    pub fn parse(value: impl Into<String>) -> Result<Self, IdError> {
        let value = value.into();
        (value.len() == 40 && value.chars().all(|c| c.is_ascii_hexdigit()))
            .then(|| Self(value.to_ascii_lowercase()))
            .ok_or(IdError::Sha { value })
    }

    /// The first 12 characters, the abbreviation used in generated files.
    pub fn short(&self) -> &str {
        &self.0[..12.min(self.0.len())]
    }
}

impl HookId {
    pub fn parse(value: impl Into<String>) -> Result<Self, IdError> {
        let value = value.into();
        let valid = !value.is_empty()
            && value.len() <= MAX_SEGMENT_LEN
            && !value.chars().any(char::is_whitespace)
            && !value
                .chars()
                .any(|c| matches!(c, ':' | '#' | '[' | ']' | '{' | '}' | ','));
        if valid {
            Ok(Self(value))
        } else {
            Err(IdError::HookId { value })
        }
    }
}

impl RefName {
    pub fn parse(value: impl Into<String>) -> Result<Self, IdError> {
        let value = value.into();
        let valid = !value.is_empty() && !value.chars().any(char::is_whitespace);
        if valid {
            Ok(Self(value))
        } else {
            Err(IdError::Ref { value })
        }
    }
}

/// Whether `text` has the shape of a full commit SHA.
pub fn is_commit_like(text: &str) -> bool {
    text.len() == 40 && text.chars().all(|c| c.is_ascii_hexdigit())
}

fn is_segment_ok(segment: &str) -> bool {
    !segment.is_empty()
        && segment.len() <= MAX_SEGMENT_LEN
        && segment != "."
        && segment != ".."
        && segment
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slug_accepts_github_names() {
        let slug = Slug::parse("astral-sh/ruff-pre-commit").expect("valid slug");
        assert_eq!(slug.owner(), "astral-sh");
        assert_eq!(slug.repo(), "ruff-pre-commit");
        Slug::parse("nbQA-dev/nbQA").expect("case is preserved");
        Slug::parse("Yelp/detect-secrets").expect("uppercase org");
    }

    #[test]
    fn slug_rejects_anything_that_could_escape_its_directory() {
        for bad in [
            "no-slash",
            "../evil",
            "org/../evil",
            "org/..",
            "org/.",
            "/repo",
            "org/",
            "org/repo/extra",
            "org/re po",
            "",
        ] {
            assert!(Slug::parse(bad).is_err(), "{bad:?} should be rejected");
        }
    }

    #[test]
    fn category_is_a_lowercase_directory_name() {
        Category::parse("python").expect("valid");
        Category::parse("notebooks").expect("valid");
        for bad in ["Python", "2python", "py thon", "", "python/x", "-python"] {
            assert!(Category::parse(bad).is_err(), "{bad:?} should be rejected");
        }
    }

    #[test]
    fn sha_is_normalized_to_lowercase() {
        let sha = Sha::parse("3E8A8703264A0000000000000000000000000000").expect("valid sha");
        assert_eq!(sha.short(), "3e8a8703264a");
        assert_eq!(sha.as_str().len(), 40);
        assert!(Sha::parse("3e8a8703").is_err(), "a prefix is not a SHA");
    }

    #[test]
    fn selector_matches_slug_or_repo_name() {
        let slug = Slug::parse("astral-sh/ruff-pre-commit").expect("valid slug");
        assert!(slug.matches_selector("astral-sh/ruff-pre-commit"));
        assert!(slug.matches_selector("ruff-pre-commit"));
        assert!(!slug.matches_selector("astral-sh"));
    }

    #[test]
    fn identifiers_round_trip_through_json_as_strings() -> Result<(), serde_json::Error> {
        let slug = Slug::parse("pre-commit/pygrep-hooks").expect("valid slug");
        assert_eq!(serde_json::to_string(&slug)?, "\"pre-commit/pygrep-hooks\"");
        let back: Slug = serde_json::from_str("\"pre-commit/pygrep-hooks\"")?;
        assert_eq!(back, slug);
        assert!(serde_json::from_str::<Slug>("\"../evil\"").is_err());
        Ok(())
    }
}
