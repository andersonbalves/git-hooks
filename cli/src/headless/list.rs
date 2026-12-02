//! The `list` subcommand: every mirror and its sync state.

use std::path::Path;

use serde::Serialize;

use crate::app::load;
use crate::domain::catalog::{Catalog, Mirror};
use crate::domain::finding::{Severity, Subject};
use crate::domain::policy;
use crate::headless::{Ui, stdout_line, stdout_raw};
use crate::theme::ColorKey;

/// Output formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Table,
    Json,
    Yaml,
    Toml,
}

/// One row of `list`, also the JSON/YAML/TOML schema.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Row {
    pub slug: String,
    pub category: String,
    #[serde(rename = "ref")]
    pub reference: String,
    /// Short commit SHA from the lock, when synced.
    pub commit: Option<String>,
    /// The license the catalog exports, when known.
    pub license: Option<String>,
    pub upstream: String,
    /// Hooks this mirror exports after `drop`.
    pub hooks: usize,
    /// Last sync date, when recorded.
    pub synced: Option<String>,
    /// `ok`, `unsynced`, `stale lock`, `no hooks file` or `error`.
    pub status: String,
}

pub fn run(root: &Path, ui: &Ui, selectors: &[String], format: Format) -> Result<i32, String> {
    let catalog = load::catalog(root).map_err(|error| error.to_string())?;
    let mirrors = catalog
        .select(selectors)
        .map_err(|error| error.to_string())?;
    let export = policy::export(&catalog);
    let rows: Vec<Row> = mirrors
        .iter()
        .map(|mirror| row(&catalog, &export, mirror))
        .collect();

    match format {
        Format::Table => print_table(ui, &rows),
        Format::Json => stdout_line(
            &serde_json::to_string_pretty(&rows)
                .map_err(|error| error.to_string())?
                .to_string(),
        ),
        Format::Yaml => stdout_raw(
            &crate::infra::yaml::to_string(&rows)
                .map_err(|error| error.to_string())?
                .to_string(),
        ),
        Format::Toml => stdout_line(
            &toml::to_string_pretty(&Toml {
                mirrors: rows.clone(),
            })
            .map_err(|error| error.to_string())?
            .to_string(),
        ),
    }
    Ok(0)
}

#[derive(Serialize)]
struct Toml {
    mirrors: Vec<Row>,
}

fn row(catalog: &Catalog, export: &policy::Export, mirror: &Mirror) -> Row {
    let hooks = mirror
        .source
        .and_then(|index| export.hooks.get(index))
        .map_or(0, Vec::len);
    let has_error = catalog.findings.iter().any(|finding| {
        finding.severity == Severity::Error
            && finding.subject == Subject::Mirror(mirror.slug.clone())
    });
    let status = if !mirror.entry.enabled {
        "disabled"
    } else if mirror.source.is_none() {
        "no hooks file"
    } else if mirror.lock.is_none() {
        "unsynced"
    } else if mirror
        .lock
        .as_ref()
        .is_some_and(|lock| lock.reference.as_str() != mirror.reference)
    {
        "stale lock"
    } else if has_error {
        "error"
    } else {
        "ok"
    };
    Row {
        slug: mirror.slug.to_string(),
        category: mirror.entry.category.to_string(),
        reference: mirror.reference.clone(),
        commit: mirror
            .lock
            .as_ref()
            .and_then(|lock| lock.commit.as_ref())
            .map(|sha| sha.short().to_string()),
        license: mirror.effective_license(),
        upstream: mirror.entry.upstream_url(&mirror.slug),
        hooks,
        synced: mirror
            .lock
            .as_ref()
            .and_then(|lock| lock.synced)
            .map(|date| date.format("%Y-%m-%d").to_string()),
        status: status.to_string(),
    }
}

fn print_table(ui: &Ui, rows: &[Row]) {
    let mut table = comfy_table::Table::new();
    table.load_style(comfy_table::presets::ASCII_MARKDOWN);
    table.set_header([
        "slug", "category", "ref", "commit", "license", "hooks", "status",
    ]);
    for row in rows {
        let status_key = match row.status.as_str() {
            "ok" => ColorKey::Success,
            "disabled" => ColorKey::Muted,
            "error" | "stale lock" | "no hooks file" => ColorKey::Error,
            _ => ColorKey::Pending,
        };
        table.add_row([
            row.slug.as_str(),
            row.category.as_str(),
            row.reference.as_str(),
            row.commit.as_deref().unwrap_or("-"),
            row.license.as_deref().unwrap_or("-"),
            row.hooks.to_string().as_str(),
            ui.paint(status_key, &row.status).as_str(),
        ]);
    }
    stdout_line(&format!("{table}"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_row_schema_is_stable() {
        let row = Row {
            slug: "a/b".into(),
            category: "python".into(),
            reference: "v1.0.0".into(),
            commit: Some("9026c9127e15".into()),
            license: Some("MIT".into()),
            upstream: "https://github.com/a/b".into(),
            hooks: 3,
            synced: Some("2026-11-30".into()),
            status: "ok".into(),
        };
        let json = serde_json::to_value(&row).expect("json");
        assert_eq!(json["ref"], "v1.0.0", "the field is `ref`, not `reference`");
        assert_eq!(json["hooks"], 3);
        assert_eq!(json["commit"], "9026c9127e15");
    }
}
