//! Building: the catalog turned into the files it generates.

use std::collections::HashMap;
use std::io;
use std::path::Path;

use crate::domain::catalog::{Catalog, Mirror};
use crate::domain::finding::{Code, Finding, Severity, Subject, sort};
use crate::domain::ids::Slug;
use crate::domain::policy;
use crate::domain::{lock::LockFile, manifest::MirrorEntry};

use super::render;

/// License file texts per mirror, `(file name, text)`, read from disk.
pub type LicenseTexts = HashMap<Slug, Vec<(String, String)>>;

/// One generated file.
#[derive(Debug, Clone, PartialEq)]
pub struct Output {
    /// Path relative to the repository root, `/`-separated.
    pub path: String,
    pub content: String,
}

/// What `build` would write, plus everything it found wrong on the way.
#[derive(Debug, Clone, PartialEq)]
pub struct Generation {
    /// Empty when any error was found: nothing is written over a broken catalog.
    pub outputs: Vec<Output>,
    pub findings: Vec<Finding>,
}

impl Generation {
    /// A generation that can be written: outputs exist and no error was found.
    pub fn is_ok(&self) -> bool {
        !self.outputs.is_empty() && self.errors().is_empty()
    }

    pub fn errors(&self) -> Vec<&Finding> {
        self.findings
            .iter()
            .filter(|finding| finding.severity == Severity::Error)
            .collect()
    }
}

/// Renders every generated file. Everything it needs is passed in, so the
/// result depends only on the catalog.
pub fn generate(catalog: &Catalog, license_texts: &LicenseTexts) -> Generation {
    let export = policy::export(catalog);
    let mut findings = catalog.findings.clone();
    findings.extend(export.findings.iter().cloned());
    for mirror in &catalog.mirrors {
        if mirror.entry.enabled {
            findings.extend(policy::license_findings(mirror));
        }
    }
    sort(&mut findings);
    if findings
        .iter()
        .any(|finding| finding.severity == Severity::Error)
    {
        return Generation {
            outputs: Vec::new(),
            findings,
        };
    }

    let manifest = match render::manifest::render(catalog, &export) {
        Ok(manifest) => manifest,
        Err(error) => return refused(error),
    };
    let groups = render::groups(catalog, &export);
    let docs = render::catalog_doc::render(&groups, &catalog.config);

    let mut outputs = vec![
        Output {
            path: catalog.config.output.clone(),
            content: manifest,
        },
        Output {
            path: catalog.config.docs_output.clone(),
            content: docs.clone(),
        },
    ];
    if let Some(skill) = &catalog.config.skill_catalog_output {
        outputs.push(Output {
            path: skill.clone(),
            content: docs.clone(),
        });
    }

    // A mirror is documented only once it is active and both halves are known:
    // the manifest entry and what `sync` resolved it into.
    let documented: Vec<&Mirror> = catalog
        .mirrors
        .iter()
        .filter(|mirror| mirror.entry.enabled && mirror.source.is_some() && mirror.lock.is_some())
        .collect();
    if let Some(notices) = &catalog.config.notices_output
        && !documented.is_empty()
    {
        let inputs: Vec<render::notices::NoticeInput> = documented
            .iter()
            .map(|mirror| notice_input(mirror, license_texts))
            .collect();
        outputs.push(Output {
            path: notices.clone(),
            content: render::notices::render(&catalog.config.owner, &inputs),
        });
    }
    for mirror in &documented {
        if let Some(lock) = &mirror.lock {
            outputs.push(Output {
                path: format!("{}/README.md", mirror.dir),
                content: render::readme::render(&readme_input(mirror, lock)),
            });
        }
    }

    Generation { outputs, findings }
}

fn refused(message: String) -> Generation {
    Generation {
        outputs: Vec::new(),
        findings: vec![Finding::error(
            Code::OperationFailed,
            Subject::Catalog,
            message,
        )],
    }
}

fn notice_input(mirror: &Mirror, license_texts: &LicenseTexts) -> render::notices::NoticeInput {
    render::notices::NoticeInput {
        slug: mirror.slug.clone(),
        rel: mirror.dir.clone(),
        upstream: mirror.entry.upstream_url(&mirror.slug),
        reference: mirror.reference.clone(),
        commit: mirror.lock.as_ref().and_then(|lock| lock.commit.clone()),
        license: mirror.effective_license().unwrap_or_default(),
        detected_license: mirror
            .lock
            .as_ref()
            .and_then(|lock| lock.license.clone())
            .unwrap_or_default(),
        license_files: license_texts.get(&mirror.slug).cloned().unwrap_or_default(),
    }
}

fn readme_input(mirror: &Mirror, lock: &LockFile) -> render::readme::ReadmeInput {
    let entry: &MirrorEntry = &mirror.entry;
    render::readme::ReadmeInput {
        slug: mirror.slug.clone(),
        upstream: entry.upstream_url(&mirror.slug),
        reference: mirror.reference.clone(),
        commit: lock.commit.clone(),
        synced: lock.synced,
        license: mirror.effective_license().unwrap_or_default(),
        branch: lock.branch.clone(),
        pins: entry.pins.clone(),
        disabled_hooks: entry.disabled_hooks.clone(),
        dropped: entry.drop.clone(),
        overrides: entry.overrides.clone(),
        mirrored: lock.files.clone(),
    }
}

/// Whether what is on disk for `output` is missing or differs from what would
/// be written. The comparison is byte for byte, as it was in the Python tool.
fn differs(root: &Path, output: &Output) -> bool {
    match std::fs::read_to_string(root.join(&output.path)) {
        Ok(current) => current != output.content,
        Err(_) => true,
    }
}

/// Generated files whose content on disk is missing or out of date.
pub fn stale(root: &Path, generation: &Generation) -> Vec<String> {
    generation
        .outputs
        .iter()
        .filter(|output| differs(root, output))
        .map(|output| output.path.clone())
        .collect()
}

/// Writes every output that differs from what is on disk. Returns the paths
/// written, `/`-separated and relative to the root.
pub fn write(root: &Path, generation: &Generation) -> io::Result<Vec<String>> {
    generation
        .outputs
        .iter()
        .filter(|output| differs(root, output))
        .map(|output| {
            crate::infra::fs::write_atomic(&root.join(&output.path), &output.content)
                .map(|()| output.path.clone())
        })
        .collect()
}
