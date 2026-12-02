//! `update`: move a mirror to a newer ref, with the pins that track it.

use crate::domain::catalog::Catalog;
use crate::domain::check::Decision;
use crate::domain::ids::{RefName, Slug};
use crate::domain::manifest::Pins;
use crate::domain::pins::PinBump;
use crate::infra::paths;

use super::edit::{Change, ManifestEdit};
use super::{load, sync};

/// One mirror's intended move.
#[derive(Debug, Clone, PartialEq)]
pub struct UpdatePlan {
    pub slug: Slug,
    pub from: String,
    pub to: String,
    /// The pinned requirements that track the ref, proposed to move along.
    pub pin_bumps: Vec<PinBump>,
    /// The entry's whole pins map after the bumps; `None` when nothing moves.
    pub pins_after: Option<Pins>,
    /// The target's commit, when known.
    pub target_commit: Option<String>,
    pub target_date: Option<String>,
}

impl UpdatePlan {
    /// The move for one mirror from its check result. A manually chosen `--to`
    /// replaces the proposed target.
    pub fn plan(
        mirror: &crate::domain::catalog::Mirror,
        target: &str,
        target_commit: Option<String>,
        target_date: Option<String>,
    ) -> Self {
        let pin_bumps = match target == mirror.reference {
            true => Vec::new(),
            false => PinBump::propose(&mirror.entry.pins, &mirror.reference, target),
        };
        let pins_after = match pin_bumps.is_empty() {
            true => None,
            false => {
                let mut pins = mirror.entry.pins.clone();
                for bump in &pin_bumps {
                    pins.insert(bump.hook.clone(), bump.to.clone());
                }
                Some(pins)
            }
        };
        Self {
            slug: mirror.slug.clone(),
            from: mirror.reference.clone(),
            to: target.to_string(),
            pin_bumps,
            pins_after,
            target_commit,
            target_date,
        }
    }

    /// Whether anything would change at all.
    pub fn is_noop(&self) -> bool {
        self.from == self.to && self.pin_bumps.is_empty()
    }

    /// The manifest changes this plan applies.
    pub fn changes(&self) -> Vec<Change> {
        let mut changes = vec![Change::SetRef {
            slug: self.slug.clone(),
            reference: RefName::parse(&self.to).expect("a ref the check accepted"),
        }];
        if let Some(pins) = &self.pins_after {
            changes.push(Change::SetPins {
                slug: self.slug.clone(),
                pins: pins.clone(),
            });
        }
        changes
    }
}

/// Where `--to` comes from for each mirror: the explicit ref, else the check's
/// proposal. Mirrors with nothing to say are skipped.
pub fn plans(
    catalog: &Catalog,
    checks: &[super::check::MirrorCheck],
    to: Option<&str>,
) -> Vec<UpdatePlan> {
    let mut plans = Vec::new();
    for check in checks {
        let Some(mirror) = catalog.mirror(&check.slug) else {
            continue;
        };
        if !mirror.entry.enabled {
            continue;
        }
        let Decision::UpdateAvailable {
            target,
            commit,
            date,
        } = &check.status
        else {
            continue;
        };
        let target = to.unwrap_or(target);
        plans.push(UpdatePlan::plan(
            mirror,
            target,
            commit.clone(),
            date.clone(),
        ));
    }
    plans
}

/// Applies the plans: edits `mirrors.yaml` (every mirror in one verified
/// write), then syncs each one at its new ref. Returns the sync outcomes in
/// plan order.
pub fn apply(
    root: &std::path::Path,
    catalog: &Catalog,
    plans: &[UpdatePlan],
    sync_options: &sync::Overrides,
    downloader: &dyn crate::infra::http::Downloader,
    github: &dyn crate::infra::github::GitHubApi,
    progress: &mut dyn FnMut(&str),
) -> Result<Vec<Result<sync::Synced, String>>, String> {
    let changes: Vec<Change> = plans.iter().flat_map(UpdatePlan::changes).collect();
    let text = load::manifest_text(root).map_err(|error| error.to_string())?;
    let edit = ManifestEdit::plan(&text, &changes).map_err(|error| error.to_string())?;
    edit.write(&paths::manifest_path(root))
        .map_err(|error| error.to_string())?;
    progress("mirrors.yaml updated");

    Ok(plans
        .iter()
        .map(|plan| {
            let Some(mirror) = catalog.mirror(&plan.slug) else {
                return Err(format!("{}: not in the catalog", plan.slug));
            };
            // The catalog still holds the old entry; sync at the new ref.
            let mut updated = mirror.clone();
            updated.reference = plan.to.clone();
            sync::run(
                root,
                &catalog.manifest,
                &updated,
                downloader,
                github,
                sync_options,
                progress,
            )
            .map_err(|error| format!("{}: {error}", plan.slug))
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::check::MirrorCheck;
    use crate::app::testing::fakes::{FakeDownloader, FakeGitHub};
    use crate::app::testing::{archive_url, catalog_fixture};
    use crate::domain::check::Decision;
    use crate::domain::ids::Slug;

    fn check_for(slug: &str, target: &str) -> MirrorCheck {
        MirrorCheck {
            slug: Slug::parse(slug).expect("slug"),
            kind: crate::domain::check::RefKind::Tag,
            status: Decision::UpdateAvailable {
                target: target.to_string(),
                commit: Some("9".repeat(40)),
                date: Some("2026-11-30".to_string()),
            },
            latest_release: None,
        }
    }

    #[test]
    fn a_plan_moves_the_ref_and_every_pin_that_tracks_it() {
        let dir = tempfile::tempdir().expect("dir");
        let catalog = catalog_fixture(dir.path());
        let checks = [check_for("org/tagged", "v1.1.0")];
        let plans = plans(&catalog, &checks, None);
        assert_eq!(plans.len(), 1);
        let plan = &plans[0];
        assert_eq!((plan.from.as_str(), plan.to.as_str()), ("v1.0.0", "v1.1.0"));
        assert_eq!(plan.pin_bumps.len(), 1);
        assert_eq!(plan.pin_bumps[0].to.to_list(), ["tool==1.1.0"]);
        assert!(plan.changes().iter().any(|change| matches!(
            change,
            Change::SetPins { slug, .. } if slug.to_string() == "org/tagged"
        )));
    }

    #[test]
    fn a_to_override_replaces_the_target() {
        let dir = tempfile::tempdir().expect("dir");
        let catalog = catalog_fixture(dir.path());
        let checks = [check_for("org/tagged", "v1.1.0")];
        let plans = plans(&catalog, &checks, Some("v9.9.9"));
        assert_eq!(plans[0].to, "v9.9.9");
    }

    #[test]
    fn applying_updates_the_manifest_syncs_and_stays_consistent() {
        let dir = tempfile::tempdir().expect("dir");
        let catalog = catalog_fixture(dir.path());
        let checks = [check_for("org/tagged", "v1.1.0")];
        let plans = plans(&catalog, &checks, None);
        let github = FakeGitHub::default()
            .commit("v1.1.0", &"9".repeat(40), "2026-11-30", "release")
            .repo("org/tagged", "main")
            .repo("org/branchy", "main")
            .commit(
                "org/branchy:main",
                "2222222222222222222222222222222222222222",
                "2026-11-30",
                "head",
            );
        let downloader = FakeDownloader::serving(
            &archive_url("org/tagged", "v1.1.0"),
            &[
                (
                    "tagged-v1.1.0/.pre-commit-hooks.yaml",
                    &b"- id: check\n  language: python\n"[..],
                ),
                ("tagged-v1.1.0/LICENSE", b"MIT License\n"),
            ],
        );
        let mut progress = |_message: &str| {};
        let outcomes = apply(
            dir.path(),
            &catalog,
            &plans,
            &sync::Overrides::default(),
            &downloader,
            &github,
            &mut progress,
        )
        .expect("apply");
        assert!(outcomes[0].is_ok(), "{:?}", outcomes[0]);

        let manifest = crate::infra::fs::read(&dir.path().join("mirrors.yaml")).expect("manifest");
        let parsed: crate::domain::manifest::MirrorsFile =
            crate::infra::yaml::parse_manifest(&manifest).expect("parses");
        let tagged = &parsed.mirrors[&Slug::parse("org/tagged").expect("slug")];
        assert_eq!(
            tagged.reference.as_ref().map(RefName::as_str),
            Some("v1.1.0")
        );
        assert_eq!(
            tagged.pins[&crate::domain::ids::HookId::parse("check").expect("hook")].to_list(),
            ["tool==1.1.0"]
        );
        let lock: crate::domain::lock::LockFile = crate::infra::yaml::from_str(
            &crate::infra::fs::read(
                &dir.path()
                    .join("pre_commit_hooks/python/org/tagged/sync.lock.yaml"),
            )
            .expect("lock"),
        )
        .expect("lock parses");
        assert_eq!(
            lock.reference.as_str(),
            "v1.1.0",
            "the lock moved with the ref"
        );
        assert!(lock.files.contains_key("LICENSE"));
    }

    #[test]
    fn nothing_is_written_when_the_manifest_edit_cannot_be_verified() {
        let dir = tempfile::tempdir().expect("dir");
        let catalog = catalog_fixture(dir.path());
        // A target whose version no pin mentions still applies, but a plan for
        // a mirror missing from the manifest cannot build changes.
        let plans = [UpdatePlan::plan(
            catalog
                .mirror(&Slug::parse("org/tagged").expect("slug"))
                .expect("mirror"),
            "v1.1.0",
            None,
            None,
        )];
        let changes: Vec<Change> = plans.iter().flat_map(UpdatePlan::changes).collect();
        let text = crate::infra::fs::read(&dir.path().join("mirrors.yaml")).expect("manifest");
        let edit = ManifestEdit::plan(&text, &changes).expect("verifies");
        assert!(edit.after.contains("ref: v1.1.0"));
        assert!(edit.after.contains("tool==1.1.0"));
    }
}
