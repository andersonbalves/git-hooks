//! Catalog rules: how a mirror's adaptations turn upstream hooks into the
//! hooks this repository exports, and what makes a source invalid.
//!
//! These are the policies the Python tool enforced, kept rule for rule so the
//! generated catalog means the same thing it always did:
//!
//! * `drop` removes a hook, `pins` replaces its `additional_dependencies`,
//!   `overrides` replaces any other key;
//! * every hook that installs an environment must install exactly pinned
//!   dependencies, because the upstream tool is not mirrored;
//! * hooks that run a file from the upstream repository cannot be mirrored;
//! * hook ids are unique across the whole catalog.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use super::catalog::{Catalog, Mirror, Source, SourceKind};
use super::finding::{Code, Finding, Subject};
use super::hook::Hook;
use super::ids::HookId;
use super::license::{LicensePolicy, policy};

/// Languages that install nothing, so a pin on them is meaningless. Mirrors
/// pre-commit's languages whose `ENVIRONMENT_DIR` is `None`, plus `system`.
pub const ENVLESS_LANGUAGES: [&str; 7] = [
    "docker_image",
    "fail",
    "pygrep",
    "script",
    "system",
    "unsupported",
    "unsupported_script",
];

/// Languages that run a file shipped inside the upstream repository (a
/// Dockerfile, a script). The manifest alone is not enough to run them.
pub const REPO_DEPENDENT_LANGUAGES: [&str; 3] = ["docker", "script", "unsupported_script"];

/// What counts as a pinned dependency: `pkg==1.2.3`, `pkg@1.2.3`,
/// `mod@v1.2.3` or the Rust form `cli:crate:1.2.3`.
static PINNED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"==|@v?\d|:\d").expect("valid regex"));

/// A hook the manifest keeps out of the exported catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DroppedHook {
    pub id: HookId,
    pub reason: Option<String>,
}

/// The catalog as it is exported: adaptations applied, rules checked.
#[derive(Debug, Clone, PartialEq)]
pub struct Export {
    /// Exported hooks per source, parallel to `Catalog::sources`.
    pub hooks: Vec<Vec<Hook>>,
    /// Dropped hooks with the index of their source.
    pub dropped: Vec<(usize, DroppedHook)>,
    pub findings: Vec<Finding>,
}

impl Export {
    /// `(source index, hook)` for every exported hook, in catalog order.
    pub fn all(&self) -> impl Iterator<Item = (usize, &Hook)> {
        self.hooks
            .iter()
            .enumerate()
            .flat_map(|(index, hooks)| hooks.iter().map(move |hook| (index, hook)))
    }

    pub fn len(&self) -> usize {
        self.hooks.iter().map(Vec::len).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.hooks.iter().all(Vec::is_empty)
    }
}

pub fn is_pinned(dependency: &str) -> bool {
    PINNED.is_match(dependency)
}

/// Applies every mirror's adaptations and runs the catalog rules.
pub fn export(catalog: &Catalog) -> Export {
    let envless: HashSet<&str> = ENVLESS_LANGUAGES.into_iter().collect();
    let disabled_originals: HashSet<&HookId> = catalog.manifest.disabled_hooks.iter().collect();
    let present_originals: HashSet<&HookId> = catalog
        .sources
        .iter()
        .filter(|source| source.kind == SourceKind::Original)
        .flat_map(|source| source.hooks.iter().map(|hook| &hook.id))
        .collect();
    let mut findings = Vec::new();
    for id in &catalog.manifest.disabled_hooks {
        if !present_originals.contains(id) {
            findings.push(Finding::error(
                Code::AdaptationUnknownHook,
                Subject::Catalog,
                format!("`disabled_hooks` target `{id}` is not in any originals manifest"),
            ));
        }
    }
    let mut dropped = Vec::new();
    let mut seen: HashMap<HookId, String> = HashMap::new();
    let mut exported: Vec<Vec<Hook>> = Vec::with_capacity(catalog.sources.len());

    for (index, source) in catalog.sources.iter().enumerate() {
        let mirror = source.slug().and_then(|slug| catalog.mirror(slug));
        if mirror.is_some_and(|mirror| !mirror.entry.enabled) {
            exported.push(Vec::new());
            continue;
        }
        let subject = subject_of(source);
        let hooks = match mirror {
            Some(mirror) => adapt(source, mirror, index, &mut dropped, &mut findings),
            None => source
                .hooks
                .iter()
                .filter(|hook| !disabled_originals.contains(&hook.id))
                .cloned()
                .collect(),
        };

        // Originals are exempt: their runners ship in this very package, and
        // the exported catalog is checked rule for rule as the Python tool did.
        for hook in &hooks {
            let language = hook.language();
            let is_mirror = mirror.is_some();
            if is_mirror && REPO_DEPENDENT_LANGUAGES.contains(&language) {
                findings.push(
                    Finding::error(
                        Code::RepoDependentLanguage,
                        subject.clone(),
                        format!(
                            "`{}` uses language `{language}`, which runs a file from the upstream \
                             repository and cannot be mirrored",
                            hook.id
                        ),
                    )
                    .with_hint(format!("add `{}` to `drop` in mirrors.yaml", hook.id)),
                );
            }
            if !is_mirror || envless.contains(language) {
                continue;
            }
            let dependencies = hook.additional_dependencies();
            if dependencies.is_empty() {
                findings.push(
                    Finding::error(
                        Code::HookUnpinnedDependency,
                        subject.clone(),
                        format!("`{}` has no pinned dependency to install its tool", hook.id),
                    )
                    .with_hint(format!(
                        "add `{}: <tool>==<version>` under this mirror's `pins:` in mirrors.yaml",
                        hook.id
                    )),
                );
            }
            for dependency in dependencies.iter().filter(|dep| !is_pinned(dep)) {
                findings.push(Finding::error(
                    Code::DependencyNotPinned,
                    subject.clone(),
                    format!("`{}` dependency `{dependency}` is not pinned", hook.id),
                ));
            }
        }
        if hooks.is_empty() {
            findings.push(Finding::warning(
                Code::ExportsNoHooks,
                subject.clone(),
                "exports no hooks",
            ));
        }
        for hook in &hooks {
            match seen.get(&hook.id) {
                Some(first) => findings.push(Finding::error(
                    Code::DuplicateHookId,
                    subject.clone(),
                    format!(
                        "duplicate hook id `{}`: {first} and {} (pre-commit keeps only the last \
                         one; drop one of them)",
                        hook.id, source.rel
                    ),
                )),
                None => {
                    seen.insert(hook.id.clone(), source.rel.clone());
                }
            }
        }
        exported.push(hooks);
    }

    Export {
        hooks: exported,
        dropped,
        findings,
    }
}

/// The subject findings about a source are reported under.
pub fn subject_of(source: &Source) -> Subject {
    match &source.kind {
        SourceKind::Mirror(slug) => Subject::Mirror(slug.clone()),
        SourceKind::Original | SourceKind::Unknown => Subject::Path(source.rel.clone().into()),
    }
}

/// Applies `drop`, `pins` and `overrides` to one mirror's hooks.
fn adapt(
    source: &Source,
    mirror: &Mirror,
    index: usize,
    dropped: &mut Vec<(usize, DroppedHook)>,
    findings: &mut Vec<Finding>,
) -> Vec<Hook> {
    let entry = &mirror.entry;
    let subject = Subject::Mirror(mirror.slug.clone());
    let present: HashSet<&HookId> = source.hooks.iter().map(|hook| &hook.id).collect();

    for drop in &entry.drop {
        if !present.contains(&drop.id) {
            findings.push(Finding::error(
                Code::AdaptationUnknownHook,
                subject.clone(),
                format!(
                    "`drop` target `{}` is not in the upstream manifest",
                    drop.id
                ),
            ));
        }
        if entry.pins.contains_key(&drop.id) || entry.overrides.contains_key(&drop.id) {
            findings.push(Finding::error(
                Code::DropConflicts,
                subject.clone(),
                format!("`{}` is dropped and also pinned/overridden", drop.id),
            ));
        }
    }
    for (targets, label) in [
        (
            unknown_hooks(&entry.pins.keys().cloned().collect::<Vec<_>>(), &present),
            "pins",
        ),
        (
            unknown_hooks(
                &entry.overrides.keys().cloned().collect::<Vec<_>>(),
                &present,
            ),
            "overrides",
        ),
        (
            unknown_hooks(&entry.disabled_hooks, &present),
            "disabled_hooks",
        ),
    ] {
        for id in targets {
            findings.push(Finding::error(
                Code::AdaptationUnknownHook,
                subject.clone(),
                format!("`{label}` target `{id}` is not in the upstream manifest"),
            ));
        }
    }

    let disabled_ids = entry.disabled_hook_ids();
    let envless: HashSet<&str> = ENVLESS_LANGUAGES.into_iter().collect();
    let mut adapted_hooks = Vec::new();
    for hook in &source.hooks {
        if let Some(drop) = entry.drop.iter().find(|drop| drop.id == hook.id) {
            dropped.push((
                index,
                DroppedHook {
                    id: hook.id.clone(),
                    reason: drop.reason.clone(),
                },
            ));
            continue;
        }
        if disabled_ids.contains(&hook.id) {
            continue;
        }
        let mut adapted = hook.clone();
        if let Some(pin) = entry.pins.get(&hook.id) {
            if envless.contains(hook.language()) {
                findings.push(Finding::error(
                    Code::PinWithoutEnvironment,
                    subject.clone(),
                    format!(
                        "pin for `{}` but language `{}` installs no environment",
                        hook.id,
                        hook.language()
                    ),
                ));
            } else {
                adapted.fields.insert(
                    "additional_dependencies".to_string(),
                    Value::Array(pin.to_list().into_iter().map(Value::String).collect()),
                );
            }
        }
        if let Some(Value::Object(overrides)) = entry.overrides.get(&hook.id) {
            for (key, value) in overrides {
                adapted.fields.insert(key.clone(), value.clone());
            }
        }
        adapted_hooks.push(adapted);
    }
    adapted_hooks
}

fn unknown_hooks<'a>(ids: &'a [HookId], present: &HashSet<&HookId>) -> Vec<&'a HookId> {
    ids.iter().filter(|id| !present.contains(*id)).collect()
}

/// Findings about a mirror's effective license.
pub fn license_findings(mirror: &Mirror) -> Vec<Finding> {
    let Some(license) = mirror.effective_license() else {
        return vec![
            Finding::error(
                Code::LicenseUnidentified,
                mirror.slug.clone(),
                "no license known for this mirror",
            )
            .with_hint(format!(
                "set `license` under `{}` in mirrors.yaml",
                mirror.slug
            )),
        ];
    };
    match policy(&license) {
        LicensePolicy::Permissive => Vec::new(),
        LicensePolicy::WeakCopyleft => vec![Finding::warning(
            Code::LicenseWeakCopyleft,
            mirror.slug.clone(),
            format!("license `{license}` is weak copyleft, review it"),
        )],
        LicensePolicy::StrongCopyleft => vec![Finding::error(
            Code::LicenseStrongCopyleft,
            mirror.slug.clone(),
            format!(
                "license `{license}` is copyleft; mirrored files must be permissively licensed \
                 (author an equivalent hook in originals/ instead)"
            ),
        )],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::catalog::{Catalog, LoadedLock, LoadedSource};
    use crate::domain::config::CatalogConfig;
    use crate::domain::ids::{RefName, Sha, Slug};
    use crate::domain::lock::LockFile;
    use crate::domain::manifest::MirrorsFile;
    use indexmap::indexmap;

    fn config() -> CatalogConfig {
        crate::infra::yaml::from_str(concat!(
            "owner: ACME\n",
            "repository_url: https://git.example.com/acme/git-hooks\n",
            "source_root: pre_commit_hooks\n",
            "output: .pre-commit-hooks.yaml\n",
            "docs_output: docs/HOOKS.md\n",
        ))
        .expect("config")
    }

    /// A catalog with one mirror at `python/org/tool` and optionally an
    /// originals file, with a valid lock so that only policy findings remain.
    fn catalog_with(manifest: &str, upstream: &str, originals: Option<&str>) -> Catalog {
        let manifest: MirrorsFile = crate::infra::yaml::parse_manifest(manifest).expect("manifest");
        let mut sources = vec![LoadedSource {
            rel: "pre_commit_hooks/python/org/tool".into(),
            content: Ok((
                upstream.to_string(),
                crate::infra::yaml::parse_hooks(upstream).expect("hooks"),
            )),
        }];
        if let Some(originals) = originals {
            sources.push(LoadedSource {
                rel: "pre_commit_hooks/python/originals".into(),
                content: Ok((
                    originals.to_string(),
                    crate::infra::yaml::parse_hooks(originals).expect("hooks"),
                )),
            });
        }
        let locks = manifest
            .mirrors
            .keys()
            .map(|slug| LoadedLock {
                slug: slug.clone(),
                result: Ok(Some(LockFile {
                    reference: RefName::parse("v1.0.0").unwrap(),
                    commit: Some(Sha::parse("9026c9127e153371d7a78dfcb0c45ae2046a3d10").unwrap()),
                    synced: None,
                    branch: None,
                    license: Some("MIT".into()),
                    files: indexmap! {"LICENSE".to_string() => "abc".to_string()}
                        .into_iter()
                        .collect(),
                })),
            })
            .collect();
        Catalog::assemble(config(), manifest, sources, locks)
    }

    fn codes(findings: &[Finding]) -> Vec<Code> {
        let mut codes: Vec<Code> = findings.iter().map(|f| f.code).collect();
        codes.sort_by_key(|code| format!("{code:?}"));
        codes
    }

    const MANIFEST: &str = "mirrors:\n  org/tool:\n    category: python\n    ref: v1.0.0\n";

    #[test]
    fn pins_replace_dependencies_and_drops_remove_hooks() {
        let catalog = catalog_with(
            concat!(
                "mirrors:\n",
                "  org/tool:\n",
                "    category: python\n",
                "    ref: v1.0.0\n",
                "    pins:\n",
                "      check: [tool==1.0.0, extra==2.0.0]\n",
                "    drop:\n",
                "      - id: docker\n",
                "        reason: needs docker\n",
            ),
            "- id: check\n  language: python\n  additional_dependencies: [tool]\n\
             - id: docker\n  language: docker\n",
            None,
        );
        let export = export(&catalog);
        assert!(export.findings.is_empty(), "{:?}", export.findings);
        let hooks = &export.hooks[0];
        assert_eq!(hooks.len(), 1);
        assert_eq!(
            hooks[0].additional_dependencies(),
            ["tool==1.0.0", "extra==2.0.0"]
        );
        assert_eq!(
            export.dropped,
            [(
                0,
                DroppedHook {
                    id: HookId::parse("docker").unwrap(),
                    reason: Some("needs docker".into())
                }
            )]
        );
    }

    #[test]
    fn overrides_replace_any_other_key() {
        let catalog = catalog_with(
            concat!(
                "mirrors:\n",
                "  org/tool:\n",
                "    category: python\n",
                "    ref: v1.0.0\n",
                "    pins:\n",
                "      check: tool==1.0.0\n",
                "    overrides:\n",
                "      check:\n",
                "        args: [--fix]\n",
                "        stages: [pre-commit]\n",
            ),
            "- id: check\n  language: python\n  args: [--check]\n",
            None,
        );
        let export = export(&catalog);
        assert!(export.findings.is_empty(), "{:?}", export.findings);
        assert_eq!(export.hooks[0][0].args(), ["--fix"]);
        assert_eq!(export.hooks[0][0].stages(), ["pre-commit"]);
    }

    #[test]
    fn a_hook_with_an_environment_needs_a_pinned_dependency() {
        let catalog = catalog_with(MANIFEST, "- id: check\n  language: python\n", None);
        assert_eq!(
            codes(&export(&catalog).findings),
            [Code::HookUnpinnedDependency]
        );

        let catalog = catalog_with(
            MANIFEST,
            "- id: check\n  language: python\n  additional_dependencies: [tool]\n",
            None,
        );
        assert_eq!(
            codes(&export(&catalog).findings),
            [Code::DependencyNotPinned]
        );

        let catalog = catalog_with(
            MANIFEST,
            "- id: check\n  language: python\n  additional_dependencies: [tool==1.0.0]\n\
             - id: grep\n  language: pygrep\n",
            None,
        );
        assert!(
            export(&catalog).findings.is_empty(),
            "pygrep installs no environment"
        );
    }

    #[test]
    fn adaptations_must_name_hooks_that_exist() {
        let catalog = catalog_with(
            concat!(
                "mirrors:\n",
                "  org/tool:\n",
                "    category: python\n",
                "    ref: v1.0.0\n",
                "    pins:\n",
                "      ghost: tool==1.0.0\n",
                "      check: tool==1.0.0\n",
                "    overrides:\n",
                "      phantom:\n",
                "        args: [--x]\n",
                "    drop:\n",
                "      - id: missing\n",
            ),
            "- id: check\n  language: python\n",
            None,
        );
        assert_eq!(
            codes(&export(&catalog).findings),
            [
                Code::AdaptationUnknownHook,
                Code::AdaptationUnknownHook,
                Code::AdaptationUnknownHook
            ]
        );
    }

    #[test]
    fn repo_dependent_languages_cannot_be_mirrored() {
        let catalog = catalog_with(
            MANIFEST,
            "- id: check\n  language: script\n  additional_dependencies: [x==1.0.0]\n",
            None,
        );
        assert_eq!(
            codes(&export(&catalog).findings),
            [Code::RepoDependentLanguage]
        );
    }

    #[test]
    fn pins_on_environmentless_languages_and_duplicate_ids_are_errors() {
        let catalog = catalog_with(
            "mirrors:\n  org/tool:\n    category: python\n    ref: v1.0.0\n    pins:\n      check: tool==1.0.0\n",
            "- id: check\n  language: system\n",
            Some("- id: check\n  language: system\n"),
        );
        assert_eq!(
            codes(&export(&catalog).findings),
            [Code::DuplicateHookId, Code::PinWithoutEnvironment]
        );
        assert_eq!(export(&catalog).len(), 2);
    }

    #[test]
    fn the_original_export_is_untouched() {
        let catalog = catalog_with(
            MANIFEST,
            "- id: check\n  language: python\n  additional_dependencies: [tool==1.0.0]\n",
            Some("- id: mine\n  language: system\n"),
        );
        let export = export(&catalog);
        assert!(export.findings.is_empty(), "{:?}", export.findings);
        assert_eq!(
            export
                .all()
                .map(|(_, hook)| hook.id.as_str())
                .collect::<Vec<_>>(),
            ["check", "mine"]
        );
    }

    #[test]
    fn originals_are_exempt_from_the_pin_rule() {
        let catalog = catalog_with(
            "mirrors:\n  org/tool:\n    category: python\n    ref: v1.0.0\n",
            "- id: check\n  language: python\n  additional_dependencies: [tool==1.0.0]\n",
            Some("- id: mine\n  language: python\n"),
        );
        let export = export(&catalog);
        assert!(export.findings.is_empty(), "{:?}", export.findings);
        assert_eq!(export.len(), 2, "the unpinned original is still exported");
    }

    #[test]
    fn license_policy_is_checked_on_the_effective_license() {
        let catalog = catalog_with(
            "mirrors:\n  org/tool:\n    category: python\n    ref: v1.0.0\n    license: GPL-3.0\n",
            "- id: check\n  language: python\n  additional_dependencies: [tool==1.0.0]\n",
            None,
        );
        let findings = license_findings(&catalog.mirrors[0]);
        assert_eq!(codes(&findings), [Code::LicenseStrongCopyleft]);
        let subject = match &findings[0].subject {
            Subject::Mirror(slug) => slug.clone(),
            other => panic!("unexpected subject {other}"),
        };
        assert_eq!(subject, Slug::parse("org/tool").unwrap());
    }

    #[test]
    fn pinned_means_an_exact_version_in_any_ecosystem() {
        for pinned in [
            "ruff==0.17.6",
            "eslint@10.16.0",
            "golang.org/x/tools@v0.1.0",
            "cli:cargo-deny:0.22.2",
        ] {
            assert!(is_pinned(pinned), "{pinned}");
        }
        for unpinned in ["pre-commit-hooks", "black", "cli:cargo-deny"] {
            assert!(!is_pinned(unpinned), "{unpinned}");
        }
    }
}
