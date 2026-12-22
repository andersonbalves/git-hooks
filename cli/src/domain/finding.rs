//! Findings: everything the checks have to say about the catalog.
//!
//! A finding is a value. The same value is rendered as a line by `verify`,
//! serialized by `--json`, grouped by the doctor tab and asserted on by tests,
//! so the `code` is part of the tool's interface and never changes meaning.

use std::fmt;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// How serious a finding is. The order matters: errors sort before warnings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    /// Blocks `verify` (and therefore commits, once wired into pre-commit).
    Error,
    /// Worth a look; never fails a command unless `--strict` is used.
    Warning,
}

impl Severity {
    pub fn label(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
        }
    }
}

/// What a finding is about. Renders as `catalog`, the slug or the path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Subject {
    Catalog,
    Mirror(crate::domain::ids::Slug),
    Path(PathBuf),
}

impl fmt::Display for Subject {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Catalog => f.write_str("catalog"),
            Self::Mirror(slug) => slug.fmt(f),
            Self::Path(path) => path.display().fmt(f),
        }
    }
}

impl From<PathBuf> for Subject {
    fn from(path: PathBuf) -> Self {
        Self::Path(path)
    }
}

impl From<String> for Subject {
    fn from(path: String) -> Self {
        Self::Path(PathBuf::from(path))
    }
}

impl From<&str> for Subject {
    fn from(path: &str) -> Self {
        Self::Path(PathBuf::from(path))
    }
}

impl From<crate::domain::ids::Slug> for Subject {
    fn from(slug: crate::domain::ids::Slug) -> Self {
        Self::Mirror(slug)
    }
}

/// Stable identifiers for every finding the tool emits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Code {
    ManifestUnreadable,
    ManifestInvalid,
    ConfigUnreadable,
    ConfigInvalid,
    MirrorMissingDirectory,
    MirrorMissingHooksFile,
    HooksFileInvalid,
    HooksFileUnreadable,
    LockMissing,
    LockUnreadable,
    LockInvalid,
    LockStale,
    LockCommitMissing,
    LockBranchMissing,
    OrphanMirrorDirectory,
    EmptyDirectory,
    FileMissing,
    FileChecksumMismatch,
    UnexpectedMirroredFile,
    LicenseFileMissing,
    LicenseUnidentified,
    LicenseStrongCopyleft,
    LicenseWeakCopyleft,
    LicenseGithubDisagrees,
    DuplicateHookId,
    AdaptationUnknownHook,
    DropConflicts,
    PinWithoutEnvironment,
    HookUnpinnedDependency,
    DependencyNotPinned,
    RepoDependentLanguage,
    ExportsNoHooks,
    GeneratedOutOfDate,
    PlaceholderConfigured,
    ProfileInvalid,
    SyncedLongAgo,
    RefNotFoundUpstream,
    ToolUnavailable,
    NetworkUnavailable,
    OperationFailed,
}

/// One observation about the catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub severity: Severity,
    pub code: Code,
    pub subject: Subject,
    pub message: String,
    pub hint: Option<String>,
}

impl Finding {
    pub fn error(code: Code, subject: impl Into<Subject>, message: impl Into<String>) -> Self {
        Self {
            severity: Severity::Error,
            code,
            subject: subject.into(),
            message: message.into(),
            hint: None,
        }
    }

    pub fn warning(code: Code, subject: impl Into<Subject>, message: impl Into<String>) -> Self {
        Self {
            severity: Severity::Warning,
            code,
            subject: subject.into(),
            message: message.into(),
            hint: None,
        }
    }

    /// Attaches the command or edit that resolves the finding.
    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// The one-line, greppable form: `error: <subject>: <message>`.
    pub fn line(&self) -> String {
        format!(
            "{}: {}: {}",
            self.severity.label(),
            self.subject,
            self.message
        )
    }
}

impl Serialize for Finding {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;

        let fields = 4 + usize::from(self.hint.is_some());
        let mut state = serializer.serialize_struct("Finding", fields)?;
        state.serialize_field("severity", &self.severity)?;
        state.serialize_field("code", &self.code)?;
        state.serialize_field("subject", &self.subject.to_string())?;
        state.serialize_field("message", &self.message)?;
        if let Some(hint) = &self.hint {
            state.serialize_field("hint", hint)?;
        }
        state.end()
    }
}

/// Sorts findings the way every report shows them: errors first, then by
/// subject and message, so the output is stable between runs.
pub fn sort(findings: &mut [Finding]) {
    findings.sort_by(|a, b| {
        a.severity
            .cmp(&b.severity)
            .then_with(|| a.subject.to_string().cmp(&b.subject.to_string()))
            .then_with(|| a.message.cmp(&b.message))
    });
}

/// Splits findings into `(errors, warnings)` after [`sort`]ing them.
pub fn partition(mut findings: Vec<Finding>) -> (Vec<Finding>, Vec<Finding>) {
    sort(&mut findings);
    findings
        .into_iter()
        .partition(|finding| finding.severity == Severity::Error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_format_is_stable() {
        let finding = Finding::error(
            Code::LockStale,
            "astral-sh/ruff-pre-commit",
            "lock is stale",
        )
        .with_hint("run sync");
        assert_eq!(
            finding.line(),
            "error: astral-sh/ruff-pre-commit: lock is stale"
        );
    }

    #[test]
    fn errors_sort_before_warnings_then_by_subject() {
        let mut findings = vec![
            Finding::warning(Code::SyncedLongAgo, "b/b", "old"),
            Finding::error(Code::LockStale, "c/c", "stale"),
            Finding::error(Code::LockMissing, "a/a", "gone"),
        ];
        sort(&mut findings);
        let subjects: Vec<String> = findings.iter().map(|f| f.subject.to_string()).collect();
        assert_eq!(subjects, ["a/a", "c/c", "b/b"]);
    }

    #[test]
    fn json_carries_the_hint_only_when_present() -> serde_json::Result<()> {
        let plain = Finding::warning(Code::SyncedLongAgo, "a/b", "old");
        let json = serde_json::to_value(&plain)?;
        assert_eq!(json["severity"], "warning");
        assert_eq!(json["code"], "synced_long_ago");
        assert!(json.get("hint").is_none());
        Ok(())
    }
}
