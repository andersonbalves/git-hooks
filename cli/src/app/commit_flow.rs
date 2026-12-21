//! Atomic catalog commit orchestration across one-shot mutations, two-step
//! `commit` (`originals` and manual `pins`), and safe local `undo`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use chrono::NaiveDate;

use crate::domain::catalog::{Catalog, SourceKind};
use crate::domain::hook::Hook;
use crate::domain::ids::{Category, HookId, RefName, Slug};
use crate::domain::manifest::{DEFAULT_REF, MirrorsFile, Pins};
use crate::domain::release::{CatalogCommit, is_work_branch, work_branch_name};
use crate::infra::git::GitOps;
use crate::infra::github::GitHubApi;
use crate::infra::http::Downloader;
use crate::infra::paths;

use super::{add_remove, build, edit, load, sync, update, verify};

/// A single catalog unit (`mirror:<org>/<repo>` or `originals:<category>`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum CatalogUnit {
    Mirror(Slug),
    Originals(Category),
}

impl std::fmt::Display for CatalogUnit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Mirror(slug) => write!(f, "mirror:{slug}"),
            Self::Originals(cat) => write!(f, "originals:{cat}"),
        }
    }
}

/// Outcome of a catalog mutation that attempts to commit on `feat/YYYYMMDD`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MutationOutcome {
    /// Changes verified cleanly and were committed on `branch`.
    Committed {
        branch: String,
        sha: String,
        subject: String,
        summary: String,
    },
    /// Files were written on `branch`, but verification requires follow-up (e.g. missing `pins`).
    Deferred {
        branch: String,
        summary: String,
        reason: String,
    },
    /// Operation succeeded without modifying any tracked file (e.g. idempotent `sync`).
    NoChanges { branch: String, summary: String },
}

impl MutationOutcome {
    pub fn display_summary(&self) -> String {
        match self {
            Self::Committed {
                branch,
                subject,
                summary,
                ..
            } => format!("{summary}\ncommitted on `{branch}`: {subject}"),
            Self::Deferred {
                branch,
                summary,
                reason,
            } => format!(
                "{summary}\nleft uncommitted on `{branch}` ({reason}); \
                 configure pins and run `harness-tui commit`"
            ),
            Self::NoChanges { summary, .. } => summary.clone(),
        }
    }
}

fn ensure_clean_and_branch(
    root: &Path,
    today: NaiveDate,
    git: &dyn GitOps,
) -> Result<String, String> {
    if git.is_dirty(root)? {
        return Err(
            "working tree has uncommitted changes; run `harness-tui commit` to finish a \
             pending catalog edit, or clean the working tree first"
                .to_string(),
        );
    }
    ensure_branch(root, today, git)
}

/// Moves to the work branch. When that brought in newer commits, whatever the caller planned was
/// computed from an older catalog, so it has to be reviewed again.
fn ensure_branch(root: &Path, today: NaiveDate, git: &dyn GitOps) -> Result<String, String> {
    let before = git.head_sha(root)?;
    let branch = git.ensure_work_branch(root, &work_branch_name(today))?;
    if git.head_sha(root)? != before {
        return Err(format!(
            "`main` was behind origin: now on `{branch}` with the current catalog. \
             Nothing was changed; review the operation and run it again"
        ));
    }
    Ok(branch)
}

fn verify_clean_catalog(root: &Path) -> Result<(usize, usize), String> {
    let (written, hooks) = add_remove::rebuild_outputs(root)?;
    let report = verify::run(
        root,
        &verify::Options {
            strict: false,
            skip_generated: false,
        },
    )
    .map_err(|error| error.to_string())?;
    let errors = report.errors();
    if !errors.is_empty() {
        return Err(errors
            .into_iter()
            .map(|finding| finding.line())
            .collect::<Vec<_>>()
            .join("\n"));
    }
    Ok((written, hooks))
}

fn parse_head_manifest(root: &Path, git: &dyn GitOps) -> Result<Option<MirrorsFile>, String> {
    match git.file_at_head(root, "mirrors.yaml")? {
        Some(text) => crate::infra::yaml::parse_manifest(&text)
            .map(Some)
            .map_err(|error| error.to_string()),
        None => Ok(None),
    }
}

fn effective_entry_ref(manifest: &MirrorsFile, slug: &Slug) -> Option<RefName> {
    let entry = manifest.mirrors.get(slug)?;
    entry
        .reference
        .clone()
        .or_else(|| manifest.default_ref.clone())
        .or_else(|| RefName::parse(DEFAULT_REF).ok())
}

fn derived_paths(catalog: &Catalog) -> BTreeSet<String> {
    let mut set = BTreeSet::from([
        catalog.config.output.clone(),
        catalog.config.docs_output.clone(),
    ]);
    if let Some(notices) = &catalog.config.notices_output {
        set.insert(notices.clone());
    }
    if let Some(skill) = &catalog.config.skill_catalog_output {
        set.insert(skill.clone());
    }
    set
}

fn runner_to_originals_map(root: &Path, catalog: &Catalog) -> BTreeMap<String, Category> {
    let mut entry_to_cat: BTreeMap<String, Category> = BTreeMap::new();
    for source in &catalog.sources {
        if source.kind != SourceKind::Original {
            continue;
        }
        let Ok(cat) = Category::parse(&source.category) else {
            continue;
        };
        for hook in &source.hooks {
            if let Some(exe) = hook.entry().and_then(|e| e.split_whitespace().next()) {
                entry_to_cat.insert(exe.to_string(), cat.clone());
            }
        }
    }

    let mut map: BTreeMap<String, Category> = BTreeMap::new();
    if let Ok(pyproject_text) = std::fs::read_to_string(root.join("pyproject.toml"))
        && let Ok(doc) = toml::from_str::<toml::Value>(&pyproject_text)
        && let Some(scripts) = doc
            .get("project")
            .and_then(|p| p.get("scripts"))
            .and_then(toml::Value::as_table)
    {
        for (exe, target) in scripts {
            if let Some(cat) = entry_to_cat.get(exe)
                && let Some(target_str) = target.as_str()
                && let Some(mod_part) = target_str.split(':').next()
                && let Some(rel_mod) = mod_part.strip_prefix("runners.")
            {
                map.insert(
                    format!("runners/{}.py", rel_mod.replace('.', "/")),
                    cat.clone(),
                );
            }
        }
    }
    if let Ok(pkg_text) = std::fs::read_to_string(root.join("package.json"))
        && let Ok(doc) = serde_json::from_str::<serde_json::Value>(&pkg_text)
        && let Some(bins) = doc.get("bin").and_then(serde_json::Value::as_object)
    {
        for (exe, rel) in bins {
            if let Some(cat) = entry_to_cat.get(exe)
                && let Some(rel_str) = rel.as_str()
            {
                map.insert(rel_str.trim_start_matches("./").to_string(), cat.clone());
            }
        }
    }
    map
}

fn original_hook_categories(
    root: &Path,
    catalog: &Catalog,
    git: &dyn GitOps,
) -> BTreeMap<HookId, Category> {
    let mut map: BTreeMap<HookId, Category> = BTreeMap::new();
    for source in &catalog.sources {
        if source.kind == SourceKind::Original
            && let Ok(cat) = Category::parse(&source.category)
        {
            for hook in &source.hooks {
                map.insert(hook.id.clone(), cat.clone());
            }
            let head_path = format!(
                "{}/{}/originals/.pre-commit-hooks.yaml",
                catalog.config.source_root, source.category
            );
            if let Ok(Some(text)) = git.file_at_head(root, &head_path)
                && let Ok(parsed) = crate::infra::yaml::from_str::<Vec<Hook>>(&text)
            {
                for hook in parsed {
                    map.entry(hook.id).or_insert_with(|| cat.clone());
                }
            }
        }
    }
    map
}

/// Inspects working-tree changes against `HEAD` and determines the single touched [`CatalogUnit`].
pub fn detect_single_unit(
    root: &Path,
    catalog: &Catalog,
    git: &dyn GitOps,
) -> Result<(CatalogUnit, Option<MirrorsFile>, Vec<String>), String> {
    let changed = git.changed_files(root)?;
    if changed.is_empty() {
        return Err("working tree is clean: nothing to commit".to_string());
    }

    let head_manifest = parse_head_manifest(root, git)?;
    let derived = derived_paths(catalog);
    let runner_map = runner_to_originals_map(root, catalog);
    let hook_cats = original_hook_categories(root, catalog, git);
    let source_prefix = format!("{}/", catalog.config.source_root);

    let mut units: BTreeSet<CatalogUnit> = BTreeSet::new();
    let mut unrelated: Vec<String> = Vec::new();
    let mut test_files: Vec<String> = Vec::new();
    let mut has_originals_runner = false;

    for path in &changed {
        if derived.contains(path) {
            continue;
        }
        if path == "mirrors.yaml" {
            if let Some(before) = &head_manifest {
                if before.github_mirror_url != catalog.manifest.github_mirror_url
                    || before.default_ref != catalog.manifest.default_ref
                {
                    unrelated.push("mirrors.yaml (global settings)".to_string());
                }
                let all_slugs: BTreeSet<&Slug> = before
                    .mirrors
                    .keys()
                    .chain(catalog.manifest.mirrors.keys())
                    .collect();
                for slug in all_slugs {
                    if before.mirrors.get(slug) != catalog.manifest.mirrors.get(slug) {
                        units.insert(CatalogUnit::Mirror((*slug).clone()));
                    }
                }
                let before_dis: BTreeSet<&HookId> = before.disabled_hooks.iter().collect();
                let after_dis: BTreeSet<&HookId> = catalog.manifest.disabled_hooks.iter().collect();
                for hook_id in before_dis.symmetric_difference(&after_dis) {
                    if let Some(cat) = hook_cats.get(*hook_id) {
                        units.insert(CatalogUnit::Originals(cat.clone()));
                    } else {
                        unrelated.push(format!("mirrors.yaml (unknown hook `{hook_id}`)"));
                    }
                }
            } else {
                for slug in catalog.manifest.mirrors.keys() {
                    units.insert(CatalogUnit::Mirror(slug.clone()));
                }
            }
            continue;
        }
        if let Some(rest) = path.strip_prefix(&source_prefix) {
            let parts: Vec<&str> = rest.split('/').collect();
            if parts.len() >= 2 && parts[1] == "originals" {
                let cat = Category::parse(parts[0]).map_err(|e| e.to_string())?;
                units.insert(CatalogUnit::Originals(cat));
                continue;
            }
            if parts.len() == 4 && parts[3] == "README.md" {
                continue;
            }
            if parts.len() >= 4 {
                let slug =
                    Slug::parse(format!("{}/{}", parts[1], parts[2])).map_err(|e| e.to_string())?;
                units.insert(CatalogUnit::Mirror(slug));
                continue;
            }
            unrelated.push(path.clone());
            continue;
        }
        if path.starts_with("runners/") {
            if let Some(cat) = runner_map.get(path) {
                has_originals_runner = true;
                units.insert(CatalogUnit::Originals(cat.clone()));
            } else {
                unrelated.push(path.clone());
            }
            continue;
        }
        if path.starts_with("tests/") {
            test_files.push(path.clone());
            continue;
        }
        unrelated.push(path.clone());
    }

    if units.is_empty() {
        return Err(
            "no catalog mirror or originals changes detected in the working tree".to_string(),
        );
    }
    if units.len() > 1 {
        let names: Vec<String> = units.into_iter().map(|u| u.to_string()).collect();
        return Err(format!(
            "at most one catalog unit may be committed at once, found {}: {}",
            names.len(),
            names.join(", ")
        ));
    }

    let unit = units.into_iter().next().expect("len == 1");
    if matches!(unit, CatalogUnit::Mirror(_)) || !has_originals_runner {
        unrelated.extend(test_files);
    }
    if !unrelated.is_empty() {
        return Err(format!(
            "cannot mix `{unit}` with unrelated modified files: {}",
            unrelated.join(", ")
        ));
    }

    Ok((unit, head_manifest, changed))
}

/// Infers the exact [`CatalogCommit`] message from the single changed unit on disk vs `HEAD`.
pub fn infer_catalog_commit(
    root: &Path,
    catalog: &Catalog,
    git: &dyn GitOps,
    custom_summary: Option<&str>,
) -> Result<CatalogCommit, String> {
    let (unit, head_manifest, changed) = detect_single_unit(root, catalog, git)?;
    match unit {
        CatalogUnit::Mirror(slug) => {
            let before = head_manifest.as_ref().and_then(|m| m.mirrors.get(&slug));
            let after = catalog.manifest.mirrors.get(&slug);
            match (before, after) {
                (None, Some(_)) => {
                    let reference = effective_entry_ref(&catalog.manifest, &slug)
                        .ok_or_else(|| format!("missing ref for `{slug}`"))?;
                    Ok(CatalogCommit::MirrorAdd { slug, reference })
                }
                (Some(_), None) => Ok(CatalogCommit::MirrorRemove { slug }),
                (Some(b), Some(a)) if !b.enabled && a.enabled => {
                    let reference = effective_entry_ref(&catalog.manifest, &slug)
                        .ok_or_else(|| format!("missing ref for `{slug}`"))?;
                    Ok(CatalogCommit::MirrorEnable { slug, reference })
                }
                (Some(b), Some(a)) if b.enabled && !a.enabled => {
                    Ok(CatalogCommit::MirrorDisable { slug })
                }
                (Some(_), Some(_)) => {
                    let b_ref = head_manifest
                        .as_ref()
                        .and_then(|m| effective_entry_ref(m, &slug));
                    let a_ref = effective_entry_ref(&catalog.manifest, &slug);
                    if let (Some(from), Some(to)) = (b_ref, a_ref)
                        && from != to
                    {
                        return Ok(CatalogCommit::MirrorBump { slug, from, to });
                    }
                    let detail = infer_mirror_configure_detail(
                        head_manifest.as_ref().and_then(|m| m.mirrors.get(&slug)),
                        catalog.manifest.mirrors.get(&slug),
                    );
                    Ok(CatalogCommit::MirrorConfigure { slug, detail })
                }
                (None, None) => Ok(CatalogCommit::MirrorConfigure {
                    slug,
                    detail: "sync".to_string(),
                }),
            }
        }
        CatalogUnit::Originals(category) => {
            if let Some(summary) = custom_summary.map(str::trim).filter(|s| !s.is_empty()) {
                return Ok(CatalogCommit::OriginalsFix {
                    category,
                    summary: summary.to_string(),
                });
            }
            infer_originals_commit(
                root,
                catalog,
                &category,
                head_manifest.as_ref(),
                &changed,
                git,
            )
        }
    }
}

fn infer_mirror_configure_detail(
    before: Option<&crate::domain::manifest::MirrorEntry>,
    after: Option<&crate::domain::manifest::MirrorEntry>,
) -> String {
    let (Some(b), Some(a)) = (before, after) else {
        return "sync".to_string();
    };
    let mut parts: Vec<&str> = Vec::new();
    if b.pins != a.pins {
        parts.push("pins");
    }
    if b.overrides != a.overrides {
        parts.push("overrides");
    }
    if b.drop != a.drop || b.disabled_hooks != a.disabled_hooks {
        parts.push("hooks");
    }
    if b.license != a.license {
        parts.push("license");
    }
    if parts.is_empty() {
        "sync".to_string()
    } else {
        parts.join(", ")
    }
}

fn infer_originals_commit(
    root: &Path,
    catalog: &Catalog,
    category: &Category,
    head_manifest: Option<&MirrorsFile>,
    changed_paths: &[String],
    git: &dyn GitOps,
) -> Result<CatalogCommit, String> {
    let rel_hooks = format!(
        "{}/{category}/originals/.pre-commit-hooks.yaml",
        catalog.config.source_root
    );
    let head_hooks: Vec<HookId> = git
        .file_at_head(root, &rel_hooks)?
        .and_then(|text| crate::infra::yaml::from_str::<Vec<Hook>>(&text).ok())
        .map(|f| f.into_iter().map(|h| h.id).collect())
        .unwrap_or_default();

    let curr_hooks: Vec<HookId> = catalog
        .sources
        .iter()
        .find(|s| s.kind == SourceKind::Original && s.category == category.as_str())
        .map(|s| s.hooks.iter().map(|h| h.id.clone()).collect())
        .unwrap_or_default();

    let before_set: BTreeSet<&HookId> = head_hooks.iter().collect();
    let after_set: BTreeSet<&HookId> = curr_hooks.iter().collect();
    let added: Vec<&HookId> = after_set.difference(&before_set).copied().collect();
    let removed: Vec<&HookId> = before_set.difference(&after_set).copied().collect();

    if added.len() == 1 && removed.is_empty() {
        return Ok(CatalogCommit::OriginalsAdd {
            category: category.clone(),
            hook: added[0].clone(),
        });
    }
    if removed.len() == 1 && added.is_empty() {
        return Ok(CatalogCommit::OriginalsRemove {
            category: category.clone(),
            hook: removed[0].clone(),
        });
    }

    if let Some(before_manifest) = head_manifest {
        let b_dis: BTreeSet<&HookId> = before_manifest.disabled_hooks.iter().collect();
        let a_dis: BTreeSet<&HookId> = catalog.manifest.disabled_hooks.iter().collect();
        let toggled: Vec<&&HookId> = b_dis.symmetric_difference(&a_dis).collect();
        if toggled.len() == 1 {
            return Ok(CatalogCommit::OriginalsUpdate {
                category: category.clone(),
                target: toggled[0].to_string(),
            });
        }
    }

    if let Some(runner_path) = changed_paths.iter().find(|p| p.starts_with("runners/"))
        && let Some(stem) = Path::new(runner_path).file_stem().and_then(|s| s.to_str())
    {
        return Ok(CatalogCommit::OriginalsUpdate {
            category: category.clone(),
            target: stem.replace('_', "-"),
        });
    }

    let target = match curr_hooks.as_slice() {
        [single] => single.to_string(),
        _ => "hooks".to_string(),
    };
    Ok(CatalogCommit::OriginalsUpdate {
        category: category.clone(),
        target,
    })
}

/// Runs `build` + `verify`, ensures `feat/YYYYMMDD`, infers the single-unit commit and commits.
pub fn commit_pending(
    root: &Path,
    today: NaiveDate,
    custom_summary: Option<&str>,
    git: &dyn GitOps,
) -> Result<MutationOutcome, String> {
    if !git.is_dirty(root)? {
        return Err("working tree is clean: nothing to commit".to_string());
    }
    let branch = git.ensure_work_branch(root, &work_branch_name(today))?;
    let (written, hooks) = verify_clean_catalog(root)?;
    let catalog = load::catalog(root).map_err(|e| e.to_string())?;
    let commit = infer_catalog_commit(root, &catalog, git, custom_summary)?;
    let subject = commit.subject();
    let sha = git.stage_and_commit(root, &[], &subject)?;
    Ok(MutationOutcome::Committed {
        branch,
        sha,
        subject,
        summary: format!("rebuilt {written} outputs ({hooks} hooks)"),
    })
}

/// Bumps a single mirror, rebuilds, verifies, and commits on `feat/YYYYMMDD`.
pub fn bump_and_commit(
    root: &Path,
    catalog: &Catalog,
    plan: &update::UpdatePlan,
    today: NaiveDate,
    sync_options: &sync::Overrides,
    downloader: &dyn Downloader,
    github: &dyn GitHubApi,
    git: &dyn GitOps,
    progress: &mut dyn FnMut(&str),
) -> Result<MutationOutcome, String> {
    let branch = ensure_clean_and_branch(root, today, git)?;
    let applied = update::apply(
        root,
        catalog,
        std::slice::from_ref(plan),
        sync_options,
        downloader,
        github,
        progress,
    )
    .and_then(|outcomes| {
        outcomes
            .into_iter()
            .next()
            .unwrap_or_else(|| Err("no bump outcome".to_string()))
    });
    let synced = match applied {
        Ok(synced) => synced,
        // The tree was clean, so everything changed in these paths came from this bump.
        Err(error) => {
            let mut paths = vec!["mirrors.yaml"];
            if let Some(mirror) = catalog.mirror(&plan.slug) {
                paths.push(&mirror.dir);
            }
            return Err(match git.restore_paths(root, &paths) {
                Ok(()) => error,
                Err(cleanup) => format!("{error}\nfiles were left modified: {cleanup}"),
            });
        }
    };

    let commit = match plan.from != plan.to {
        true => CatalogCommit::MirrorBump {
            slug: plan.slug.clone(),
            from: RefName::parse(&plan.from).map_err(|e| e.to_string())?,
            to: RefName::parse(&plan.to).map_err(|e| e.to_string())?,
        },
        false => CatalogCommit::MirrorConfigure {
            slug: plan.slug.clone(),
            detail: "sync".to_string(),
        },
    };

    match verify_clean_catalog(root) {
        Ok((written, hooks)) => {
            if !git.is_dirty(root)? {
                return Ok(MutationOutcome::NoChanges {
                    branch,
                    summary: format!(
                        "{}: already up to date at `{}`",
                        synced.slug, synced.reference
                    ),
                });
            }
            let subject = commit.subject();
            let sha = git.stage_and_commit(root, &[], &subject)?;
            Ok(MutationOutcome::Committed {
                branch,
                sha,
                subject,
                summary: format!(
                    "{}: bumped to `{}` ({} files); rebuilt {written} outputs ({hooks} hooks)",
                    synced.slug,
                    synced.reference,
                    synced.written.len()
                ),
            })
        }
        Err(reason) => Ok(MutationOutcome::Deferred {
            branch,
            summary: format!(
                "{}: synced at `{}` ({} files)",
                synced.slug,
                synced.reference,
                synced.written.len()
            ),
            reason,
        }),
    }
}

/// How a [`bump_queue`] ended. Every entry of `done` is already committed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QueueReport {
    pub done: Vec<Slug>,
    /// The mirror the queue stopped at, and why.
    pub failed: Option<(Slug, String)>,
    pub remaining: Vec<Slug>,
}

/// Bumps mirrors one after the other, one commit each. Stops at the first mirror that cannot be
/// committed, or before the next one once `cancel` is set.
pub fn bump_queue(
    root: &Path,
    plans: &[update::UpdatePlan],
    today: NaiveDate,
    sync_options: &sync::Overrides,
    downloader: &dyn Downloader,
    github: &dyn GitHubApi,
    git: &dyn GitOps,
    cancel: &std::sync::atomic::AtomicBool,
    progress: &mut dyn FnMut(&str),
) -> QueueReport {
    let mut report = QueueReport::default();
    for (index, plan) in plans.iter().enumerate() {
        if cancel.load(std::sync::atomic::Ordering::Relaxed) {
            report.remaining = plans[index..].iter().map(|p| p.slug.clone()).collect();
            return report;
        }
        let position = format!("[{}/{}]", index + 1, plans.len());
        progress(&format!("{position} {}", plan.slug));
        // Each commit moves the catalog, so every bump starts from what is on disk.
        let outcome = load::catalog(root)
            .map_err(|error| error.to_string())
            .and_then(|catalog| {
                bump_and_commit(
                    root,
                    &catalog,
                    plan,
                    today,
                    sync_options,
                    downloader,
                    github,
                    git,
                    &mut |line| progress(&format!("{position} {line}")),
                )
            });
        let problem = match outcome {
            Ok(outcome @ MutationOutcome::Deferred { .. }) => outcome.display_summary(),
            Ok(_) => {
                report.done.push(plan.slug.clone());
                continue;
            }
            Err(error) => error,
        };
        report.failed = Some((plan.slug.clone(), problem));
        report.remaining = plans[index + 1..].iter().map(|p| p.slug.clone()).collect();
        return report;
    }
    report
}

/// Adds a new mirror, rebuilds/verifies when possible, and commits (or defers when pins are needed).
pub fn add_and_commit(
    root: &Path,
    catalog: &Catalog,
    new: &add_remove::NewMirror,
    today: NaiveDate,
    sync_options: &sync::Overrides,
    downloader: &dyn Downloader,
    github: &dyn GitHubApi,
    git: &dyn GitOps,
    progress: &mut dyn FnMut(&str),
) -> Result<MutationOutcome, String> {
    let branch = ensure_clean_and_branch(root, today, git)?;
    let added = add_remove::add(
        root,
        catalog,
        new,
        downloader,
        github,
        sync_options,
        progress,
    )?;

    match verify_clean_catalog(root) {
        Ok((written, hooks)) => {
            let subject = CatalogCommit::MirrorAdd {
                slug: added.slug.clone(),
                reference: new.reference.clone(),
            }
            .subject();
            let sha = git.stage_and_commit(root, &[], &subject)?;
            Ok(MutationOutcome::Committed {
                branch,
                sha,
                subject,
                summary: format!(
                    "added {} at `{}` (license: {}); rebuilt {written} outputs ({hooks} hooks)",
                    added.slug, added.reference, added.license
                ),
            })
        }
        Err(reason) => Ok(MutationOutcome::Deferred {
            branch,
            summary: format!(
                "added {} at `{}` (license: {})",
                added.slug, added.reference, added.license
            ),
            reason,
        }),
    }
}

/// Removes a mirror permanently, rebuilds, verifies, and commits on `feat/YYYYMMDD`.
pub fn remove_and_commit(
    root: &Path,
    catalog: &Catalog,
    slug: &Slug,
    today: NaiveDate,
    git: &dyn GitOps,
) -> Result<MutationOutcome, String> {
    let branch = ensure_clean_and_branch(root, today, git)?;
    let summary = add_remove::uninstall(root, catalog, slug)?;
    verify_clean_catalog(root)?;
    let subject = CatalogCommit::MirrorRemove { slug: slug.clone() }.subject();
    let sha = git.stage_and_commit(root, &[], &subject)?;
    Ok(MutationOutcome::Committed {
        branch,
        sha,
        subject,
        summary,
    })
}

/// Enables a disabled mirror, syncs, rebuilds, verifies, and commits (or defers if pins needed).
pub fn enable_and_commit(
    root: &Path,
    catalog: &Catalog,
    slug: &Slug,
    today: NaiveDate,
    sync_options: &sync::Overrides,
    downloader: &dyn Downloader,
    github: &dyn GitHubApi,
    git: &dyn GitOps,
    progress: &mut dyn FnMut(&str),
) -> Result<MutationOutcome, String> {
    let branch = ensure_clean_and_branch(root, today, git)?;
    let summary = add_remove::enable(
        root,
        catalog,
        slug,
        downloader,
        github,
        sync_options,
        progress,
    )?;
    match verify_clean_catalog(root) {
        Ok(_) => {
            let reloaded = load::catalog(root).map_err(|e| e.to_string())?;
            let reference = effective_entry_ref(&reloaded.manifest, slug)
                .ok_or_else(|| format!("missing ref for `{slug}`"))?;
            let subject = CatalogCommit::MirrorEnable {
                slug: slug.clone(),
                reference,
            }
            .subject();
            let sha = git.stage_and_commit(root, &[], &subject)?;
            Ok(MutationOutcome::Committed {
                branch,
                sha,
                subject,
                summary,
            })
        }
        Err(reason) => Ok(MutationOutcome::Deferred {
            branch,
            summary,
            reason,
        }),
    }
}

/// Disables an active mirror, rebuilds, verifies, and commits on `feat/YYYYMMDD`.
pub fn disable_and_commit(
    root: &Path,
    catalog: &Catalog,
    slug: &Slug,
    today: NaiveDate,
    git: &dyn GitOps,
) -> Result<MutationOutcome, String> {
    let branch = ensure_clean_and_branch(root, today, git)?;
    let summary = add_remove::disable(root, catalog, slug)?;
    verify_clean_catalog(root)?;
    let subject = CatalogCommit::MirrorDisable { slug: slug.clone() }.subject();
    let sha = git.stage_and_commit(root, &[], &subject)?;
    Ok(MutationOutcome::Committed {
        branch,
        sha,
        subject,
        summary,
    })
}

/// Re-syncs a single mirror at its pinned ref, rebuilds, verifies, and commits if files changed.
pub fn sync_and_commit(
    root: &Path,
    catalog: &Catalog,
    slug: &Slug,
    today: NaiveDate,
    sync_options: &sync::Overrides,
    downloader: &dyn Downloader,
    github: &dyn GitHubApi,
    git: &dyn GitOps,
    progress: &mut dyn FnMut(&str),
) -> Result<MutationOutcome, String> {
    let Some(mirror) = catalog.mirror(slug) else {
        return Err(format!("`{slug}` is not in mirrors.yaml"));
    };
    if !mirror.entry.enabled {
        return Err(format!(
            "`{slug}` is disabled in mirrors.yaml; enable it first"
        ));
    }
    let branch = ensure_clean_and_branch(root, today, git)?;
    let synced = sync::run(
        root,
        &catalog.manifest,
        mirror,
        downloader,
        github,
        sync_options,
        progress,
    )
    .map_err(|e| e.to_string())?;
    let (written, hooks) = verify_clean_catalog(root)?;
    let summary = format!(
        "{}: synced at `{}` ({} written); rebuilt {written} outputs ({hooks} hooks)",
        synced.slug,
        synced.reference,
        synced.written.len()
    );
    if !git.is_dirty(root)? {
        return Ok(MutationOutcome::NoChanges { branch, summary });
    }
    let subject = CatalogCommit::MirrorConfigure {
        slug: slug.clone(),
        detail: "sync".to_string(),
    }
    .subject();
    let sha = git.stage_and_commit(root, &[], &subject)?;
    Ok(MutationOutcome::Committed {
        branch,
        sha,
        subject,
        summary,
    })
}

/// Toggles hooks belonging to a single catalog unit, rebuilds, verifies, and commits.
pub fn toggle_hooks_and_commit(
    root: &Path,
    catalog: &Catalog,
    targets: &[(Option<Slug>, HookId)],
    enabled: bool,
    today: NaiveDate,
    git: &dyn GitOps,
) -> Result<MutationOutcome, String> {
    if targets.is_empty() {
        return Err("no hooks selected".to_string());
    }
    let hook_cats = original_hook_categories(root, catalog, git);
    let mut target_units: BTreeSet<CatalogUnit> = BTreeSet::new();
    for (slug_opt, hook_id) in targets {
        match slug_opt {
            Some(slug) => {
                target_units.insert(CatalogUnit::Mirror(slug.clone()));
            }
            None => {
                let cat = hook_cats
                    .get(hook_id)
                    .ok_or_else(|| format!("unknown original hook `{hook_id}`"))?;
                target_units.insert(CatalogUnit::Originals(cat.clone()));
            }
        }
    }
    if target_units.len() > 1 {
        return Err(
            "select a single mirror or originals source group to toggle hooks \
             (at most 1 catalog unit per commit)"
                .to_string(),
        );
    }

    let branch = ensure_clean_and_branch(root, today, git)?;
    let summary = add_remove::set_hooks_enabled(root, catalog, targets, enabled)?;
    verify_clean_catalog(root)?;
    let reloaded = load::catalog(root).map_err(|e| e.to_string())?;
    let commit = infer_catalog_commit(root, &reloaded, git, None)?;
    let subject = commit.subject();
    let sha = git.stage_and_commit(root, &[], &subject)?;
    Ok(MutationOutcome::Committed {
        branch,
        sha,
        subject,
        summary,
    })
}

/// Edits an existing mirror's ref, license or pins in place (including finishing a deferred `add`),
/// rebuilds, verifies, and commits on `feat/YYYYMMDD`.
pub fn edit_mirror_and_commit(
    root: &Path,
    catalog: &Catalog,
    slug: &Slug,
    reference: Option<RefName>,
    license: Option<Option<String>>,
    pins: Option<Pins>,
    today: NaiveDate,
    downloader: &dyn Downloader,
    github: &dyn GitHubApi,
    git: &dyn GitOps,
    progress: &mut dyn FnMut(&str),
) -> Result<MutationOutcome, String> {
    if git.is_dirty(root)? {
        let (dirty_unit, _, _) = detect_single_unit(root, catalog, git)?;
        if dirty_unit != CatalogUnit::Mirror(slug.clone()) {
            return Err(format!(
                "working tree already has uncommitted changes for `{dirty_unit}`; \
                 commit or clean them before editing `{slug}`"
            ));
        }
    }
    let branch = ensure_branch(root, today, git)?;
    let mirror = catalog.mirror(slug).ok_or("mirror vanished")?;

    let mut changes: Vec<edit::Change> = Vec::new();
    let mut ref_moved = false;
    if let Some(reference) = &reference
        && reference.as_str() != mirror.reference
    {
        changes.push(edit::Change::SetRef {
            slug: slug.clone(),
            reference: reference.clone(),
        });
        ref_moved = true;
    }
    if let Some(license) = &license {
        changes.push(edit::Change::SetLicense {
            slug: slug.clone(),
            license: license.clone(),
        });
    }
    if let Some(pins) = &pins {
        changes.push(edit::Change::SetPins {
            slug: slug.clone(),
            pins: pins.clone(),
        });
    }
    if changes.is_empty() {
        return Ok(MutationOutcome::NoChanges {
            branch,
            summary: "nothing to change".to_string(),
        });
    }

    let text = load::manifest_text(root).map_err(|error| error.to_string())?;
    let planned = edit::ManifestEdit::plan(&text, &changes).map_err(|error| error.to_string())?;
    planned
        .write(&paths::manifest_path(root))
        .map_err(|error| error.to_string())?;
    progress("mirrors.yaml updated");

    let base_summary = if ref_moved && mirror.entry.enabled {
        let mut updated = mirror.clone();
        updated.reference = reference.expect("checked").to_string();
        let synced = sync::run(
            root,
            &catalog.manifest,
            &updated,
            downloader,
            github,
            &sync::Overrides::default(),
            progress,
        )
        .map_err(|error| format!("{slug}: {error}"))?;
        format!(
            "{slug}: synced at `{}` ({} files)",
            synced.reference,
            synced.written.len()
        )
    } else {
        format!("{slug}: updated")
    };

    let (written, hooks) = verify_clean_catalog(root)?;
    let reloaded = load::catalog(root).map_err(|e| e.to_string())?;
    let commit = infer_catalog_commit(root, &reloaded, git, None)?;
    let subject = commit.subject();
    let sha = git.stage_and_commit(root, &[], &subject)?;

    let _ = build::generate; // keep module link clear
    Ok(MutationOutcome::Committed {
        branch,
        sha,
        subject,
        summary: format!("{base_summary}; rebuilt {written} outputs ({hooks} hooks)"),
    })
}

/// Resets `HEAD~1` on an active `feat/*` branch when `HEAD` has not yet been pushed.
pub fn undo_last_commit(root: &Path, git: &dyn GitOps) -> Result<String, String> {
    let branch = git.current_branch(root)?;
    if !is_work_branch(&branch) {
        return Err(format!(
            "undo is only available on a `feat/*` work branch (currently on `{branch}`)"
        ));
    }
    if git.is_dirty(root)? {
        return Err(
            "working tree has uncommitted changes; discard or commit them before undoing"
                .to_string(),
        );
    }
    let ahead = git.ahead_count(root, "main")?;
    if ahead == 0 {
        return Err(format!("`{branch}` has no commits ahead of `main` to undo"));
    }
    if git.is_head_pushed(root, &branch)? {
        return Err(
            "the latest commit has already been pushed to `origin` and cannot be undone locally"
                .to_string(),
        );
    }
    let last_subject = git
        .commit_subjects_since(root, "main")?
        .pop()
        .unwrap_or_else(|| "last commit".to_string());
    git.reset_last_commit(root)?;
    Ok(format!(
        "reverted unpushed commit on `{branch}`: {last_subject}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::testing::archive_url;
    use crate::app::testing::fakes::{FakeDownloader, FakeGitHub};
    use crate::infra::fs as files;
    use crate::infra::git::FakeGit;

    fn dec2() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 2).unwrap()
    }

    fn buildable_fixture(dir: &Path, git: &FakeGit) -> Catalog {
        files::write_atomic(
            &dir.join("catalog.yaml"),
            "owner: ACME\nrepository_url: https://git.example.com/acme/git-hooks\n\
             source_root: pre_commit_hooks\noutput: .pre-commit-hooks.yaml\ndocs_output: docs/HOOKS.md\n",
        )
        .unwrap();
        let manifest = "github_mirror_url: https://mirror.example.com\ndefault_ref: main\nmirrors:\n\
                        \x20 org/tagged:\n    category: python\n    ref: v1.0.0\n    pins:\n\
                        \x20     tagged-check: tool==1.0.0\n";
        files::write_atomic(&dir.join("mirrors.yaml"), manifest).unwrap();
        let hooks =
            b"- id: tagged-check\n  name: tagged-check\n  entry: tool\n  language: python\n";
        files::write_atomic(
            &dir.join("pre_commit_hooks/python/org/tagged/.pre-commit-hooks.yaml"),
            std::str::from_utf8(hooks).unwrap(),
        )
        .unwrap();
        files::write_atomic(
            &dir.join("pre_commit_hooks/python/org/tagged/LICENSE"),
            "MIT License\n",
        )
        .unwrap();
        let lock = crate::domain::lock::LockFile {
            reference: RefName::parse("v1.0.0").unwrap(),
            commit: Some(
                crate::domain::ids::Sha::parse("1111111111111111111111111111111111111111").unwrap(),
            ),
            synced: None,
            branch: Some("main".to_string()),
            license: Some("MIT".to_string()),
            files: BTreeMap::from([
                (
                    ".pre-commit-hooks.yaml".to_string(),
                    files::sha256_hex(hooks),
                ),
                ("LICENSE".to_string(), files::sha256_hex(b"MIT License\n")),
            ]),
        };
        files::write_atomic(
            &dir.join("pre_commit_hooks/python/org/tagged/sync.lock.yaml"),
            &crate::infra::yaml::emit::lock(&lock),
        )
        .unwrap();
        add_remove::rebuild_outputs(dir).unwrap();
        git.with_state(|state| {
            state
                .head_files
                .insert("mirrors.yaml".to_string(), manifest.to_string());
        });
        load::catalog(dir).unwrap()
    }

    #[test]
    fn bump_creates_work_branch_and_commits_standardized_subject() {
        let dir = tempfile::tempdir().unwrap();
        let git = FakeGit::new("main");
        let catalog = buildable_fixture(dir.path(), &git);

        let mirror = catalog.mirror(&Slug::parse("org/tagged").unwrap()).unwrap();
        let plan = update::UpdatePlan::plan(mirror, "v1.1.0", None, None);

        let github = FakeGitHub::default()
            .commit("v1.1.0", &"9".repeat(40), "2026-12-02", "release")
            .repo("org/tagged", "main");
        let downloader = FakeDownloader::serving(
            &archive_url("org/tagged", "v1.1.0"),
            &[
                (
                    "tagged-v1.1.0/.pre-commit-hooks.yaml",
                    &b"- id: tagged-check\n  name: tagged-check\n  entry: tool\n  language: python\n"[..],
                ),
                ("tagged-v1.1.0/LICENSE", b"MIT License\n"),
            ],
        );

        let outcome = bump_and_commit(
            dir.path(),
            &catalog,
            &plan,
            dec2(),
            &sync::Overrides::default(),
            &downloader,
            &github,
            &git,
            &mut |_| {},
        )
        .expect("bump succeeds");

        match outcome {
            MutationOutcome::Committed {
                branch, subject, ..
            } => {
                assert_eq!(branch, "feat/20261202");
                assert_eq!(
                    subject,
                    "feat(mirror): bump org/tagged from v1.0.0 to v1.1.0"
                );
            }
            other => panic!("expected Committed, got {other:?}"),
        }
        assert_eq!(git.ahead_count(dir.path(), "main").unwrap(), 1);
    }

    #[test]
    fn the_queue_commits_each_bump_and_stops_at_the_first_failure() {
        let dir = tempfile::tempdir().unwrap();
        let git = FakeGit::new("main");
        let catalog = buildable_fixture(dir.path(), &git);
        let slug = Slug::parse("org/tagged").unwrap();
        let mut mirror = catalog.mirror(&slug).unwrap().clone();
        let mut plans = Vec::new();
        for target in ["v1.1.0", "v1.2.0", "v1.3.0"] {
            plans.push(update::UpdatePlan::plan(&mirror, target, None, None));
            mirror.reference = target.to_string();
        }
        let github = FakeGitHub::default()
            .commit("v1.1.0", &"4".repeat(40), "2026-12-02", "release")
            .repo("org/tagged", "main");
        // Only the first target can be downloaded.
        let downloader = FakeDownloader::serving(
            &archive_url("org/tagged", "v1.1.0"),
            &[
                (
                    "tagged-v1.1.0/.pre-commit-hooks.yaml",
                    &b"- id: tagged-check\n  name: tagged-check\n  entry: tool\n  language: python\n"[..],
                ),
                ("tagged-v1.1.0/LICENSE", b"MIT License\n"),
            ],
        );
        let run = |cancelled: bool| {
            bump_queue(
                dir.path(),
                &plans,
                dec2(),
                &sync::Overrides::default(),
                &downloader,
                &github,
                &git,
                &std::sync::atomic::AtomicBool::new(cancelled),
                &mut |_| {},
            )
        };

        let cancelled = run(true);
        assert!(cancelled.done.is_empty() && cancelled.failed.is_none());
        assert_eq!(cancelled.remaining.len(), 3);

        let report = run(false);
        assert_eq!(report.done, vec![slug.clone()]);
        assert_eq!(report.failed.as_ref().map(|(at, _)| at), Some(&slug));
        assert_eq!(report.remaining.len(), 1);
        assert!(
            !git.is_dirty(dir.path()).unwrap(),
            "the failed bump is undone"
        );
        assert_eq!(
            git.commit_subjects_since(dir.path(), "main").unwrap(),
            vec!["feat(mirror): bump org/tagged from v1.0.0 to v1.1.0"]
        );
    }

    #[test]
    fn dirty_working_tree_blocks_one_shot_mutations() {
        let dir = tempfile::tempdir().unwrap();
        let git = FakeGit::new("main");
        let catalog = buildable_fixture(dir.path(), &git);
        git.with_state(|s| s.dirty = true);

        let err = remove_and_commit(
            dir.path(),
            &catalog,
            &Slug::parse("org/tagged").unwrap(),
            dec2(),
            &git,
        )
        .unwrap_err();
        assert!(err.contains("uncommitted changes"));
    }

    #[test]
    fn deferred_add_followed_by_edit_pins_commits_as_mirror_add() {
        let dir = tempfile::tempdir().unwrap();
        let git = FakeGit::new("feat/20261201");
        let catalog = buildable_fixture(dir.path(), &git);

        let slug = Slug::parse("acme/newtool").unwrap();
        let new = add_remove::NewMirror {
            slug: slug.clone(),
            category: Category::parse("python").unwrap(),
            reference: RefName::parse("v2.0.0").unwrap(),
            license: None,
        };
        let github = FakeGitHub::default()
            .commit("v2.0.0", &"7".repeat(40), "2026-12-02", "release")
            .repo("acme/newtool", "main");
        let downloader = FakeDownloader::serving(
            &archive_url("acme/newtool", "v2.0.0"),
            &[
                (
                    "newtool-v2.0.0/.pre-commit-hooks.yaml",
                    &b"- id: new-hook\n  name: new-hook\n  entry: new-hook\n  language: python\n"[..],
                ),
                ("newtool-v2.0.0/LICENSE", b"MIT License\n"),
            ],
        );

        // Step 1: add succeeds on disk, but verify fails because `new-hook` has no pin yet.
        let added = add_and_commit(
            dir.path(),
            &catalog,
            &new,
            dec2(),
            &sync::Overrides::default(),
            &downloader,
            &github,
            &git,
            &mut |_| {},
        )
        .unwrap();
        assert!(
            matches!(&added, MutationOutcome::Deferred { branch, .. } if branch == "feat/20261201")
        );

        // Simulate git reporting the newly added mirror files as dirty.
        git.with_state(|s| {
            s.changed_files = vec![
                "mirrors.yaml".to_string(),
                "pre_commit_hooks/python/acme/newtool/.pre-commit-hooks.yaml".to_string(),
                "pre_commit_hooks/python/acme/newtool/sync.lock.yaml".to_string(),
                "pre_commit_hooks/python/acme/newtool/LICENSE".to_string(),
            ];
        });

        // Step 2: user sets pins via edit_mirror_and_commit -> infers `feat(mirror): add ...`!
        let reloaded = load::catalog(dir.path()).unwrap();
        let mut pins = Pins::new();
        pins.insert(
            HookId::parse("new-hook").unwrap(),
            crate::domain::manifest::PinValue::One("newtool==2.0.0".to_string()),
        );
        let edited = edit_mirror_and_commit(
            dir.path(),
            &reloaded,
            &slug,
            None,
            None,
            Some(pins),
            dec2(),
            &downloader,
            &github,
            &git,
            &mut |_| {},
        )
        .unwrap();

        match edited {
            MutationOutcome::Committed {
                branch, subject, ..
            } => {
                assert_eq!(branch, "feat/20261201", "reuses existing feat/* branch");
                assert_eq!(subject, "feat(mirror): add acme/newtool@v2.0.0");
            }
            other => panic!("expected Committed, got {other:?}"),
        }
    }

    #[test]
    fn commit_pending_handles_originals_and_undo_blocks_pushed_commits() {
        let dir = tempfile::tempdir().unwrap();
        let git = FakeGit::new("main");
        let _catalog = buildable_fixture(dir.path(), &git);

        let orig_path = dir
            .path()
            .join("pre_commit_hooks/commons/originals/.pre-commit-hooks.yaml");
        std::fs::create_dir_all(orig_path.parent().unwrap()).unwrap();
        std::fs::write(
            &orig_path,
            "- id: custom-gate\n  name: custom-gate\n  entry: echo\n  language: system\n",
        )
        .unwrap();
        git.with_state(|s| {
            s.changed_files =
                vec!["pre_commit_hooks/commons/originals/.pre-commit-hooks.yaml".to_string()];
        });

        let committed = commit_pending(dir.path(), dec2(), None, &git).unwrap();
        match committed {
            MutationOutcome::Committed {
                branch, subject, ..
            } => {
                assert_eq!(branch, "feat/20261202");
                assert_eq!(subject, "feat(originals): add custom-gate in commons");
            }
            other => panic!("expected Committed, got {other:?}"),
        }

        // Undo works before push...
        let msg = undo_last_commit(dir.path(), &git).unwrap();
        assert!(msg.contains("feat(originals): add custom-gate in commons"));
        assert_eq!(git.ahead_count(dir.path(), "main").unwrap(), 0);

        // ...and blocks once pushed!
        git.stage_and_commit(
            dir.path(),
            &[],
            "feat(originals): add custom-gate in commons",
        )
        .unwrap();
        git.push_branch(dir.path(), "feat/20261202").unwrap();
        let err = undo_last_commit(dir.path(), &git).unwrap_err();
        assert!(err.contains("already been pushed"));
    }
}
