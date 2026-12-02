//! The assembled catalog: manifest entries, their locks and the hook files on
//! disk, with any structural drift between the three turned into findings.
//!
//! Assembly is pure. Callers read the files into [`LoadedSource`] and
//! [`LoadedLock`] values and hand them to [`Catalog::assemble`], which applies
//! the layout rules and returns the value every use case works from.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use super::config::CatalogConfig;
use super::finding::{Code, Finding};
use super::hook::Hook;
use super::ids::Slug;
use super::license::NOASSERTION;
use super::lock::LockFile;
use super::manifest::{MirrorEntry, MirrorsFile};

/// Name of the hand-maintained mirror catalog at the repository root.
pub const MANIFEST_FILE: &str = "mirrors.yaml";
/// Name of the repository's identity and output configuration.
pub const CONFIG_FILE: &str = "catalog.yaml";
/// Name of the hooks file inside every source directory.
pub const HOOKS_FILE: &str = ".pre-commit-hooks.yaml";
/// Name of the lock file inside every mirror directory.
pub const LOCK_FILE: &str = "sync.lock.yaml";
/// Directory name for hooks authored in this repository.
pub const ORIGINALS: &str = "originals";

/// What a hooks file on disk belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceKind {
    Original,
    Mirror(Slug),
    /// A path that matches no known layout; `error` says why.
    Unknown,
}

/// One `.pre-commit-hooks.yaml`, verbatim and parsed.
#[derive(Debug, Clone, PartialEq)]
pub struct Source {
    /// Directory holding the file, relative to the root, `/`-separated.
    pub rel: String,
    pub category: String,
    pub kind: SourceKind,
    /// The file exactly as stored. The generated manifest splices this text.
    pub text: String,
    pub hooks: Vec<Hook>,
    /// Why the file cannot be used; `hooks` is empty when this is set.
    pub error: Option<String>,
}

impl Source {
    pub fn hooks_file(&self) -> String {
        format!("{}/{HOOKS_FILE}", self.rel)
    }

    /// `originals` or the mirror's slug.
    pub fn name(&self) -> &str {
        match &self.kind {
            SourceKind::Original => ORIGINALS,
            SourceKind::Mirror(slug) => slug.as_str(),
            SourceKind::Unknown => "",
        }
    }

    pub fn slug(&self) -> Option<&Slug> {
        match &self.kind {
            SourceKind::Mirror(slug) => Some(slug),
            SourceKind::Original | SourceKind::Unknown => None,
        }
    }
}

/// One manifest entry together with what is known about it on disk.
#[derive(Debug, Clone, PartialEq)]
pub struct Mirror {
    pub slug: Slug,
    pub entry: MirrorEntry,
    /// The manifest's effective ref: the entry's own, or the default.
    pub reference: String,
    pub lock: Option<LockFile>,
    /// Mirror directory relative to the root, `/`-separated.
    pub dir: String,
    /// Index into [`Catalog::sources`]; `None` when no hooks file was found.
    pub source: Option<usize>,
}

impl Mirror {
    pub fn lock_file(&self) -> String {
        format!("{}/{LOCK_FILE}", self.dir)
    }

    /// The license the catalog exports for this mirror: the manifest's
    /// override when set, else the one detected at sync time.
    pub fn effective_license(&self) -> Option<String> {
        self.entry
            .license
            .clone()
            .or_else(|| self.lock.as_ref().and_then(|lock| lock.license.clone()))
    }
}

/// Everything the use cases need, assembled once per operation.
#[derive(Debug, Clone, PartialEq)]
pub struct Catalog {
    pub config: CatalogConfig,
    pub manifest: MirrorsFile,
    /// Every hooks file, sorted by path. This is the order of the generated
    /// manifest and docs, as it was for the Python tool.
    pub sources: Vec<Source>,
    /// Every manifest entry, in manifest order.
    pub mirrors: Vec<Mirror>,
    /// Structural drift found while assembling.
    pub findings: Vec<Finding>,
}

impl Catalog {
    /// Applies the layout rules. Nothing here fails: a catalog that cannot be
    /// used is returned with the reasons in `findings`.
    pub fn assemble(
        config: CatalogConfig,
        manifest: MirrorsFile,
        sources: Vec<LoadedSource>,
        locks: Vec<LoadedLock>,
    ) -> Self {
        let mut findings = Vec::new();
        let sources = assemble_sources(sources, &config.source_root, &mut findings);
        let by_slug: HashMap<&Slug, usize> = sources
            .iter()
            .enumerate()
            .filter_map(|(index, source)| Some((source.slug()?, index)))
            .collect();
        let locks: HashMap<Slug, Result<Option<LockFile>, String>> = locks
            .into_iter()
            .map(|lock| (lock.slug, lock.result))
            .collect();

        let mut invalid_locks = HashSet::new();
        let mirrors: Vec<Mirror> = manifest
            .mirrors
            .iter()
            .map(|(slug, entry)| Mirror {
                slug: slug.clone(),
                entry: entry.clone(),
                reference: manifest.effective_ref(slug).to_string(),
                lock: match locks.get(slug) {
                    Some(Ok(lock)) => lock.clone(),
                    Some(Err(problem)) => {
                        invalid_locks.insert(slug.clone());
                        findings.push(
                            Finding::error(
                                Code::LockInvalid,
                                slug.clone(),
                                format!("{LOCK_FILE} is invalid: {problem}"),
                            )
                            .with_hint(format!("run `harness-tui sync {slug}` to rewrite it")),
                        );
                        None
                    }
                    None => None,
                },
                dir: posix(&entry.relative_dir(slug, &config.source_root)),
                source: by_slug.get(slug).copied(),
            })
            .collect();

        let mut catalog = Self {
            config,
            manifest,
            sources,
            mirrors,
            findings,
        };
        catalog.check_layout(&invalid_locks);
        catalog
    }

    fn check_layout(&mut self, invalid_locks: &HashSet<Slug>) {
        let declared: HashSet<&Slug> = self.mirrors.iter().map(|m| &m.slug).collect();
        let mut findings = std::mem::take(&mut self.findings);

        for source in &self.sources {
            if let Some(problem) = &source.error {
                findings.push(
                    Finding::error(Code::HooksFileInvalid, source.rel.clone(), problem.clone())
                        .with_hint(format!("fix or remove {}", source.hooks_file())),
                );
            }
            if let Some(slug) = source.slug()
                && !declared.contains(slug)
            {
                findings.push(
                    Finding::error(
                        Code::OrphanMirrorDirectory,
                        slug.clone(),
                        format!("{} is not declared in mirrors.yaml", source.hooks_file()),
                    )
                    .with_hint(format!(
                        "add an entry for `{slug}` under `mirrors:` or delete the directory"
                    )),
                );
            }
        }

        for mirror in &self.mirrors {
            let slug = &mirror.slug;
            if !mirror.entry.enabled {
                if mirror.source.is_some() || mirror.lock.is_some() {
                    findings.push(
                        Finding::error(
                            Code::ManifestInvalid,
                            slug.clone(),
                            format!(
                                "mirror is disabled in mirrors.yaml but its local files are still under {}",
                                mirror.dir
                            ),
                        )
                        .with_hint(format!(
                            "delete {}/ or re-enable `{slug}`",
                            mirror.dir
                        )),
                    );
                }
                continue;
            }
            match mirror.source.map(|index| &self.sources[index]) {
                Some(source) if source.rel != mirror.dir => findings.push(
                    Finding::error(
                        Code::ManifestInvalid,
                        slug.clone(),
                        format!(
                            "declared in category `{}` but its files are at {}",
                            mirror.entry.category, source.rel
                        ),
                    )
                    .with_hint("move the directory or change `category`"),
                ),
                None => findings.push(
                    Finding::error(
                        Code::MirrorMissingHooksFile,
                        slug.clone(),
                        format!("no {HOOKS_FILE} under {}", mirror.dir),
                    )
                    .with_hint(format!("run `harness-tui sync {slug}`")),
                ),
                Some(_) => {}
            }

            let Some(lock) = &mirror.lock else {
                if !invalid_locks.contains(slug) {
                    findings.push(
                        Finding::error(
                            Code::LockMissing,
                            slug.clone(),
                            format!("{} does not exist", mirror.lock_file()),
                        )
                        .with_hint(format!("run `harness-tui sync {slug}`")),
                    );
                }
                continue;
            };
            if lock.reference.as_str() != mirror.reference {
                findings.push(
                    Finding::error(
                        Code::LockStale,
                        slug.clone(),
                        format!(
                            "lock was synced at `{}` but mirrors.yaml says `{}`",
                            lock.reference, mirror.reference
                        ),
                    )
                    .with_hint(format!("run `harness-tui sync {slug}`")),
                );
            }
            if lock.commit.is_none() {
                findings.push(
                    Finding::error(
                        Code::LockCommitMissing,
                        slug.clone(),
                        "lock records no commit SHA",
                    )
                    .with_hint(format!("run `harness-tui sync {slug}`")),
                );
            }
            if lock.branch.is_none() {
                findings.push(Finding::warning(
                    Code::LockBranchMissing,
                    slug.clone(),
                    "lock records no upstream default branch",
                ));
            }
            if lock.license_files().next().is_none() {
                findings.push(
                    Finding::error(
                        Code::LicenseFileMissing,
                        slug.clone(),
                        "no license file mirrored",
                    )
                    .with_hint(
                        "upstream files may only be copied under a permissive license; \
                             author an equivalent hook in originals/ instead",
                    ),
                );
            }
            if mirror.entry.license.is_none() && lock.license.as_deref() == Some(NOASSERTION) {
                findings.push(
                    Finding::error(
                        Code::LicenseUnidentified,
                        slug.clone(),
                        "the mirrored license files match no known license",
                    )
                    .with_hint(format!("set `license` under `{slug}` in mirrors.yaml")),
                );
            }
        }

        self.findings = findings;
    }

    pub fn mirror(&self, slug: &Slug) -> Option<&Mirror> {
        self.mirrors.iter().find(|mirror| mirror.slug == *slug)
    }

    pub fn source(&self, mirror: &Mirror) -> Option<&Source> {
        mirror.source.map(|index| &self.sources[index])
    }

    /// The mirrors command-line selectors resolve to. A selector is a slug or
    /// a repository name; a name shared by two slugs is ambiguous.
    pub fn select(&self, selectors: &[String]) -> Result<Vec<&Mirror>, SelectionError> {
        if selectors.is_empty() {
            return Ok(self.mirrors.iter().collect());
        }
        selectors
            .iter()
            .map(|selector| {
                let matches: Vec<&Mirror> = self
                    .mirrors
                    .iter()
                    .filter(|mirror| mirror.slug.matches_selector(selector))
                    .collect();
                match matches.as_slice() {
                    [mirror] => Ok(*mirror),
                    [] => Err(SelectionError::NotFound(selector.clone())),
                    _ => Err(SelectionError::Ambiguous {
                        selector: selector.clone(),
                        candidates: matches
                            .iter()
                            .map(|mirror| mirror.slug.to_string())
                            .collect::<Vec<_>>()
                            .join(", "),
                    }),
                }
            })
            .collect()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SelectionError {
    #[error("`{0}` is not a mirror in mirrors.yaml")]
    NotFound(String),
    #[error("`{selector}` matches more than one mirror: {candidates}")]
    Ambiguous {
        selector: String,
        candidates: String,
    },
}

/// A hooks file as read from disk, before any rule is applied.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedSource {
    /// Directory holding the file, relative to the root, `/`-separated.
    pub rel: String,
    /// The file text with its parsed hooks, or why neither is available.
    pub content: Result<(String, Vec<Hook>), String>,
}

/// A mirror's lock as read from disk: missing, invalid, or parsed.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedLock {
    pub slug: Slug,
    pub result: Result<Option<LockFile>, String>,
}

fn assemble_sources(
    loaded: Vec<LoadedSource>,
    source_root: &str,
    findings: &mut Vec<Finding>,
) -> Vec<Source> {
    let mut sources: Vec<Source> = loaded
        .into_iter()
        .map(|loaded| classify(loaded, source_root, findings))
        .collect();
    sources.sort_by(|a, b| a.rel.cmp(&b.rel));
    sources
}

/// Turns a loaded file into a [`Source`], deciding from its path whether it is
/// an original or a mirror.
fn classify(loaded: LoadedSource, source_root: &str, findings: &mut Vec<Finding>) -> Source {
    let LoadedSource { rel, content } = loaded;
    let under_root = rel
        .strip_prefix(source_root)
        .and_then(|rest| rest.strip_prefix('/'))
        .unwrap_or(&rel);
    let parts: Vec<&str> = under_root.split('/').collect();
    let category = |parts: &[&str]| parts.first().copied().unwrap_or_default().to_string();

    let (category, kind) = match parts.as_slice() {
        [category, owner, repo] => match Slug::parse(format!("{owner}/{repo}")) {
            Ok(slug) => (category.to_string(), SourceKind::Mirror(slug)),
            Err(error) => {
                findings.push(Finding::error(
                    Code::HooksFileInvalid,
                    rel.clone(),
                    error.to_string(),
                ));
                (category.to_string(), SourceKind::Unknown)
            }
        },
        [category, ORIGINALS] => (category.to_string(), SourceKind::Original),
        _ => {
            findings.push(Finding::error(
                Code::HooksFileInvalid,
                rel.clone(),
                format!(
                    "expected under <category>/{ORIGINALS}/ or <category>/<org>/<repo>/, found {rel}"
                ),
            ));
            (category(&parts), SourceKind::Unknown)
        }
    };
    let (text, hooks, error) = match content {
        Ok((text, hooks)) => (text, hooks, None),
        Err(problem) => (String::new(), Vec::new(), Some(problem)),
    };
    Source {
        rel,
        category,
        kind,
        text,
        hooks,
        error,
    }
}

/// A path rendered with `/` separators on every platform.
pub fn posix(path: &Path) -> String {
    path.components()
        .map(|component| component.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::ids::{RefName, Sha};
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

    fn manifest(text: &str) -> MirrorsFile {
        crate::infra::yaml::parse_manifest(text).expect("manifest")
    }

    fn loaded(rel: &str, hook: &str) -> LoadedSource {
        LoadedSource {
            rel: rel.to_string(),
            content: Ok((
                hook.to_string(),
                crate::infra::yaml::parse_hooks(hook).expect("hooks"),
            )),
        }
    }

    fn slug(text: &str) -> Slug {
        Slug::parse(text).expect("slug")
    }

    fn lock(owner: &str, reference: &str) -> LoadedLock {
        LoadedLock {
            slug: slug(&format!("{owner}/tool")),
            result: Ok(Some(LockFile {
                reference: RefName::parse(reference).expect("ref"),
                commit: Some(Sha::parse("9026c9127e153371d7a78dfcb0c45ae2046a3d10").expect("sha")),
                synced: None,
                branch: Some("main".into()),
                license: Some("MIT".into()),
                files: indexmap! {"LICENSE".to_string() => "abc".to_string()}
                    .into_iter()
                    .collect(),
            })),
        }
    }

    /// Codes as a multiset: the order findings are discovered in is not a contract.
    fn codes(catalog: &Catalog) -> Vec<Code> {
        let mut codes: Vec<Code> = catalog.findings.iter().map(|f| f.code).collect();
        codes.sort_by_key(|code| format!("{code:?}"));
        codes
    }

    #[test]
    fn sources_are_sorted_by_path_like_the_python_tool() {
        let catalog = Catalog::assemble(
            config(),
            manifest("mirrors:\n  org/tool:\n    category: python\n    ref: v1.0.0\n"),
            vec![
                loaded("pre_commit_hooks/python/org/tool", "- id: a\n"),
                loaded("pre_commit_hooks/python/originals", "- id: b\n"),
                loaded("pre_commit_hooks/commons/originals", "- id: c\n"),
            ],
            vec![lock("org", "v1.0.0")],
        );
        let names: Vec<&str> = catalog.sources.iter().map(Source::name).collect();
        assert_eq!(
            names,
            ["originals", "org/tool", "originals"],
            "by path, as strings"
        );
        assert_eq!(catalog.sources[0].category, "commons");
        assert_eq!(
            catalog.sources[0].hooks_file(),
            "pre_commit_hooks/commons/originals/.pre-commit-hooks.yaml"
        );
        assert!(catalog.findings.is_empty(), "{:?}", catalog.findings);
    }

    #[test]
    fn a_mirror_without_its_hooks_file_or_lock_is_reported() {
        let catalog = Catalog::assemble(
            config(),
            manifest("mirrors:\n  org/tool:\n    category: python\n"),
            vec![],
            vec![],
        );
        assert_eq!(
            codes(&catalog),
            [Code::LockMissing, Code::MirrorMissingHooksFile]
        );
    }

    #[test]
    fn an_invalid_lock_is_reported_once() {
        let catalog = Catalog::assemble(
            config(),
            manifest("mirrors:\n  org/tool:\n    category: python\n"),
            vec![],
            vec![LoadedLock {
                slug: slug("org/tool"),
                result: Err("commit: not a sha".into()),
            }],
        );
        assert_eq!(
            codes(&catalog),
            [Code::LockInvalid, Code::MirrorMissingHooksFile]
        );
    }

    #[test]
    fn a_stale_lock_is_an_error() {
        let catalog = Catalog::assemble(
            config(),
            manifest("mirrors:\n  org/tool:\n    category: python\n    ref: v2.0.0\n"),
            vec![loaded("pre_commit_hooks/python/org/tool", "- id: a\n")],
            vec![lock("org", "v1.0.0")],
        );
        assert_eq!(codes(&catalog), [Code::LockStale]);
    }

    #[test]
    fn a_mirror_filed_under_another_category_is_reported() {
        let catalog = Catalog::assemble(
            config(),
            manifest("mirrors:\n  org/tool:\n    category: python\n"),
            vec![loaded("pre_commit_hooks/rust/org/tool", "- id: a\n")],
            vec![],
        );
        assert_eq!(codes(&catalog), [Code::LockMissing, Code::ManifestInvalid]);
    }

    #[test]
    fn hooks_that_are_not_declared_are_orphans() {
        let catalog = Catalog::assemble(
            config(),
            manifest("mirrors: {}"),
            vec![loaded("pre_commit_hooks/python/org/other", "- id: a\n")],
            vec![],
        );
        assert_eq!(codes(&catalog), [Code::OrphanMirrorDirectory]);
    }

    #[test]
    fn mirrors_select_by_slug_or_unique_repo_name() {
        let catalog = Catalog::assemble(
            config(),
            manifest(concat!(
                "mirrors:\n",
                "  astral-sh/ruff-pre-commit:\n",
                "    category: python\n",
                "  pre-commit/pre-commit-hooks:\n",
                "    category: commons\n",
            )),
            vec![],
            vec![],
        );
        assert_eq!(catalog.select(&[]).expect("all").len(), 2);
        let one = catalog
            .select(&["ruff-pre-commit".to_string()])
            .expect("unique suffix");
        assert_eq!(one[0].slug.as_str(), "astral-sh/ruff-pre-commit");
        assert!(matches!(
            catalog.select(&["pre-commit".to_string()]),
            Err(SelectionError::NotFound(_))
        ));
    }

    #[test]
    fn effective_license_prefers_the_manifest_over_the_detected_one() {
        let catalog = Catalog::assemble(
            config(),
            manifest("mirrors:\n  org/tool:\n    category: python\n    license: MIT\n"),
            vec![],
            vec![lock("org", "main")],
        );
        let mirror = &catalog.mirrors[0];
        assert_eq!(mirror.effective_license().as_deref(), Some("MIT"));
        assert_eq!(
            mirror.lock_file(),
            "pre_commit_hooks/python/org/tool/sync.lock.yaml"
        );
    }

    #[test]
    fn odd_paths_become_findings_not_panics() {
        let catalog = Catalog::assemble(
            config(),
            manifest("mirrors:\n  org/tool:\n    category: python\n"),
            vec![
                loaded(
                    "pre_commit_hooks/deep/a/b/c/.pre-commit-hooks.yaml",
                    "- id: a\n",
                ),
                loaded(
                    "pre_commit_hooks/python/org/bad dir/.pre-commit-hooks.yaml",
                    "- id: b\n",
                ),
            ],
            vec![],
        );
        assert_eq!(catalog.sources.len(), 2);
        assert!(
            catalog
                .sources
                .iter()
                .all(|s| s.kind == SourceKind::Unknown)
        );
        assert_eq!(
            catalog
                .findings
                .iter()
                .filter(|f| f.code == Code::HooksFileInvalid)
                .count(),
            2
        );
    }
}
