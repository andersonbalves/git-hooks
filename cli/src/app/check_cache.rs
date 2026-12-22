//! Upstream checks remembered between sessions, each tied to the pinned state
//! it was made against so a moved mirror never shows an outdated answer.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::app::check::MirrorCheck;
use crate::domain::catalog::Mirror;
use crate::domain::check::Decision;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckedMirror {
    pub check: MirrorCheck,
    /// The mirror's ref and locked commit when it was checked.
    reference: String,
    commit: Option<String>,
    /// Unix seconds.
    pub at: i64,
}

fn locked_commit(mirror: &Mirror) -> Option<String> {
    mirror
        .lock
        .as_ref()
        .and_then(|lock| lock.commit.as_ref())
        .map(|sha| sha.as_str().to_string())
}

impl CheckedMirror {
    pub fn new(check: MirrorCheck, mirror: &Mirror, at: i64) -> Self {
        Self {
            check,
            reference: mirror.reference.clone(),
            commit: locked_commit(mirror),
            at,
        }
    }

    /// The answer for `mirror` as it is now: unchanged when it did not move, up to date when it
    /// moved to the proposed target, and `None` when it has to be asked again.
    pub fn revalidate(mut self, mirror: &Mirror) -> Option<Self> {
        let commit = locked_commit(mirror);
        if self.reference == mirror.reference && self.commit == commit {
            return Some(self);
        }
        let reached = match &self.check.status {
            Decision::UpdateAvailable {
                target,
                commit: target_commit,
                ..
            } => {
                *target == mirror.reference && (target_commit.is_none() || *target_commit == commit)
            }
            _ => false,
        };
        if !reached {
            return None;
        }
        self.check.status = Decision::UpToDate;
        self.reference = mirror.reference.clone();
        self.commit = commit;
        Some(self)
    }
}

/// The remembered checks. A missing or unreadable cache is an empty one.
pub fn load(path: &Path) -> Vec<CheckedMirror> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// Remembers every check that got an answer.
pub fn save<'a>(
    path: &Path,
    checks: impl Iterator<Item = &'a CheckedMirror>,
) -> Result<(), String> {
    let answered: Vec<&CheckedMirror> = checks
        .filter(|checked| !matches!(checked.check.status, Decision::Unreachable { .. }))
        .collect();
    let text = serde_json::to_string(&answered).map_err(|error| error.to_string())?;
    crate::infra::fs::write_atomic(path, &text).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::check::RefKind;
    use crate::domain::ids::Slug;

    #[test]
    fn answers_survive_a_session_but_not_a_moved_mirror() {
        let dir = tempfile::tempdir().unwrap();
        let catalog = crate::app::testing::catalog_fixture(dir.path());
        let slug = Slug::parse("org/tagged").unwrap();
        let mirror = catalog.mirror(&slug).unwrap();
        let check = |status| MirrorCheck {
            slug: slug.clone(),
            kind: RefKind::Tag,
            status,
            latest_release: None,
        };
        let update = Decision::UpdateAvailable {
            target: "v1.1.0".into(),
            commit: None,
            date: None,
        };

        let path = dir.path().join("cache/checks.json");
        let checked = CheckedMirror::new(check(update.clone()), mirror, 100);
        let failed = CheckedMirror::new(
            check(Decision::Unreachable {
                reason: "down".into(),
            }),
            mirror,
            100,
        );
        save(&path, [&checked, &failed].into_iter()).unwrap();
        assert_eq!(load(&path), vec![checked.clone()]);
        assert_eq!(checked.clone().revalidate(mirror), Some(checked.clone()));

        let mut moved = mirror.clone();
        moved.reference = "v1.1.0".into();
        let reached = checked.clone().revalidate(&moved).unwrap();
        assert_eq!(reached.check.status, Decision::UpToDate);
        moved.reference = "v0.9.0".into();
        assert_eq!(checked.revalidate(&moved), None);

        std::fs::write(&path, "not json").unwrap();
        assert!(load(&path).is_empty());
    }
}
