//! `catalog.yaml`: the repository's identity and where its generated files go.
//!
//! The file predates this tool and is shared with the legacy Python one, so
//! only the keys about identity and output paths are read; download settings
//! live in `mirrors.yaml`.

use serde::Deserialize;

use super::finding::{Code, Finding};

/// The subset of `catalog.yaml` this tool reads.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct CatalogConfig {
    pub owner: String,
    /// Git URL consumers put under `repo:`; used only in generated docs.
    pub repository_url: String,
    pub source_root: String,
    pub output: String,
    pub docs_output: String,
    pub notices_output: Option<String>,
    pub skill_catalog_output: Option<String>,
}

/// Texts that mark a value as still being the shipped placeholder.
const PLACEHOLDERS: [&str; 5] = ["<", "Your Company Name", "example.com", "your-org", "ACME"];

impl CatalogConfig {
    /// Findings for identity values that were never filled in. They leak into
    /// every generated file, so they are worth flagging early.
    pub fn placeholder_findings(&self) -> Vec<Finding> {
        [
            ("catalog.yaml", "owner", &self.owner),
            ("catalog.yaml", "repository_url", &self.repository_url),
        ]
        .into_iter()
        .filter(|(_, _, value)| PLACEHOLDERS.iter().any(|mark| value.contains(mark)))
        .map(|(file, key, value)| {
            Finding::warning(
                Code::PlaceholderConfigured,
                file,
                format!("`{key}` is still the shipped placeholder: {value:?}"),
            )
            .with_hint("edit catalog.yaml when the internal GitHub organization is known")
        })
        .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_yaml_reads_identity_and_output_paths() {
        let config: CatalogConfig = crate::infra::yaml::from_str(concat!(
            "owner: \"ACME\"\n",
            "repository_url: https://git.example.com/acme/git-hooks\n",
            "source_root: pre_commit_hooks\n",
            "output: .pre-commit-hooks.yaml\n",
            "docs_output: docs/HOOKS.md\n",
            "notices_output: THIRD_PARTY_NOTICES.md\n",
            "skill_catalog_output: skill/references/catalog.md\n",
            "github_mirror: https://mirror.example.com\n",
            "archive_url: \"{github_mirror}/{owner}/{repo}/archive/{ref}.zip\"\n",
            "github_api: \"\"\n",
        ))
        .expect("valid catalog.yaml");
        assert_eq!(config.source_root, "pre_commit_hooks");
        assert!(config.skill_catalog_output.is_some());
    }

    #[test]
    fn placeholders_are_flagged_one_per_field() {
        let config: CatalogConfig = crate::infra::yaml::from_str(concat!(
            "owner: \"<Your Company Name>\"\n",
            "repository_url: https://github.example.com/<your-org>/git-hooks\n",
            "source_root: pre_commit_hooks\n",
            "output: .pre-commit-hooks.yaml\n",
            "docs_output: docs/HOOKS.md\n",
        ))
        .expect("valid");
        let findings = config.placeholder_findings();
        assert_eq!(findings.len(), 2);
        assert!(
            findings
                .iter()
                .all(|f| f.code == Code::PlaceholderConfigured)
        );
    }
}
