//! The generated files, as pure functions from the catalog to text.
//!
//! Each module is one output of `harness-tui build`. They are ports of the
//! Python generator so that the result means the same thing it always did;
//! only the root manifest changes shape, because it now splices the upstream
//! text instead of re-emitting it through a YAML library.

pub mod catalog_doc;
pub mod manifest;
pub mod notices;
pub mod readme;

use crate::domain::catalog::{Catalog, Source, SourceKind};
use crate::domain::hook::Hook;
use crate::domain::ids::{Sha, Slug};
use crate::domain::policy::Export;

/// One exported hook with everything the generated docs state about it.
#[derive(Debug, Clone, PartialEq)]
pub struct HookInfo<'a> {
    pub category: &'a str,
    pub source: &'a Source,
    pub hook: &'a Hook,
    /// Mirror group: `None` for originals.
    pub mirror: Option<MirrorInfo<'a>>,
}

/// What the docs say about the mirror a hook comes from.
#[derive(Debug, Clone, PartialEq)]
pub struct MirrorInfo<'a> {
    pub slug: &'a Slug,
    pub upstream: String,
    pub reference: &'a str,
    pub commit: Option<&'a Sha>,
    /// The license the catalog exports (manifest override, else detected).
    pub license: String,
}

/// Exported hooks grouped by source, in catalog order, skipping sources that
/// export nothing.
pub fn groups<'a>(catalog: &'a Catalog, export: &'a Export) -> Vec<Vec<HookInfo<'a>>> {
    catalog
        .sources
        .iter()
        .zip(&export.hooks)
        .filter_map(|(source, hooks)| {
            let mirror = match (
                &source.kind,
                source.slug().and_then(|slug| catalog.mirror(slug)),
            ) {
                (SourceKind::Mirror(_), Some(mirror)) => Some(MirrorInfo {
                    slug: &mirror.slug,
                    upstream: mirror.entry.upstream_url(&mirror.slug),
                    reference: &mirror.reference,
                    commit: mirror.lock.as_ref().and_then(|lock| lock.commit.as_ref()),
                    license: mirror.effective_license().unwrap_or_default(),
                }),
                _ => None,
            };
            (!hooks.is_empty()).then(|| {
                hooks
                    .iter()
                    .map(|hook| HookInfo {
                        category: &source.category,
                        source,
                        hook,
                        mirror: mirror.clone(),
                    })
                    .collect()
            })
        })
        .collect()
}

/// A cell in a Markdown table: one line, pipes escaped.
fn cell(value: &str) -> String {
    let replaced = value.replace('\n', " ");
    let value = replaced.trim();
    if value.is_empty() {
        return String::new();
    }
    value.replace('|', "\\|")
}

/// A cell wrapped in backticks, doubled when the value itself has one.
fn code(value: &str) -> String {
    let value = cell(value);
    if value.contains('`') {
        format!("``{value}``")
    } else {
        format!("`{value}`")
    }
}

/// The command plus default arguments, as pre-commit would run them.
fn entry(hook: &Hook) -> String {
    match hook.entry() {
        Some(entry) => std::iter::once(entry.to_string())
            .chain(hook.args())
            .collect::<Vec<_>>()
            .join(" "),
        None => hook.args().join(" "),
    }
}
