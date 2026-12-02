//! Changing `mirrors.yaml` safely.
//!
//! Every change is a [`Change`] value. Planning applies the changes to the
//! file's text with the block editor, then proves the result two ways: it
//! must parse back into a manifest, and that manifest must equal the one the
//! same changes predict on the model. Anything else is refused and the file
//! on disk is never touched.

use std::io;
use std::path::Path;

use indexmap::IndexMap;

use crate::domain::ids::{HookId, RefName, Slug};
use crate::domain::manifest::{ManifestError, MirrorEntry, MirrorsFile, Pins};
use crate::infra::yaml::{Editor, emit};

use super::text_diff::{self, DiffLine};

/// One change to the manifest.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    SetRef {
        slug: Slug,
        reference: RefName,
    },
    /// `None` clears a manual override and falls back to the detected license.
    SetLicense {
        slug: Slug,
        license: Option<String>,
    },
    SetPins {
        slug: Slug,
        pins: Pins,
    },
    SetEnabled {
        slug: Slug,
        enabled: bool,
    },
    SetDisabledHooks {
        slug: Slug,
        hooks: Vec<HookId>,
    },
    SetOriginalDisabledHooks {
        hooks: Vec<HookId>,
    },
    Add {
        slug: Slug,
        entry: Box<MirrorEntry>,
    },
    Remove {
        slug: Slug,
    },
}

#[derive(Debug, thiserror::Error)]
pub enum EditError {
    #[error("{0}")]
    Yaml(#[from] crate::infra::yaml::EditError),
    #[error("{0}")]
    Manifest(#[from] ManifestError),
    #[error("{0}")]
    Conflict(String),
    #[error(
        "the edit did not parse back into the intended manifest; nothing was written. \
         This is a bug in harness-tui: please report it with the manifest attached"
    )]
    Mismatch,
}

/// A rendered, verified change to the manifest, ready to be written.
#[derive(Debug, Clone, PartialEq)]
pub struct ManifestEdit {
    pub before: String,
    pub after: String,
}

impl ManifestEdit {
    /// Renders `changes` over `text` and verifies the result.
    pub fn plan(text: &str, changes: &[Change]) -> Result<Self, EditError> {
        let before: MirrorsFile = crate::infra::yaml::parse_manifest(text)?;
        let expected = apply(&before, changes)?;

        let mut editor = Editor::new(text);
        for change in changes {
            edit(&mut editor, change)?;
        }
        if expected.mirrors.is_empty() {
            // An empty mapping must stay a mapping; a bare `mirrors:` is null.
            editor.set_mapping(&["mirrors"], &[])?;
        }
        let after = editor.finish();

        let parsed: MirrorsFile = crate::infra::yaml::parse_manifest(&after)?;
        match parsed == expected {
            true => Ok(Self {
                before: text.to_string(),
                after,
            }),
            false => Err(EditError::Mismatch),
        }
    }

    /// The change as a line diff, for previews and `--dry-run`.
    pub fn diff(&self) -> Vec<DiffLine> {
        text_diff::lines(&self.before, &self.after)
    }

    pub fn write(&self, path: &Path) -> io::Result<()> {
        crate::infra::fs::write_atomic(path, &self.after)
    }
}

/// The manifest as it will be after `changes`, or why they cannot apply.
pub fn apply(manifest: &MirrorsFile, changes: &[Change]) -> Result<MirrorsFile, EditError> {
    let mut next = manifest.clone();
    for change in changes {
        match change {
            Change::SetRef { slug, reference } => {
                entry(&mut next, slug)?.reference = Some(reference.clone());
            }
            Change::SetLicense { slug, license } => {
                entry(&mut next, slug)?.license = license.clone();
            }
            Change::SetPins { slug, pins } => {
                entry(&mut next, slug)?.pins = pins.clone();
            }
            Change::SetEnabled { slug, enabled } => {
                entry(&mut next, slug)?.enabled = *enabled;
            }
            Change::SetDisabledHooks { slug, hooks } => {
                entry(&mut next, slug)?.disabled_hooks = hooks.clone();
            }
            Change::SetOriginalDisabledHooks { hooks } => {
                next.disabled_hooks = hooks.clone();
            }
            Change::Add { slug, entry } => {
                if next.mirrors.contains_key(slug) {
                    return Err(EditError::Conflict(format!(
                        "`{slug}` is already in mirrors.yaml"
                    )));
                }
                next.mirrors.insert(slug.clone(), (**entry).clone());
            }
            Change::Remove { slug } => {
                next.mirrors.shift_remove(slug).ok_or_else(|| {
                    EditError::Conflict(format!("`{slug}` is not in mirrors.yaml"))
                })?;
            }
        }
    }
    next.validate()?;
    Ok(next)
}

fn entry<'a>(manifest: &'a mut MirrorsFile, slug: &Slug) -> Result<&'a mut MirrorEntry, EditError> {
    manifest
        .mirrors
        .get_mut(slug)
        .ok_or_else(|| EditError::Conflict(format!("`{slug}` is not in mirrors.yaml")))
}

fn edit(editor: &mut Editor, change: &Change) -> Result<(), EditError> {
    let result = match change {
        Change::SetRef { slug, reference } => {
            editor.set_scalar(&key(slug, "ref"), &emit::scalar(reference.as_str()))
        }
        Change::SetLicense { slug, license } => match license {
            Some(license) => editor.set_scalar(&key(slug, "license"), &emit::scalar(license)),
            None => editor.remove(&key(slug, "license")),
        },
        Change::SetPins { slug, pins } => editor.set_mapping(&key(slug, "pins"), &emit::pins(pins)),
        Change::SetEnabled { slug, enabled } => match enabled {
            true => match editor.has(&key(slug, "enabled")) {
                true => editor.remove(&key(slug, "enabled")),
                false => Ok(()),
            },
            false => editor.set_scalar(&key(slug, "enabled"), "false"),
        },
        Change::SetDisabledHooks { slug, hooks } => match hooks.is_empty() {
            true => match editor.has(&key(slug, "disabled_hooks")) {
                true => editor.remove(&key(slug, "disabled_hooks")),
                false => Ok(()),
            },
            false => {
                let ids: Vec<String> = hooks.iter().map(ToString::to_string).collect();
                editor.set_scalar(&key(slug, "disabled_hooks"), &emit::flow_list(&ids))
            }
        },
        Change::SetOriginalDisabledHooks { hooks } => match hooks.is_empty() {
            true => match editor.has(&["disabled_hooks"]) {
                true => editor.remove(&["disabled_hooks"]),
                false => Ok(()),
            },
            false => {
                let ids: Vec<String> = hooks.iter().map(ToString::to_string).collect();
                editor.set_scalar(&["disabled_hooks"], &emit::flow_list(&ids))
            }
        },
        Change::Add { slug, entry } => {
            if editor.has(&mirror(slug)) {
                return Err(EditError::Conflict(format!(
                    "`{slug}` is already in mirrors.yaml"
                )));
            }
            editor.set_mapping(&mirror(slug), &emit::manifest_entry(entry))
        }
        Change::Remove { slug } => editor.remove(&mirror(slug)),
    };
    result.map_err(EditError::Yaml)
}

/// The editor path of a mirror entry.
fn mirror(slug: &Slug) -> [&str; 2] {
    ["mirrors", slug.as_str()]
}

/// The editor path of one field of a mirror entry.
fn key<'a>(slug: &'a Slug, field: &'a str) -> [&'a str; 3] {
    ["mirrors", slug.as_str(), field]
}

/// An empty pins mapping, handy when clearing.
pub fn no_pins() -> Pins {
    IndexMap::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::ids::Category;
    use crate::domain::ids::HookId;
    use crate::domain::manifest::{DropEntry, PinValue};

    const MANIFEST: &str = "\
# Mirror catalog.
default_ref: main
mirrors:
  # Ruff ships its hook in its own repository.
  astral-sh/ruff-pre-commit:
    category: python
    ref: v0.17.6
    pins:
      ruff-check: ruff==0.17.6
      ruff-format: ruff==0.17.6
";

    fn slug(text: &str) -> Slug {
        Slug::parse(text).expect("slug")
    }

    #[test]
    fn a_ref_bump_keeps_comments_and_reports_itself_as_a_diff() {
        let edit = ManifestEdit::plan(
            MANIFEST,
            &[Change::SetRef {
                slug: slug("astral-sh/ruff-pre-commit"),
                reference: RefName::parse("v0.18.0").unwrap(),
            }],
        )
        .expect("plan");
        assert!(
            edit.after
                .contains("# Ruff ships its hook in its own repository.")
        );
        assert!(edit.after.contains("ref: v0.18.0"));
        let diff = edit.diff();
        assert_eq!(
            diff.iter()
                .map(|line| line.kind.marker())
                .collect::<String>(),
            "      -+   "
        );
        assert_eq!(diff[6].text, "    ref: v0.17.6");
        assert_eq!(diff[7].text, "    ref: v0.18.0");
    }

    #[test]
    fn pins_can_be_replaced_and_the_license_override_cleared() {
        let pins: Pins = [(
            HookId::parse("ruff-check").unwrap(),
            PinValue::One("ruff==0.18.0".into()),
        )]
        .into_iter()
        .collect();
        let edit = ManifestEdit::plan(
            "mirrors:\n  a/b:\n    category: python\n    license: MIT\n    pins: {}\n",
            &[
                Change::SetPins {
                    slug: slug("a/b"),
                    pins: pins.clone(),
                },
                Change::SetLicense {
                    slug: slug("a/b"),
                    license: None,
                },
            ],
        )
        .expect("plan");
        assert_eq!(
            edit.after,
            "mirrors:\n  a/b:\n    category: python\n    pins:\n      ruff-check: ruff==0.18.0\n"
        );
        let parsed = apply(
            &crate::infra::yaml::parse_manifest("mirrors:\n  a/b:\n    category: python\n")
                .unwrap(),
            &[Change::SetPins {
                slug: slug("a/b"),
                pins,
            }],
        )
        .unwrap();
        assert_eq!(parsed.mirrors[&slug("a/b")].pins.len(), 1);
    }

    #[test]
    fn adding_and_removing_a_mirror_round_trip() {
        let entry = MirrorEntry {
            category: Category::parse("rust").unwrap(),
            enabled: true,
            upstream: None,
            github_mirror_url: None,
            reference: Some(RefName::parse("0.22.2").unwrap()),
            license: None,
            pins: [(
                HookId::parse("cargo-deny").unwrap(),
                PinValue::One("cli:cargo-deny:0.22.2".into()),
            )]
            .into_iter()
            .collect(),
            disabled_hooks: Vec::new(),
            drop: vec![DropEntry {
                id: HookId::parse("x").unwrap(),
                reason: None,
            }],
            overrides: IndexMap::new(),
            extra_files: Vec::new(),
        };
        let added = ManifestEdit::plan(
            "mirrors: {}\n",
            &[Change::Add {
                slug: slug("EmbarkStudios/cargo-deny"),
                entry: Box::new(entry.clone()),
            }],
        )
        .expect("plan");
        let back: MirrorsFile = crate::infra::yaml::parse_manifest(&added.after).unwrap();
        assert_eq!(back.mirrors[&slug("EmbarkStudios/cargo-deny")], entry);

        let removed = ManifestEdit::plan(
            &added.after,
            &[Change::Remove {
                slug: slug("EmbarkStudios/cargo-deny"),
            }],
        )
        .expect("plan");
        assert_eq!(removed.after, "mirrors: {}\n");
    }

    #[test]
    fn conflicts_are_refused_and_nothing_is_planned() {
        let error = ManifestEdit::plan(
            MANIFEST,
            &[Change::Remove {
                slug: slug("acme/ghost"),
            }],
        )
        .expect_err("unknown mirror");
        assert!(matches!(error, EditError::Conflict(_)));

        let error = ManifestEdit::plan(
            MANIFEST,
            &[Change::Add {
                slug: slug("astral-sh/ruff-pre-commit"),
                entry: Box::new(MirrorEntry {
                    category: Category::parse("python").unwrap(),
                    enabled: true,
                    upstream: None,
                    github_mirror_url: None,
                    reference: None,
                    license: None,
                    pins: IndexMap::new(),
                    disabled_hooks: Vec::new(),
                    drop: Vec::new(),
                    overrides: IndexMap::new(),
                    extra_files: Vec::new(),
                }),
            }],
        )
        .expect_err("duplicate mirror");
        assert!(matches!(error, EditError::Conflict(_)));

        let unknown = ManifestEdit::plan(
            MANIFEST,
            &[Change::SetRef {
                slug: slug("acme/ghost"),
                reference: RefName::parse("v1").unwrap(),
            }],
        )
        .expect_err("unknown mirror on a ref change");
        assert!(matches!(unknown, EditError::Conflict(_)));
    }

    #[test]
    fn enabled_and_disabled_hooks_round_trip_and_omit_defaults() {
        let ruff = slug("astral-sh/ruff-pre-commit");
        let disabled = ManifestEdit::plan(
            MANIFEST,
            &[
                Change::SetEnabled {
                    slug: ruff.clone(),
                    enabled: false,
                },
                Change::SetDisabledHooks {
                    slug: ruff.clone(),
                    hooks: vec![HookId::parse("ruff-format").unwrap()],
                },
                Change::SetOriginalDisabledHooks {
                    hooks: vec![HookId::parse("own-hook").unwrap()],
                },
            ],
        )
        .expect("plan disable");
        assert!(disabled.after.contains("    enabled: false\n"));
        assert!(
            disabled
                .after
                .contains("    disabled_hooks: [ruff-format]\n")
        );
        assert!(disabled.after.contains("disabled_hooks: [own-hook]\n"));
        assert!(
            disabled
                .after
                .contains("# Ruff ships its hook in its own repository.")
        );

        // Restoring defaults removes the keys cleanly and returns to the original text.
        let restored = ManifestEdit::plan(
            &disabled.after,
            &[
                Change::SetEnabled {
                    slug: ruff.clone(),
                    enabled: true,
                },
                Change::SetDisabledHooks {
                    slug: ruff,
                    hooks: Vec::new(),
                },
                Change::SetOriginalDisabledHooks { hooks: Vec::new() },
            ],
        )
        .expect("plan restore");
        assert_eq!(restored.after, MANIFEST);
    }
}
