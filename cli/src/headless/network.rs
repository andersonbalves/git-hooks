//! Output for the network subcommands: `check`, `diff`, `update`, `sync`,
//! `add`, `remove`.

use crate::app::check::MirrorCheck;
use crate::app::update::UpdatePlan;
use crate::domain::check::Decision;
use crate::domain::finding::Finding;
use crate::headless::Ui;
use crate::theme::ColorKey;
use serde::Serialize;

/// One row of `check` output, also the JSON schema.
#[derive(Debug, Clone, Serialize)]
pub struct CheckRow {
    pub slug: String,
    pub kind: crate::domain::check::RefKind,
    pub status: Decision,
    pub release: Option<String>,
}

pub fn check_rows(checks: &[MirrorCheck]) -> Vec<CheckRow> {
    checks
        .iter()
        .map(|check| CheckRow {
            slug: check.slug.to_string(),
            kind: check.kind,
            status: check.status.clone(),
            release: check.latest_release.clone(),
        })
        .collect()
}

/// The human table for `check`. Each row pairs a mirror with its answer, so
/// the pinned ref can be shown next to the proposal.
pub fn print_checks(ui: &Ui, rows: &[(&crate::domain::catalog::Mirror, &MirrorCheck)]) {
    for (mirror, check) in rows {
        let slug = format!("{:<40}", check.slug.to_string());
        match &check.status {
            Decision::UpToDate => {
                ui.out(&format!(
                    "{slug} {:<10} {}",
                    ui.paint(ColorKey::Success, "up to date"),
                    ui.paint(ColorKey::Muted, &format!("at {}", mirror.reference)),
                ));
            }
            Decision::UpdateAvailable {
                target,
                commit,
                date,
            } => {
                let mut line = format!("{slug} {:<10} → {}", "update", target);
                if let Some(date) = date {
                    line.push_str(&format!("  ({date})"));
                }
                if let Some(sha) = commit {
                    line.push_str(&format!("  {}", &sha[..sha.len().min(12)]));
                }
                ui.out(&ui.paint(ColorKey::Warning, &line));
                ui.out(&ui.paint(
                    ColorKey::Muted,
                    &format!("  currently at {}", mirror.reference),
                ));
            }
            Decision::Unreachable { reason } => {
                ui.out(&format!(
                    "{slug} {}",
                    ui.paint(ColorKey::Error, &format!("{:<10}", "unreachable"))
                ));
                ui.err(&format!("  {}", ui.paint(ColorKey::Muted, reason)));
            }
        }
    }
    let outdated = rows.iter().filter(|(_, check)| check.is_outdated()).count();
    let unreachable = rows
        .iter()
        .filter(|(_, check)| matches!(check.status, Decision::Unreachable { .. }))
        .count();
    ui.out(&format!(
        "\n{} mirrors: {} with updates, {} unreachable, {} up to date",
        rows.len(),
        ui.paint(ColorKey::Warning, &outdated.to_string()),
        ui.paint(ColorKey::Error, &unreachable.to_string()),
        ui.paint(
            ColorKey::Success,
            &(rows.len() - outdated - unreachable).to_string()
        ),
    ));
}

/// The plan for one mirror, before confirmation.
pub fn print_plan(ui: &Ui, plan: &UpdatePlan) {
    if plan.is_noop() {
        ui.out(&format!("{}: nothing to do", plan.slug));
        return;
    }
    let mut line = format!("{}: {} → {}", plan.slug, plan.from, plan.to);
    if let Some(date) = &plan.target_date {
        line.push_str(&format!(" ({date})"));
    }
    ui.out(&ui.paint(ColorKey::Warning, &line));
    for bump in &plan.pin_bumps {
        ui.out(&format!(
            "  pin `{}`: {} → {}",
            bump.hook,
            bump.from.to_list().join(", "),
            bump.to.to_list().join(", ")
        ));
    }
}

/// A `--dry-run` diff of mirrors.yaml.
pub fn print_manifest_diff(ui: &Ui, edit: &crate::app::edit::ManifestEdit) {
    ui.out(
        &ui.paint(ColorKey::DiffMeta, "--- mirrors.yaml (diff) ---")
            .to_string(),
    );
    for line in edit.diff() {
        let (key, text) = match line.kind {
            crate::app::text_diff::Kind::Add => (ColorKey::DiffAdd, format!("+{}", line.text)),
            crate::app::text_diff::Kind::Remove => {
                (ColorKey::DiffRemove, format!("-{}", line.text))
            }
            crate::app::text_diff::Kind::Keep => (ColorKey::Muted, format!(" {}", line.text)),
        };
        ui.out(&ui.paint(key, &text));
    }
}

/// What a compare between two versions found.
pub fn print_comparison(
    ui: &Ui,
    slug: &crate::domain::ids::Slug,
    comparison: &crate::infra::github::Comparison,
) {
    ui.out(&ui.paint(
        ColorKey::DiffMeta,
        &format!("{slug}: {}", comparison.html_url),
    ));
    let shown = comparison.commits.iter().take(30);
    for commit in shown {
        ui.out(&format!(
            "  {} {}{}",
            &commit.sha[..commit.sha.len().min(12)],
            commit.date.as_deref().unwrap_or(""),
            ui.paint(ColorKey::Muted, &commit.subject)
        ));
    }
    if comparison.truncated {
        ui.out(&format!(
            "  ... and more (the compare API truncated {} commits)",
            comparison.commits.len()
        ));
    }
    let hooks_file = comparison
        .files
        .iter()
        .find(|file| file.name.contains("pre-commit-hooks"))
        .map(|file| format!("{}, {}", file.name, file.status));
    if let Some(file) = hooks_file {
        ui.out(
            &ui.paint(ColorKey::Warning, &format!("hooks file changed: {file}"))
                .to_string(),
        );
    }
    let files: Vec<String> = comparison
        .files
        .iter()
        .map(|file| file.name.clone())
        .collect();
    ui.out(&format!("files touched: {}", files.join(", ")));
}

/// Findings from a partial operation.
pub fn print_findings(ui: &Ui, findings: &[Finding]) {
    ui.findings(findings);
}

/// Prints a `Finalize branch` (`pr`) preview to stdout.
pub fn print_pr_plan(ui: &Ui, plan: &crate::app::release_flow::PrPlan) {
    let action = match &plan.existing_pr {
        Some(existing) => format!("update PR #{} ({})", existing.number, existing.url),
        None => "open new PR -> main".to_string(),
    };
    ui.out(&ui.paint(
        ColorKey::DiffMeta,
        &format!("--- {} ({}) ---", plan.branch, action),
    ));
    ui.out(&format!(
        "title: {}",
        ui.paint(ColorKey::Warning, &plan.title)
    ));
    ui.out("");
    for line in plan.body.lines() {
        ui.out(line);
    }
}

/// Prints a `Generate Release` (`release`) Mode 4B preview to stdout.
pub fn print_release_plan(ui: &Ui, plan: &crate::app::release_flow::ReleasePlan) {
    ui.out(&ui.paint(
        ColorKey::DiffMeta,
        &format!(
            "--- release {} from PR #{} (`{}` by @{}) ---",
            plan.version, plan.pr.number, plan.pr.head_ref, plan.pr.author
        ),
    ));
    match &plan.merged_sha {
        Some(sha) => ui.out(&format!(
            "resuming: PR already merged at {}; only the tag and GitHub Release are missing",
            &sha[..sha.len().min(12)]
        )),
        None => ui.out(&format!(
            "commit: {}",
            ui.paint(
                ColorKey::Warning,
                &format!("chore(release): {}", plan.version)
            )
        )),
    }
    ui.out("");
    for line in plan.changelog_section.lines() {
        ui.out(line);
    }
}
