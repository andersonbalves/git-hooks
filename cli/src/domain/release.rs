//! Standardized catalog commit grammar, CalVer (`vYYYY.MM.DD.N`), PR summaries,
//! release notes and `CHANGELOG.md` rendering.
//!
//! Pure functions only: formatting and parsing here match the independent
//! Python `catalog-commit-guard` hook line-for-line.

use std::fmt;

use chrono::{Datelike, NaiveDate};

use super::ids::{Category, HookId, RefName, Slug};

const CHANGELOG_HEADER: &str = "# Changelog\n\n\
All notable changes to this pre-commit hook catalog are documented in this file.\n";

/// A CalVer release tag: `vYYYY.MM.DD.N` with `N >= 1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CalVer {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub seq: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReleaseDomainError {
    #[error("{value:?} is not a valid CalVer tag: expected `vYYYY.MM.DD.N` with N >= 1")]
    InvalidCalVer { value: String },
    #[error(
        "detail/summary in catalog commit must be non-empty single-line text without `(` or `)`"
    )]
    InvalidDetail,
}

impl CalVer {
    pub fn new(date: NaiveDate, seq: u32) -> Result<Self, ReleaseDomainError> {
        if seq == 0 {
            return Err(ReleaseDomainError::InvalidCalVer {
                value: format!(
                    "v{:04}.{:02}.{:02}.0",
                    date.year(),
                    date.month(),
                    date.day()
                ),
            });
        }
        Ok(Self {
            year: date.year() as u16,
            month: date.month() as u8,
            day: date.day() as u8,
            seq,
        })
    }

    pub fn parse(value: &str) -> Result<Self, ReleaseDomainError> {
        let err = || ReleaseDomainError::InvalidCalVer {
            value: value.to_string(),
        };
        let rest = value.strip_prefix('v').ok_or_else(err)?;
        let parts: Vec<&str> = rest.split('.').collect();
        if parts.len() != 4
            || parts[0].len() != 4
            || parts[1].len() != 2
            || parts[2].len() != 2
            || parts[3].is_empty()
            || parts[3].starts_with('0')
        {
            return Err(err());
        }
        let year: u16 = parts[0].parse().map_err(|_| err())?;
        let month: u8 = parts[1].parse().map_err(|_| err())?;
        let day: u8 = parts[2].parse().map_err(|_| err())?;
        let seq: u32 = parts[3].parse().map_err(|_| err())?;
        let date = NaiveDate::from_ymd_opt(i32::from(year), u32::from(month), u32::from(day))
            .ok_or_else(err)?;
        Self::new(date, seq)
    }

    /// Computes the next `vYYYY.MM.DD.N` (`N >= 1`) for `date` given existing repository tags.
    pub fn next_for_date(date: NaiveDate, existing_tags: &[String]) -> Self {
        let year = date.year() as u16;
        let month = date.month() as u8;
        let day = date.day() as u8;
        let max_seq = existing_tags
            .iter()
            .filter_map(|tag| Self::parse(tag.trim()).ok())
            .filter(|ver| ver.year == year && ver.month == month && ver.day == day)
            .map(|ver| ver.seq)
            .max()
            .unwrap_or(0);
        Self {
            year,
            month,
            day,
            seq: max_seq + 1,
        }
    }

    /// `YYYY-MM-DD` representation used in `CHANGELOG.md` headings.
    pub fn date_iso(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

impl fmt::Display for CalVer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "v{:04}.{:02}.{:02}.{}",
            self.year, self.month, self.day, self.seq
        )
    }
}

/// Default work branch name (`feat/YYYYMMDD`) for a given date.
pub fn work_branch_name(date: NaiveDate) -> String {
    format!(
        "feat/{:04}{:02}{:02}",
        date.year(),
        date.month(),
        date.day()
    )
}

/// Whether `branch` is an active catalog work branch (`feat/*`).
pub fn is_work_branch(branch: &str) -> bool {
    branch
        .strip_prefix("feat/")
        .is_some_and(|suffix| !suffix.trim().is_empty())
}

/// Standardized commit subjects managed by `harness-tui` and validated by the Python guard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CatalogCommit {
    MirrorAdd {
        slug: Slug,
        reference: RefName,
    },
    MirrorBump {
        slug: Slug,
        from: RefName,
        to: RefName,
    },
    MirrorRemove {
        slug: Slug,
    },
    MirrorEnable {
        slug: Slug,
        reference: RefName,
    },
    MirrorDisable {
        slug: Slug,
    },
    MirrorConfigure {
        slug: Slug,
        detail: String,
    },
    OriginalsAdd {
        category: Category,
        hook: HookId,
    },
    OriginalsUpdate {
        category: Category,
        target: String,
    },
    OriginalsRemove {
        category: Category,
        hook: HookId,
    },
    OriginalsFix {
        category: Category,
        summary: String,
    },
    Release {
        version: CalVer,
    },
}

impl CatalogCommit {
    /// Renders the exact Conventional Commit subject line.
    pub fn subject(&self) -> String {
        match self {
            Self::MirrorAdd { slug, reference } => {
                format!("feat(mirror): add {slug}@{reference}")
            }
            Self::MirrorBump { slug, from, to } => {
                format!("feat(mirror): bump {slug} from {from} to {to}")
            }
            Self::MirrorRemove { slug } => format!("feat(mirror): remove {slug}"),
            Self::MirrorEnable { slug, reference } => {
                format!("feat(mirror): enable {slug}@{reference}")
            }
            Self::MirrorDisable { slug } => format!("feat(mirror): disable {slug}"),
            Self::MirrorConfigure { slug, detail } => {
                format!("fix(mirror): configure {slug} ({detail})")
            }
            Self::OriginalsAdd { category, hook } => {
                format!("feat(originals): add {hook} in {category}")
            }
            Self::OriginalsUpdate { category, target } => {
                format!("feat(originals): update {category}/{target}")
            }
            Self::OriginalsRemove { category, hook } => {
                format!("feat(originals): remove {hook} from {category}")
            }
            Self::OriginalsFix { category, summary } => {
                format!("fix(originals): {category} - {summary}")
            }
            Self::Release { version } => format!("chore(release): {version}"),
        }
    }

    /// Parses a single commit subject line back into a [`CatalogCommit`], if it matches.
    pub fn parse_subject(line: &str) -> Option<Self> {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("chore(release): ") {
            return CalVer::parse(rest)
                .ok()
                .map(|version| Self::Release { version });
        }
        if let Some(rest) = trimmed.strip_prefix("feat(mirror): ") {
            return parse_feat_mirror(rest);
        }
        if let Some(rest) = trimmed.strip_prefix("fix(mirror): configure ") {
            return parse_configure_mirror(rest);
        }
        if let Some(rest) = trimmed.strip_prefix("feat(originals): ") {
            return parse_feat_originals(rest);
        }
        if let Some(rest) = trimmed.strip_prefix("fix(originals): ") {
            return parse_fix_originals(rest);
        }
        None
    }
}

impl fmt::Display for CatalogCommit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.subject())
    }
}

fn parse_feat_mirror(rest: &str) -> Option<CatalogCommit> {
    if let Some(spec) = rest.strip_prefix("add ") {
        let (slug, reference) = spec.split_once('@')?;
        return Some(CatalogCommit::MirrorAdd {
            slug: Slug::parse(slug).ok()?,
            reference: RefName::parse(reference).ok()?,
        });
    }
    if let Some(spec) = rest.strip_prefix("bump ") {
        let (slug, tail) = spec.split_once(" from ")?;
        let (from, to) = tail.split_once(" to ")?;
        return Some(CatalogCommit::MirrorBump {
            slug: Slug::parse(slug).ok()?,
            from: RefName::parse(from).ok()?,
            to: RefName::parse(to).ok()?,
        });
    }
    if let Some(slug) = rest.strip_prefix("remove ") {
        return Some(CatalogCommit::MirrorRemove {
            slug: Slug::parse(slug).ok()?,
        });
    }
    if let Some(spec) = rest.strip_prefix("enable ") {
        let (slug, reference) = spec.split_once('@')?;
        return Some(CatalogCommit::MirrorEnable {
            slug: Slug::parse(slug).ok()?,
            reference: RefName::parse(reference).ok()?,
        });
    }
    if let Some(slug) = rest.strip_prefix("disable ") {
        return Some(CatalogCommit::MirrorDisable {
            slug: Slug::parse(slug).ok()?,
        });
    }
    None
}

fn parse_configure_mirror(rest: &str) -> Option<CatalogCommit> {
    let (slug, paren) = rest.split_once(" (")?;
    let detail = paren.strip_suffix(')')?;
    if detail.is_empty() || detail.contains('(') || detail.contains(')') {
        return None;
    }
    Some(CatalogCommit::MirrorConfigure {
        slug: Slug::parse(slug).ok()?,
        detail: detail.to_string(),
    })
}

fn parse_feat_originals(rest: &str) -> Option<CatalogCommit> {
    if let Some(spec) = rest.strip_prefix("add ") {
        let (hook, category) = spec.split_once(" in ")?;
        return Some(CatalogCommit::OriginalsAdd {
            category: Category::parse(category).ok()?,
            hook: HookId::parse(hook).ok()?,
        });
    }
    if let Some(spec) = rest.strip_prefix("update ") {
        let (category, target) = spec.split_once('/')?;
        if target.is_empty() || target.chars().any(char::is_whitespace) {
            return None;
        }
        return Some(CatalogCommit::OriginalsUpdate {
            category: Category::parse(category).ok()?,
            target: target.to_string(),
        });
    }
    if let Some(spec) = rest.strip_prefix("remove ") {
        let (hook, category) = spec.split_once(" from ")?;
        return Some(CatalogCommit::OriginalsRemove {
            category: Category::parse(category).ok()?,
            hook: HookId::parse(hook).ok()?,
        });
    }
    None
}

fn parse_fix_originals(rest: &str) -> Option<CatalogCommit> {
    let (category, summary) = rest.split_once(" - ")?;
    let summary = summary.trim();
    if summary.is_empty() {
        return None;
    }
    Some(CatalogCommit::OriginalsFix {
        category: Category::parse(category).ok()?,
        summary: summary.to_string(),
    })
}

/// Categorized entries extracted from a range of branch/PR commit subjects.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CategorizedNotes {
    pub mirrors_added: Vec<String>,
    pub mirrors_updated: Vec<String>,
    pub mirrors_removed: Vec<String>,
    pub mirrors_configured: Vec<String>,
    pub originals: Vec<String>,
    pub other: Vec<String>,
}

impl CategorizedNotes {
    pub fn from_subjects(subjects: &[String]) -> Self {
        let mut notes = Self::default();
        for raw in subjects {
            let line = raw.trim();
            if line.is_empty() || line.starts_with("Merge ") {
                continue;
            }
            match CatalogCommit::parse_subject(line) {
                Some(CatalogCommit::Release { .. }) => {}
                Some(CatalogCommit::MirrorAdd { slug, reference }) => {
                    notes
                        .mirrors_added
                        .push(format!("- **{slug}** added at `{reference}`"));
                }
                Some(CatalogCommit::MirrorEnable { slug, reference }) => {
                    notes
                        .mirrors_added
                        .push(format!("- **{slug}** enabled at `{reference}`"));
                }
                Some(CatalogCommit::MirrorBump { slug, from, to }) => {
                    notes
                        .mirrors_updated
                        .push(format!("- **{slug}**: `{from}` -> `{to}`"));
                }
                Some(CatalogCommit::MirrorRemove { slug }) => {
                    notes
                        .mirrors_removed
                        .push(format!("- **{slug}** (removed)"));
                }
                Some(CatalogCommit::MirrorDisable { slug }) => {
                    notes
                        .mirrors_removed
                        .push(format!("- **{slug}** (disabled)"));
                }
                Some(CatalogCommit::MirrorConfigure { slug, detail }) => {
                    notes
                        .mirrors_configured
                        .push(format!("- **{slug}**: {detail}"));
                }
                Some(CatalogCommit::OriginalsAdd { category, hook }) => {
                    notes
                        .originals
                        .push(format!("- **{category}**: added `{hook}`"));
                }
                Some(CatalogCommit::OriginalsUpdate { category, target }) => {
                    notes
                        .originals
                        .push(format!("- **{category}**: updated `{target}`"));
                }
                Some(CatalogCommit::OriginalsRemove { category, hook }) => {
                    notes
                        .originals
                        .push(format!("- **{category}**: removed `{hook}`"));
                }
                Some(CatalogCommit::OriginalsFix { category, summary }) => {
                    notes.originals.push(format!("- **{category}**: {summary}"));
                }
                None => {
                    notes.other.push(format!("- {line}"));
                }
            }
        }
        notes
    }

    pub fn is_empty(&self) -> bool {
        self.mirrors_added.is_empty()
            && self.mirrors_updated.is_empty()
            && self.mirrors_removed.is_empty()
            && self.mirrors_configured.is_empty()
            && self.originals.is_empty()
            && self.other.is_empty()
    }

    /// Markdown sections (`### Heading\n- ...`) shared by PR descriptions, `CHANGELOG.md` and
    /// GitHub Release Notes.
    pub fn render_sections(&self) -> String {
        let mut blocks: Vec<String> = Vec::new();
        push_section(
            &mut blocks,
            "Mirrors — Added & Enabled",
            &self.mirrors_added,
        );
        push_section(&mut blocks, "Mirrors — Updated", &self.mirrors_updated);
        push_section(
            &mut blocks,
            "Mirrors — Removed & Disabled",
            &self.mirrors_removed,
        );
        push_section(
            &mut blocks,
            "Mirrors — Configuration",
            &self.mirrors_configured,
        );
        push_section(&mut blocks, "Originals", &self.originals);
        push_section(&mut blocks, "Tooling & Maintenance", &self.other);

        if blocks.is_empty() {
            "- No catalog changes recorded.".to_string()
        } else {
            blocks.join("\n\n")
        }
    }
}

fn push_section(blocks: &mut Vec<String>, title: &str, items: &[String]) {
    if !items.is_empty() {
        blocks.push(format!("### {title}\n\n{}", items.join("\n")));
    }
}

/// Standardized Pull Request title for a `Finalize branch` operation.
pub fn pr_title(branch: &str) -> String {
    format!("chore(catalog): updates from {branch}")
}

/// Standardized Pull Request markdown body summarizing all commits on `branch`.
pub fn render_pr_body(branch: &str, commit_subjects: &[String]) -> String {
    let notes = CategorizedNotes::from_subjects(commit_subjects);
    let meaningful_count = commit_subjects
        .iter()
        .filter(|s| {
            let trimmed = s.trim();
            !trimmed.is_empty()
                && !trimmed.starts_with("Merge ")
                && !matches!(
                    CatalogCommit::parse_subject(trimmed),
                    Some(CatalogCommit::Release { .. })
                )
        })
        .count();

    format!(
        "## Summary\n\n\
         Automated catalog batch from `{branch}` ({meaningful_count} commit{}).\n\n\
         {}\n",
        if meaningful_count == 1 { "" } else { "s" },
        notes.render_sections()
    )
}

/// Standardized Merge Commit subject for `gh pr merge --merge`.
pub fn merge_commit_subject(version: &CalVer, pr_number: u64) -> String {
    format!("chore(release): {version} (#{pr_number})")
}

/// Reads back [`merge_commit_subject`].
pub fn parse_merge_commit_subject(subject: &str) -> Option<(CalVer, u64)> {
    let (version, number) = subject
        .trim()
        .strip_prefix("chore(release): ")?
        .strip_suffix(')')?
        .split_once(" (#")?;
    Some((CalVer::parse(version).ok()?, number.parse().ok()?))
}

/// Markdown body passed to `gh release create`.
pub fn render_release_notes(version: &CalVer, commit_subjects: &[String]) -> String {
    let notes = CategorizedNotes::from_subjects(commit_subjects);
    format!(
        "## {version} ({})\n\n{}\n",
        version.date_iso(),
        notes.render_sections()
    )
}

/// Renders a single `## [vYYYY.MM.DD.N] - YYYY-MM-DD` section for `CHANGELOG.md`.
pub fn render_changelog_section(version: &CalVer, commit_subjects: &[String]) -> String {
    let notes = CategorizedNotes::from_subjects(commit_subjects);
    format!(
        "## [{version}] - {}\n\n{}",
        version.date_iso(),
        notes.render_sections()
    )
}

/// Prepends (or initializes) `CHANGELOG.md` with `version`'s section idempotently.
pub fn prepend_changelog(
    existing: Option<&str>,
    version: &CalVer,
    commit_subjects: &[String],
) -> String {
    let section = render_changelog_section(version, commit_subjects);
    let Some(raw) = existing.filter(|text| !text.trim().is_empty()) else {
        return format!("{CHANGELOG_HEADER}\n{section}\n");
    };

    let marker = format!("## [{version}]");
    let stripped = remove_existing_section(raw, &marker);

    if let Some(idx) = stripped.find("\n## [") {
        let prefix = stripped[..idx].trim_end();
        let rest = stripped[idx + 1..].trim_start();
        format!("{prefix}\n\n{section}\n\n{rest}\n")
    } else if stripped.starts_with("## [") {
        format!("{CHANGELOG_HEADER}\n{section}\n\n{}\n", stripped.trim())
    } else {
        format!("{}\n\n{section}\n", stripped.trim_end())
    }
}

fn remove_existing_section(markdown: &str, marker: &str) -> String {
    let mut kept: Vec<&str> = Vec::new();
    let mut skipping = false;
    for line in markdown.lines() {
        if line.starts_with("## [") {
            skipping = line.starts_with(marker);
        }
        if !skipping {
            kept.push(line);
        }
    }
    kept.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calver_parses_and_rejects_invalid_tags() {
        let parsed = CalVer::parse("v2026.12.02.1").expect("valid calver");
        assert_eq!(parsed.to_string(), "v2026.12.02.1");
        assert_eq!(parsed.date_iso(), "2026-12-02");

        for bad in [
            "2026.12.02.1",
            "v2026.12.2.1",
            "v2026.2.02.1",
            "v2026.12.02.0",
            "v2026.12.02.01",
            "v2026.02.30.1",
            "v2026.12.02",
            "v1.2.3",
        ] {
            assert!(CalVer::parse(bad).is_err(), "{bad:?} should fail");
        }
    }

    #[test]
    fn calver_next_for_date_starts_at_one_and_increments_same_day_only() {
        let dec2 = NaiveDate::from_ymd_opt(2026, 12, 2).unwrap();
        assert_eq!(
            CalVer::next_for_date(dec2, &[]).to_string(),
            "v2026.12.02.1"
        );

        let tags = vec![
            "v2026.12.01.4".to_string(),
            "v2026.12.02.1".to_string(),
            "v2026.12.02.2".to_string(),
            "unrelated-tag".to_string(),
        ];
        assert_eq!(
            CalVer::next_for_date(dec2, &tags).to_string(),
            "v2026.12.02.3"
        );
    }

    #[test]
    fn work_branch_helpers_follow_feat_convention() {
        let dec2 = NaiveDate::from_ymd_opt(2026, 12, 2).unwrap();
        assert_eq!(work_branch_name(dec2), "feat/20261202");
        assert!(is_work_branch("feat/20261202"));
        assert!(is_work_branch("feat/custom"));
        assert!(!is_work_branch("feat/"));
        assert!(!is_work_branch("main"));
    }

    #[test]
    fn every_catalog_commit_round_trips_through_subject() {
        let slug = Slug::parse("astral-sh/ruff-pre-commit").unwrap();
        let cat = Category::parse("commons").unwrap();
        let hook = HookId::parse("diff-coverage").unwrap();
        let v1 = RefName::parse("v0.17.6").unwrap();
        let v2 = RefName::parse("v0.18.0").unwrap();
        let ver = CalVer::parse("v2026.12.02.1").unwrap();

        let cases = vec![
            CatalogCommit::MirrorAdd {
                slug: slug.clone(),
                reference: v2.clone(),
            },
            CatalogCommit::MirrorBump {
                slug: slug.clone(),
                from: v1,
                to: v2.clone(),
            },
            CatalogCommit::MirrorRemove { slug: slug.clone() },
            CatalogCommit::MirrorEnable {
                slug: slug.clone(),
                reference: v2,
            },
            CatalogCommit::MirrorDisable { slug: slug.clone() },
            CatalogCommit::MirrorConfigure {
                slug,
                detail: "pins".to_string(),
            },
            CatalogCommit::OriginalsAdd {
                category: cat.clone(),
                hook: hook.clone(),
            },
            CatalogCommit::OriginalsUpdate {
                category: cat.clone(),
                target: "diff-coverage".to_string(),
            },
            CatalogCommit::OriginalsRemove {
                category: cat.clone(),
                hook,
            },
            CatalogCommit::OriginalsFix {
                category: cat,
                summary: "handle empty diff range".to_string(),
            },
            CatalogCommit::Release { version: ver },
        ];

        for commit in cases {
            let text = commit.subject();
            let parsed = CatalogCommit::parse_subject(&text)
                .unwrap_or_else(|| panic!("failed to parse {text:?}"));
            assert_eq!(parsed, commit);
        }
    }

    #[test]
    fn merge_subject_round_trips_and_changelog_rewrite_is_byte_stable() {
        let version = CalVer::parse("v2026.12.02.2").unwrap();
        assert_eq!(
            parse_merge_commit_subject(&merge_commit_subject(&version, 30)),
            Some((version, 30))
        );
        assert_eq!(
            parse_merge_commit_subject("chore(release): v2026.12.02.2"),
            None
        );

        let subjects = vec!["feat(mirror): remove a/b".to_string()];
        let older = CalVer::parse("v2026.12.02.1").unwrap();
        let first = prepend_changelog(None, &older, &subjects);
        assert_eq!(prepend_changelog(Some(&first), &older, &subjects), first);
        let second = prepend_changelog(Some(&first), &version, &subjects);
        assert_eq!(
            prepend_changelog(Some(&second), &version, &subjects),
            second
        );
    }

    #[test]
    fn pr_body_and_changelog_group_commits_and_skip_release_commits() {
        let subjects = vec![
            "feat(mirror): bump astral-sh/ruff-pre-commit from v0.17.6 to v0.18.0".to_string(),
            "feat(mirror): add gitleaks/gitleaks@v8.30.1".to_string(),
            "feat(mirror): remove old-org/old-repo".to_string(),
            "fix(mirror): configure biomejs/pre-commit (pins)".to_string(),
            "fix(originals): commons - handle empty diff range".to_string(),
            "feat(cli): polish footer spacing".to_string(),
            "chore(release): v2026.12.02.1".to_string(),
        ];

        let pr = render_pr_body("feat/20261202", &subjects);
        assert!(pr.contains("6 commits"));
        assert!(pr.contains("### Mirrors — Added & Enabled"));
        assert!(pr.contains("### Mirrors — Updated"));
        assert!(pr.contains("- **astral-sh/ruff-pre-commit**: `v0.17.6` -> `v0.18.0`"));
        assert!(pr.contains("### Originals"));
        assert!(pr.contains("### Tooling & Maintenance"));
        assert!(!pr.contains("v2026.12.02.1"));

        let v1 = CalVer::parse("v2026.12.02.1").unwrap();
        let initial = prepend_changelog(None, &v1, &subjects);
        assert!(initial.starts_with("# Changelog\n"));
        assert!(initial.contains("## [v2026.12.02.1] - 2026-12-02"));

        let v2 = CalVer::parse("v2026.12.02.2").unwrap();
        let second = prepend_changelog(
            Some(&initial),
            &v2,
            &["feat(mirror): disable gitleaks/gitleaks".to_string()],
        );
        let idx_v2 = second.find("## [v2026.12.02.2]").expect("v2 present");
        let idx_v1 = second.find("## [v2026.12.02.1]").expect("v1 preserved");
        assert!(
            idx_v2 < idx_v1,
            "newer release must appear above older release"
        );

        // Re-rendering the same version replaces it idempotently instead of duplicating.
        let replaced = prepend_changelog(
            Some(&second),
            &v2,
            &["feat(mirror): remove gitleaks/gitleaks".to_string()],
        );
        assert_eq!(replaced.matches("## [v2026.12.02.2]").count(), 1);
        assert!(replaced.contains("(removed)"));
    }
}
