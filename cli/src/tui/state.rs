//! Interface state: what is on screen, what is running, and the messages the
//! background operations send back.
//!
//! The state is plain data, so transitions are testable without a terminal.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Instant;

use crate::app::check::MirrorCheck;
use crate::app::check_cache::{self, CheckedMirror};
use crate::app::release_flow::ReleaseOverview;
use crate::app::update::UpdatePlan;
use crate::domain::catalog::{Catalog, Mirror};
use crate::domain::check::Decision;
use crate::domain::finding::Finding;
use crate::domain::ids::{HookId, Slug};
use crate::domain::manifest::Pins;
use crate::domain::policy::Export;
use crate::infra::user_config::Symbols;
use crate::theme::Theme;

/// The tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Mirrors,
    Hooks,
    Doctor,
    Release,
}

impl Tab {
    pub const ALL: [Tab; 4] = [Tab::Mirrors, Tab::Hooks, Tab::Doctor, Tab::Release];

    pub fn title(self) -> &'static str {
        match self {
            Self::Mirrors => "Mirrors",
            Self::Hooks => "Hooks",
            Self::Doctor => "Doctor",
            Self::Release => "Release",
        }
    }
}

/// What is on top of the tab.
#[derive(Debug, Clone, PartialEq)]
pub enum Overlay {
    None,
    Help,
    Palette {
        query: String,
        cursor: usize,
    },
    ThemePicker {
        /// Theme names available for the picker: built-ins plus user files.
        names: Vec<String>,
        cursor: usize,
        /// The theme to go back to when the picker closes without a choice.
        original: Theme,
    },
    /// Two-step update wizard: target choice, then the change preview.
    Wizard {
        slug: Slug,
        step: WizardStep,
    },
    /// Create a mirror from three fields.
    AddDialog {
        slug: Input,
        category: Input,
        reference: Input,
        focus: usize,
        error: Option<String>,
    },
    /// Edit an existing mirror's ref, license and pins in place.
    EditMirror {
        slug: Slug,
        reference: Input,
        license: Input,
        /// The pins as they are being edited; absent rows are removed.
        pins: Vec<(HookId, Input)>,
        /// An empty scratch row for a new pin, written `hook: requirement`.
        new_pin: Input,
        focus: usize,
        original_license: Option<String>,
        original_reference: String,
        error: Option<String>,
    },
    Confirm {
        title: String,
        lines: Vec<String>,
        scroll: usize,
        action: PendingAction,
    },
    /// Review the outdated mirrors before bumping them one commit at a time.
    BumpQueue {
        /// Each plan, and whether it takes part.
        items: Vec<(UpdatePlan, bool)>,
        cursor: usize,
    },
    /// Choose an open PR targeting `main` for `Generate Release`.
    PrPicker {
        prs: Vec<crate::infra::github::PullRequest>,
        cursor: usize,
    },
    /// A scrollable wall of text: the upstream compare, hook details...
    Reader {
        title: String,
        lines: Vec<String>,
        scroll: usize,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum WizardStep {
    /// Choose the target: tag name, or "sync at the branch head".
    Target {
        options: Vec<WizardTarget>,
        cursor: usize,
    },
    /// Fast-path preview: toggle pin bumps, inspect commit subject, or press `v` for other tags.
    Preview {
        target: String,
        target_commit: Option<String>,
        commit_subject: String,
        bumps: Vec<BumpToggle>,
        warnings: Vec<String>,
        all_targets: Vec<WizardTarget>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct WizardTarget {
    pub name: String,
    pub commit: Option<String>,
    pub date: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BumpToggle {
    pub hook: HookId,
    pub from: Vec<String>,
    pub to: Vec<String>,
    pub accepted: bool,
}

/// What a confirmed overlay asks the loop to run.
#[derive(Debug, Clone, PartialEq)]
pub enum PendingAction {
    RemoveMirror(Slug),
    /// Disable a mirror: delete its local files, keep its manifest entry.
    DisableMirror(Slug),
    /// Apply a prepared update (ref + the accepted pins), then sync + build.
    ApplyUpdate {
        slug: Slug,
        target: String,
        pins_after: Option<crate::domain::manifest::Pins>,
    },
    /// Add a mirror from the dialog fields.
    AddMirror {
        slug: String,
        category: String,
        reference: String,
    },
    /// Sync the mirror at its pinned ref.
    Sync(Slug),
    /// Apply an in-place mirror edit (ref, license, pins).
    EditMirror {
        slug: Slug,
        /// Set when the ref changed.
        reference: Option<crate::domain::ids::RefName>,
        /// `Some(None)` clears the license override, `Some(Some(x))` sets it.
        license: Option<Option<String>>,
        /// The whole pins map after the edit.
        pins: Option<Pins>,
    },
    /// Build, verify and commit a pending single-unit catalog edit.
    CommitCatalog,
    /// Revert the latest unpushed commit on `feat/*`.
    UndoLastCommit,
    /// Push `feat/*` and open or update its Pull Request targeting `main`.
    FinalizeBranch(crate::app::release_flow::PrPlan),
    /// Execute Mode 4B CalVer release for a selected Pull Request.
    GenerateRelease(Box<crate::app::release_flow::ReleasePlan>),
}

/// A hook as the interface shows it: an owned snapshot, so tree rows,
/// cursors and dialogs never borrow the catalog.
#[derive(Debug, Clone, PartialEq)]
pub struct HookRow {
    pub id: HookId,
    pub enabled: bool,
    pub name: String,
    pub description: String,
    pub language: String,
    pub entry: String,
    pub args: Vec<String>,
    pub stages: Vec<String>,
    pub dependencies: Vec<String>,
    pub pass_filenames: bool,
    pub always_run: bool,
    pub category: String,
    /// Directory of the source, `/`-separated.
    pub source_dir: String,
    /// The mirror's slug, or `originals`.
    pub source_label: String,
    /// `Some(slug)` for mirrored hooks, `None` for `originals`.
    pub mirror_slug: Option<Slug>,
    pub source_reference: String,
    pub license: String,
    pub is_mirror: bool,
}

/// One row of the hooks tree: a foldable group or a selectable hook.
#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub enum HooksRow {
    Group {
        label: String,
        /// Fold key: a category, or `category/source`.
        key: String,
        depth: usize,
        folded: bool,
        count: usize,
        active_count: usize,
    },
    Leaf(HookRow),
}

/// What toggling a row on the Hooks tab changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookToggle {
    pub targets: Vec<(Option<Slug>, HookId)>,
    pub enabled: bool,
}

/// A line editor for filters, dialogs and the palette.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Input {
    pub text: String,
}

impl Input {
    pub fn push(&mut self, character: char) {
        self.text.push(character);
    }

    pub fn pop(&mut self) {
        self.text.pop();
    }

    pub fn clear(&mut self) {
        self.text.clear();
    }

    /// Whether `text` passes this input as a filter: everything matches an
    /// empty filter; otherwise a case-insensitive substring.
    pub fn matches(&self, text: &str) -> bool {
        self.text.is_empty() || text.to_lowercase().contains(&self.text.to_lowercase())
    }
}

/// A background operation in flight.
#[derive(Debug, Clone, PartialEq)]
pub struct Busy {
    pub label: String,
    pub started: Instant,
}

/// The full interface state.
pub struct App {
    pub theme: Theme,
    pub symbols: Symbols,
    pub root: PathBuf,
    pub repo_name: String,
    pub branch: String,
    pub dirty: bool,
    pub ahead_commits: usize,
    pub open_pr_number: Option<u64>,

    pub catalog: Option<Catalog>,
    pub export: Option<Export>,
    pub checks: HashMap<Slug, CheckedMirror>,
    /// Where checks are remembered; `None` keeps them in memory only.
    pub check_cache: Option<PathBuf>,
    /// Unix seconds, set by the loop so views need no clock.
    pub now: i64,
    pub doctor: Option<Vec<Finding>>,

    pub tab: Tab,
    pub mirrors: ListState,
    pub hooks: ListState,
    pub doctor_cursor: usize,
    pub doctor_offset: usize,
    pub release: Option<ReleaseOverview>,
    pub release_loading: bool,
    /// Identifies the latest refresh, so answers to older ones are ignored.
    pub release_generation: u64,
    pub release_scroll: usize,
    /// Shared live filter across Mirrors and Hooks: typing appends directly.
    pub filter: Input,

    pub overlay: Overlay,
    /// Previous overlays to return to when `Esc` steps back from a nested modal.
    pub overlay_stack: Vec<Overlay>,
    /// Folded group keys of the hooks tree: a category, or `category/source`.
    pub hooks_collapsed: HashSet<String>,
    pub log: Vec<String>,
    pub busy: Option<Busy>,
    /// Set while a bump queue runs; storing `true` stops it before the next mirror.
    pub cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    pub should_quit: bool,
    pub notice: Option<(String, crate::theme::ColorKey)>,
    /// Terminal rows, for page scrolling; set by the loop each frame.
    pub viewport: usize,
    /// When set, the loop suspends the interface and opens the file in
    /// `$EDITOR`.
    pub editor_request: Option<PathBuf>,
    /// Keyboard focus inside the update wizard's preview.
    pub wizard_cursor: usize,

    /// The last key press, for `gg`.
    pub last_key: Option<(char, Instant)>,
}

#[derive(Debug, Clone, Default)]
pub struct ListState {
    pub cursor: usize,
    pub offset: usize,
}

/// A mirror row as the list shows it.
pub struct MirrorRow<'a> {
    pub mirror: &'a Mirror,
    pub status: Option<&'a Decision>,
    pub exported: usize,
}

/// An owned mirror row, so views can hold the visible slice while the state
/// mutates offsets.
#[derive(Debug, Clone, PartialEq)]
pub struct OwnedMirrorRow {
    pub slug: Slug,
    pub enabled: bool,
    pub reference: String,
    pub status: Option<Decision>,
    pub exported: usize,
}

impl App {
    pub fn new(root: PathBuf, theme: Theme, symbols: Symbols) -> Self {
        let repo_name = root.file_name().map_or_else(
            || "git-hooks".to_string(),
            |name| name.to_string_lossy().into_owned(),
        );
        Self {
            theme,
            symbols,
            root,
            repo_name,
            branch: String::new(),
            dirty: false,
            ahead_commits: 0,
            open_pr_number: None,
            catalog: None,
            export: None,
            checks: HashMap::new(),
            check_cache: None,
            now: 0,
            doctor: None,
            tab: Tab::Mirrors,
            mirrors: ListState::default(),
            hooks: ListState::default(),
            doctor_cursor: 0,
            doctor_offset: 0,
            release: None,
            release_loading: false,
            release_generation: 0,
            release_scroll: 0,
            filter: Input::default(),
            overlay: Overlay::None,
            overlay_stack: Vec::new(),
            hooks_collapsed: HashSet::new(),
            log: Vec::new(),
            busy: None,
            cancel: None,
            should_quit: false,
            notice: None,
            viewport: 30,
            editor_request: None,
            wizard_cursor: 0,
            last_key: None,
        }
    }

    /// Reloads the model from disk, keeping the cursor where it makes sense.
    pub fn reload(&mut self) -> Result<(), String> {
        let catalog = crate::app::load::catalog(&self.root).map_err(|error| error.to_string())?;
        let export = crate::domain::policy::export(&catalog);
        let selected = self.operation_target();
        let checks = self
            .checks
            .drain()
            .filter_map(|(slug, checked)| Some((checked.revalidate(catalog.mirror(&slug)?)?, slug)))
            .map(|(checked, slug)| (slug, checked))
            .collect();
        self.catalog = Some(catalog);
        self.export = Some(export);
        self.checks = checks;
        self.select_mirror(selected.as_ref());
        self.clamp_cursors();
        self.doctor = None;
        Ok(())
    }

    /// Keeps the cursor on a mirror after the list changed order.
    fn select_mirror(&mut self, slug: Option<&Slug>) {
        let index = self
            .filtered_mirrors()
            .iter()
            .position(|row| Some(&row.mirror.slug) == slug);
        if let Some(index) = index {
            self.mirrors.cursor = index;
        }
    }

    /// Takes the checks remembered from earlier sessions that still apply.
    pub fn load_remembered_checks(&mut self) {
        let (Some(path), Some(catalog)) = (&self.check_cache, &self.catalog) else {
            return;
        };
        for checked in check_cache::load(path) {
            if let Some(mirror) = catalog.mirror(&checked.check.slug)
                && let Some(checked) = checked.revalidate(mirror)
            {
                self.checks.insert(mirror.slug.clone(), checked);
            }
        }
    }

    /// Stores fresh answers from upstream and remembers them.
    pub fn record_checks(&mut self, checks: Vec<MirrorCheck>) {
        let selected = self.operation_target();
        for check in checks {
            if let Some(mirror) = self.catalog.as_ref().and_then(|c| c.mirror(&check.slug)) {
                let checked = CheckedMirror::new(check, mirror, self.now);
                self.checks.insert(checked.check.slug.clone(), checked);
            }
        }
        self.select_mirror(selected.as_ref());
        if let Some(path) = &self.check_cache
            && let Err(error) = check_cache::save(path, self.checks.values())
        {
            self.log_line(format!("checks not remembered: {error}"));
        }
    }

    /// How long ago `at` was, for people.
    pub fn age(&self, at: i64) -> String {
        match self.now.saturating_sub(at) {
            ..60 => "just now".to_string(),
            seconds @ 60..3600 => format!("{}m ago", seconds / 60),
            seconds @ 3600..86400 => format!("{}h ago", seconds / 3600),
            seconds => format!("{}d ago", seconds / 86400),
        }
    }

    /// Folds every category of the hooks tree: the view a session starts with.
    pub fn fold_categories(&mut self) {
        if let Some(catalog) = &self.catalog {
            self.hooks_collapsed
                .extend(catalog.sources.iter().map(|source| source.category.clone()));
        }
        self.clamp_cursors();
    }

    pub fn clamp_cursors(&mut self) {
        let mirrors = self.filtered_mirrors().len();
        self.mirrors.cursor = self.mirrors.cursor.min(mirrors.saturating_sub(1));
        let hooks = self.hooks_tree().len();
        self.hooks.cursor = self.hooks.cursor.min(hooks.saturating_sub(1));
        let findings = self.doctor.as_ref().map_or(0, Vec::len);
        self.doctor_cursor = self.doctor_cursor.min(findings.saturating_sub(1));
    }

    pub fn status_symbol(
        &self,
        status: Option<&Decision>,
    ) -> (&'static str, crate::theme::ColorKey) {
        use crate::theme::ColorKey;
        match self.symbols {
            Symbols::Unicode => match status {
                Some(Decision::UpdateAvailable { .. }) => ("●", ColorKey::Warning),
                Some(Decision::UpToDate) => ("✓", ColorKey::Success),
                Some(Decision::Unreachable { .. }) => ("✗", ColorKey::Error),
                None => ("?", ColorKey::Pending),
            },
            Symbols::Ascii => match status {
                Some(Decision::UpdateAvailable { .. }) => ("!", ColorKey::Warning),
                Some(Decision::UpToDate) => ("+", ColorKey::Success),
                Some(Decision::Unreachable { .. }) => ("x", ColorKey::Error),
                None => ("-", ColorKey::Pending),
            },
        }
    }

    /// The visible mirror rows after the filter: outdated ones first, then
    /// alphabetical by slug.
    pub fn filtered_mirrors(&self) -> Vec<MirrorRow<'_>> {
        let Some(catalog) = &self.catalog else {
            return Vec::new();
        };
        let mut rows: Vec<MirrorRow<'_>> = catalog
            .mirrors
            .iter()
            .filter(|mirror| self.filter.matches(mirror.slug.as_str()))
            .map(|mirror| MirrorRow {
                status: self
                    .checks
                    .get(&mirror.slug)
                    .map(|checked| &checked.check.status),
                exported: mirror
                    .source
                    .and_then(|source| {
                        self.export
                            .as_ref()
                            .map(|export| export.hooks[source].len())
                    })
                    .unwrap_or(0),
                mirror,
            })
            .collect();
        rows.sort_by_key(|row| {
            let outdated = matches!(row.status, Some(Decision::UpdateAvailable { .. }));
            (!(outdated && row.mirror.entry.enabled), &row.mirror.slug)
        });
        rows
    }

    /// The selected mirror, if any.
    pub fn selected_mirror(&self) -> Option<&Mirror> {
        let rows = self.filtered_mirrors();
        rows.get(self.mirrors.cursor).map(|row| row.mirror)
    }

    /// The visible hook rows after the filter: `(hook, source directory,
    /// category, mirror slug)`.
    pub fn filtered_hooks(&self) -> Vec<HookRow> {
        self.hooks_tree()
            .into_iter()
            .filter_map(|row| match row {
                HooksRow::Leaf(row) => Some(row),
                HooksRow::Group { .. } => None,
            })
            .collect()
    }

    /// The hooks tab as a tree: category → source → hooks. Categories and
    /// sources sort alphabetically; hooks keep the file's order. Disabled
    /// hooks stay visible (marked inactive) so they can be toggled back on;
    /// permanently `drop`ped hooks and disabled mirrors are omitted.
    pub fn hooks_tree(&self) -> Vec<HooksRow> {
        self.build_hooks_tree(false)
    }

    fn build_hooks_tree(&self, ignore_folds: bool) -> Vec<HooksRow> {
        let Some(catalog) = &self.catalog else {
            return Vec::new();
        };
        let filtering = !self.filter.text.is_empty();
        let leaf_matches = |row: &HookRow| {
            self.filter.matches(row.id.as_str())
                || self.filter.matches(&row.name)
                || self.filter.matches(&row.description)
                || self.filter.matches(&row.language)
        };
        let disabled_originals: HashSet<&HookId> = catalog.manifest.disabled_hooks.iter().collect();
        let envless: HashSet<&str> = crate::domain::policy::ENVLESS_LANGUAGES
            .into_iter()
            .collect();

        let mut source_groups: Vec<(String, String, Vec<HookRow>)> = Vec::new();
        for source in &catalog.sources {
            let mirror = match &source.kind {
                crate::domain::catalog::SourceKind::Mirror(slug) => {
                    let Some(mirror) = catalog.mirror(slug) else {
                        continue;
                    };
                    if !mirror.entry.enabled {
                        continue;
                    }
                    Some(mirror)
                }
                crate::domain::catalog::SourceKind::Original => None,
                crate::domain::catalog::SourceKind::Unknown => continue,
            };

            let dropped = mirror.map(|m| m.entry.dropped_ids()).unwrap_or_default();
            let disabled_mirror = mirror
                .map(|m| m.entry.disabled_hook_ids())
                .unwrap_or_default();
            let source_label = match mirror {
                Some(m) => m.slug.to_string(),
                None => "originals".to_string(),
            };
            let mirror_slug = mirror.map(|m| m.slug.clone());
            let source_reference = mirror.map(|m| m.reference.clone()).unwrap_or_default();
            let license = mirror
                .and_then(|m| m.effective_license())
                .unwrap_or_default();

            let mut hooks = Vec::new();
            for raw_hook in &source.hooks {
                if dropped.contains(&raw_hook.id) {
                    continue;
                }
                let enabled = match mirror {
                    Some(_) => !disabled_mirror.contains(&raw_hook.id),
                    None => !disabled_originals.contains(&raw_hook.id),
                };
                let mut adapted = raw_hook.clone();
                if let Some(m) = mirror {
                    if let Some(pin) = m.entry.pins.get(&raw_hook.id)
                        && !envless.contains(raw_hook.language())
                    {
                        adapted.fields.insert(
                            "additional_dependencies".to_string(),
                            serde_json::Value::Array(
                                pin.to_list()
                                    .into_iter()
                                    .map(serde_json::Value::String)
                                    .collect(),
                            ),
                        );
                    }
                    if let Some(serde_json::Value::Object(overrides)) =
                        m.entry.overrides.get(&raw_hook.id)
                    {
                        for (k, v) in overrides {
                            adapted.fields.insert(k.clone(), v.clone());
                        }
                    }
                }
                let entry = match adapted.entry() {
                    Some(entry) => {
                        let args = adapted.args();
                        match args.is_empty() {
                            true => entry.to_string(),
                            false => format!("{entry} {}", args.join(" ")),
                        }
                    }
                    None => adapted.args().join(" "),
                };
                let row = HookRow {
                    id: adapted.id.clone(),
                    enabled,
                    name: adapted.name().to_string(),
                    description: adapted.description().to_string(),
                    language: adapted.language().to_string(),
                    entry,
                    args: adapted.args(),
                    stages: adapted.stages(),
                    dependencies: adapted.additional_dependencies(),
                    pass_filenames: adapted.pass_filenames(),
                    always_run: adapted.always_run(),
                    category: source.category.clone(),
                    source_dir: source.rel.clone(),
                    source_label: source_label.clone(),
                    mirror_slug: mirror_slug.clone(),
                    source_reference: source_reference.clone(),
                    license: license.clone(),
                    is_mirror: mirror.is_some(),
                };
                if !filtering || leaf_matches(&row) {
                    hooks.push(row);
                }
            }
            if !hooks.is_empty() {
                source_groups.push((source.category.clone(), source.rel.clone(), hooks));
            }
        }

        let mut categories: Vec<String> = source_groups
            .iter()
            .map(|(cat, _, _)| cat.clone())
            .collect();
        categories.sort();
        categories.dedup();

        let mut rows = Vec::new();
        for category in categories {
            let mut sources: Vec<&(String, String, Vec<HookRow>)> = source_groups
                .iter()
                .filter(|(cat, _, _)| *cat == category)
                .collect();
            sources.sort_by(|a, b| a.1.cmp(&b.1));

            let category_key = category.clone();
            let category_folded =
                !ignore_folds && !filtering && self.hooks_collapsed.contains(&category_key);
            let mut category_rows: Vec<HooksRow> = Vec::new();
            let mut category_total = 0;
            let mut category_active = 0;

            for (_, _, leaves) in sources {
                let source_label = leaves[0].source_label.clone();
                let source_key = format!("{category}/{source_label}");
                let source_total = leaves.len();
                let source_active = leaves.iter().filter(|row| row.enabled).count();
                category_total += source_total;
                category_active += source_active;

                let source_folded =
                    !ignore_folds && !filtering && self.hooks_collapsed.contains(&source_key);
                category_rows.push(HooksRow::Group {
                    label: source_label,
                    key: source_key,
                    depth: 1,
                    folded: source_folded,
                    count: source_total,
                    active_count: source_active,
                });
                if !source_folded {
                    category_rows.extend(leaves.iter().cloned().map(HooksRow::Leaf));
                }
            }
            if category_total == 0 {
                continue;
            }
            rows.push(HooksRow::Group {
                label: category,
                key: category_key,
                depth: 0,
                folded: category_folded,
                count: category_total,
                active_count: category_active,
            });
            if !category_folded {
                rows.append(&mut category_rows);
            }
        }
        rows
    }

    /// Returns the `(mirror_slug, hook_id)` targets and target `enabled` state
    /// when toggling the row under the cursor on the Hooks tab. On a group row,
    /// disables every hook in the group if any is active, else enables them all.
    pub fn hooks_toggle_targets(&self) -> Option<HookToggle> {
        match self.selected_tree_row()? {
            HooksRow::Leaf(row) => Some(HookToggle {
                targets: vec![(row.mirror_slug, row.id)],
                enabled: !row.enabled,
            }),
            HooksRow::Group { key, depth, .. } => {
                let leaves: Vec<HookRow> = self
                    .build_hooks_tree(true)
                    .into_iter()
                    .filter_map(|row| match row {
                        HooksRow::Leaf(leaf) => Some(leaf),
                        HooksRow::Group { .. } => None,
                    })
                    .filter(|leaf| match depth {
                        0 => leaf.category == key,
                        _ => format!("{}/{}", leaf.category, leaf.source_label) == key,
                    })
                    .collect();
                if leaves.is_empty() {
                    return None;
                }
                let any_enabled = leaves.iter().any(|leaf| leaf.enabled);
                let targets = leaves
                    .into_iter()
                    .map(|leaf| (leaf.mirror_slug, leaf.id))
                    .collect();
                Some(HookToggle {
                    targets,
                    enabled: !any_enabled,
                })
            }
        }
    }

    /// The tree row under the cursor. Owned, because the tree is rebuilt per
    /// frame.
    pub fn selected_tree_row(&self) -> Option<HooksRow> {
        self.hooks_tree().into_iter().nth(self.hooks.cursor)
    }

    /// The selected hook, when the cursor sits on a leaf.
    pub fn selected_hook(&self) -> Option<HookRow> {
        match self.selected_tree_row() {
            Some(HooksRow::Leaf(row)) => Some(row),
            _ => None,
        }
    }

    /// Folds or unfolds the group under the cursor. The cursor stays where it
    /// is: the group row remains in the tree, folded or not.
    pub fn toggle_fold(&mut self) {
        if let Some(HooksRow::Group { key, .. }) = self.selected_tree_row()
            && !self.hooks_collapsed.remove(&key)
        {
            self.hooks_collapsed.insert(key);
        }
        self.clamp_cursors();
    }

    /// Folds an open group under the cursor, or jumps to the enclosing parent
    /// group when sitting on a leaf or an already-folded subgroup.
    pub fn collapse_selected(&mut self) {
        let tree = self.hooks_tree();
        let current_depth = match tree.get(self.hooks.cursor) {
            Some(HooksRow::Group {
                key, folded: false, ..
            }) => {
                self.hooks_collapsed.insert(key.clone());
                self.clamp_cursors();
                return;
            }
            Some(HooksRow::Group {
                depth,
                folded: true,
                ..
            }) if *depth > 0 => *depth,
            Some(HooksRow::Leaf(_)) => 2,
            _ => return,
        };
        if let Some(parent_index) = tree[..self.hooks.cursor]
            .iter()
            .rposition(|row| matches!(row, HooksRow::Group { depth, .. } if *depth < current_depth))
        {
            self.hooks.cursor = parent_index;
        }
    }

    /// Unfolds a folded group under the cursor, or steps into its first child
    /// when already unfolded.
    pub fn expand_selected(&mut self) {
        let tree = self.hooks_tree();
        match tree.get(self.hooks.cursor) {
            Some(HooksRow::Group {
                key, folded: true, ..
            }) => {
                self.hooks_collapsed.remove(key);
            }
            Some(HooksRow::Group {
                depth,
                folded: false,
                ..
            }) => {
                let child_follows = match tree.get(self.hooks.cursor + 1) {
                    Some(HooksRow::Group {
                        depth: next_depth, ..
                    }) => *next_depth > *depth,
                    Some(HooksRow::Leaf(_)) => true,
                    None => false,
                };
                if child_follows {
                    self.hooks.cursor += 1;
                }
            }
            _ => {}
        }
    }

    /// The mirror the pending operation acts on: the one under the cursor.
    pub fn operation_target(&self) -> Option<Slug> {
        self.selected_mirror().map(|mirror| mirror.slug.clone())
    }

    /// Move the cursor of the active list, keeping it on screen.
    pub fn move_cursor(&mut self, by: CursorMove, viewport: usize) {
        let (len, filtering_list) = match self.tab {
            Tab::Mirrors => (self.filtered_mirrors().len(), &mut self.mirrors.cursor),
            Tab::Hooks => (self.hooks_tree().len(), &mut self.hooks.cursor),
            Tab::Doctor => (
                self.doctor.as_ref().map_or(0, Vec::len),
                &mut self.doctor_cursor,
            ),
            Tab::Release => (
                self.release
                    .as_ref()
                    .map_or(0, |release| release.changelog.lines().count()),
                &mut self.release_scroll,
            ),
        };
        let cursor = filtering_list;
        let step: isize = match by {
            CursorMove::Next => 1,
            CursorMove::Previous => -1,
            CursorMove::Home => {
                *cursor = 0;
                return;
            }
            CursorMove::End => {
                *cursor = len.saturating_sub(1);
                return;
            }
            CursorMove::HalfDown => (viewport.max(2) / 2) as isize,
            CursorMove::HalfUp => -((viewport.max(2) / 2) as isize),
        };
        let next = (*cursor as isize + step).clamp(0, len.saturating_sub(1) as isize);
        *cursor = next as usize;
    }

    pub fn log_line(&mut self, line: impl Into<String>) {
        self.log.push(line.into());
        if self.log.len() > 200 {
            self.log.remove(0);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorMove {
    Next,
    Previous,
    Home,
    End,
    HalfDown,
    HalfUp,
}

/// Messages the loop reacts to.
#[derive(Debug, Clone)]
pub enum Message {
    Key(ratatui::crossterm::event::KeyEvent),
    Resized,
    Progress(String),
    /// Fresh answers from upstream for the check cache.
    Checks(Vec<MirrorCheck>),
    /// The doctor's report, ready for its tab.
    DoctorFindings(Vec<Finding>),
    /// A scrollable text pane: the upstream compare, hook details...
    Text {
        title: String,
        lines: Vec<String>,
    },
    /// Fast-path auto-check completed for `ctrl-b`, ready to open `WizardStep::Preview`.
    BumpReady {
        slug: Slug,
        check: MirrorCheck,
        tags: Vec<WizardTarget>,
    },
    /// Upstream tags fetched for `v` inside `WizardStep::Preview`.
    TagsLoaded {
        slug: Slug,
        options: Vec<WizardTarget>,
    },
    /// Prepared PR preview for `Finalize branch`.
    PrPreviewReady(crate::app::release_flow::PrPlan),
    /// Open PRs targeting `main` loaded for `Generate Release`.
    OpenPrsLoaded(Vec<crate::infra::github::PullRequest>),
    /// Prepared Mode 4B release preview for `Generate Release`.
    ReleasePreviewReady(Box<crate::app::release_flow::ReleasePlan>),
    /// Every mirror has a fresh check: review the queue.
    BumpQueueReady,
    /// The state of the batch for the Release tab.
    ReleaseOverview {
        generation: u64,
        result: Result<Box<ReleaseOverview>, String>,
    },
    /// Active open PR number updated for the title bar badge.
    PrUpdated(Option<u64>),
    Done(OpResult),
}

#[derive(Debug, Clone)]
pub struct OpResult {
    pub label: String,
    pub ok: bool,
    pub summary: String,
    /// Whether the model changed on disk and should be reloaded.
    pub reload: bool,
}

/// A convenience for operations: they run on a thread and stream lines back.
pub struct OpSender {
    pub progress: std::sync::mpsc::Sender<Message>,
}

impl OpSender {
    pub fn progress(&self, line: impl Into<String>) {
        let _ = self.progress.send(Message::Progress(line.into()));
    }
}

/// Reads terminal events in the background so the loop can draw.
pub fn spawn_key_reader(sender: std::sync::mpsc::Sender<Message>) -> std::thread::JoinHandle<()> {
    use ratatui::crossterm::event::{self, Event, KeyEventKind};

    std::thread::spawn(move || {
        loop {
            match event::read() {
                Ok(Event::Key(key)) if key.kind == KeyEventKind::Press => {
                    if sender.send(Message::Key(key)).is_err() {
                        return;
                    }
                }
                Ok(Event::Resize(_, _)) => {
                    if sender.send(Message::Resized).is_err() {
                        return;
                    }
                }
                Ok(_) => {}
                Err(_) => return,
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infra::fs as files;

    fn app() -> (tempfile::TempDir, App) {
        let dir = tempfile::tempdir().expect("dir");
        let root = dir.path();
        files::write_atomic(
            &root.join("catalog.yaml"),
            "owner: ACME\nrepository_url: x\nsource_root: pre_commit_hooks\noutput: o\ndocs_output: d\n",
        )
        .expect("config");
        files::write_atomic(
            &root.join("mirrors.yaml"),
            "mirrors:\n  org/alpha:\n    category: python\n    ref: v1.0.0\n  org/beta:\n    category: rust\n    ref: v2.0.0\n",
        )
        .expect("manifest");
        let mut app = App::new(root.to_path_buf(), Theme::plain(), Symbols::Unicode);
        app.reload().expect("loads");
        (dir, app)
    }

    #[test]
    fn filters_narrow_both_lists_and_the_cursor_stays_in_range() {
        let (_dir, mut app) = app();
        assert_eq!(app.filtered_mirrors().len(), 2);
        // No hooks files exist in this fixture, so the hook list is empty.
        assert_eq!(app.filtered_hooks().len(), 0);

        app.filter = Input {
            text: "alpha".into(),
        };
        app.reload().expect("reload");
        assert_eq!(app.filtered_mirrors().len(), 1);

        app.filter = Input {
            text: "nothing".into(),
        };
        app.move_cursor(CursorMove::End, 10);
        assert_eq!(app.mirrors.cursor, 0);
    }

    #[test]
    fn outdated_mirrors_come_first_and_the_cursor_follows_its_mirror() {
        let (_dir, mut app) = app();
        app.now = 10_000;
        assert_eq!(app.operation_target().unwrap().as_str(), "org/alpha");
        app.record_checks(vec![MirrorCheck {
            slug: Slug::parse("org/beta").unwrap(),
            kind: crate::domain::check::RefKind::Tag,
            status: Decision::UpdateAvailable {
                target: "v2.1.0".into(),
                commit: None,
                date: None,
            },
            latest_release: None,
        }]);
        assert_eq!(
            app.filtered_mirrors()[0].mirror.slug.as_str(),
            "org/beta",
            "outdated first"
        );
        assert_eq!(app.operation_target().unwrap().as_str(), "org/alpha");

        assert_eq!(app.age(9_990), "just now");
        assert_eq!(app.age(10_000 - 7_200), "2h ago");
    }

    #[test]
    fn mirrors_are_listed_alphabetically() {
        let (_dir, app) = app();
        let slugs: Vec<String> = app
            .filtered_mirrors()
            .iter()
            .map(|row| row.mirror.slug.to_string())
            .collect();
        let mut sorted = slugs.clone();
        sorted.sort();
        assert_eq!(slugs, sorted);
    }

    #[test]
    fn the_hooks_tree_groups_by_category_then_source() {
        let dir = tempfile::tempdir().expect("dir");
        let root = dir.path();
        crate::infra::fs::write_atomic(
            &root.join("catalog.yaml"),
            "owner: A\nrepository_url: x\nsource_root: pre_commit_hooks\noutput: o\ndocs_output: d\n",
        )
        .expect("config");
        crate::infra::fs::write_atomic(
            &root.join("mirrors.yaml"),
            "mirrors:\n  zeta/tool:\n    category: python\n    ref: v1.0.0\n    pins:\n      a: a==1.0.0\n  acme/tool:\n    category: python\n    ref: v1.0.0\n    pins:\n      a: a==1.0.0\n",
        )
        .expect("manifest");
        for org in ["zeta", "acme"] {
            crate::infra::fs::write_atomic(
                &root.join(format!(
                    "pre_commit_hooks/python/{org}/tool/.pre-commit-hooks.yaml"
                )),
                "- id: hook-a\n  language: python\n",
            )
            .expect("hooks");
            crate::infra::fs::write_atomic(
                &root.join(format!("pre_commit_hooks/python/{org}/tool/LICENSE")),
                "MIT License\n",
            )
            .expect("license");
            let digest = crate::infra::fs::sha256_hex(b"- id: hook-a\n  language: python\n");
            let license_digest = crate::infra::fs::sha256_hex(b"MIT License\n");
            crate::infra::fs::write_atomic(
                &root.join(format!("pre_commit_hooks/python/{org}/tool/sync.lock.yaml")),
                &format!(
                    "ref: v1.0.0\ncommit: 1111111111111111111111111111111111111111\nlicense: MIT\nfiles:\n  .pre-commit-hooks.yaml: {digest}\n  LICENSE: {license_digest}\n"
                ),
            )
            .expect("lock");
        }

        let mut app = App::new(root.to_path_buf(), Theme::plain(), Symbols::Unicode);
        app.reload().expect("loads");
        let tree = app.hooks_tree();
        let groups: Vec<&str> = tree
            .iter()
            .filter_map(|row| match row {
                HooksRow::Group {
                    depth: 0, label, ..
                } => Some(label.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(groups, ["python"], "one header per category");
        let sources: Vec<&str> = tree
            .iter()
            .filter_map(|row| match row {
                HooksRow::Group {
                    depth: 1, label, ..
                } => Some(label.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(sources, ["acme/tool", "zeta/tool"], "sources alphabetical");
        let leaves: Vec<String> = tree
            .iter()
            .filter_map(|row| match row {
                HooksRow::Leaf(row) => Some(row.source_label.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(leaves, ["acme/tool", "zeta/tool"]);
    }

    #[test]
    fn folding_a_source_hides_its_leaves_but_keeps_the_cursor_valid() {
        // Reuses the fixture from the previous test through a fresh run.
        let dir = tempfile::tempdir().expect("dir");
        let root = dir.path();
        crate::infra::fs::write_atomic(
            &root.join("catalog.yaml"),
            "owner: A\nrepository_url: x\nsource_root: pre_commit_hooks\noutput: o\ndocs_output: d\n",
        )
        .expect("config");
        crate::infra::fs::write_atomic(
            &root.join("mirrors.yaml"),
            "mirrors:\n  org/tool:\n    category: python\n    ref: v1.0.0\n    pins:\n      a: a==1.0.0\n",
        )
        .expect("manifest");
        crate::infra::fs::write_atomic(
            &root.join("pre_commit_hooks/python/org/tool/.pre-commit-hooks.yaml"),
            "- id: hook-a\n  language: python\n",
        )
        .expect("hooks");
        crate::infra::fs::write_atomic(
            &root.join("pre_commit_hooks/python/org/tool/LICENSE"),
            "MIT License\n",
        )
        .expect("license");
        let digest = crate::infra::fs::sha256_hex(b"- id: hook-a\n  language: python\n");
        let license_digest = crate::infra::fs::sha256_hex(b"MIT License\n");
        crate::infra::fs::write_atomic(
            &root.join("pre_commit_hooks/python/org/tool/sync.lock.yaml"),
            &format!(
                "ref: v1.0.0\ncommit: 1111111111111111111111111111111111111111\nlicense: MIT\nfiles:\n  .pre-commit-hooks.yaml: {digest}\n  LICENSE: {license_digest}\n"
            ),
        )
        .expect("lock");

        let mut app = App::new(root.to_path_buf(), Theme::plain(), Symbols::Unicode);
        app.reload().expect("loads");
        for row in app.hooks_tree() {
            eprintln!(
                "row: {:?}",
                match &row {
                    HooksRow::Group {
                        label,
                        count,
                        folded,
                        ..
                    } => {
                        format!("group {label} count={count} folded={folded}")
                    }
                    HooksRow::Leaf(row) => format!("leaf {} ({})", row.id, row.source_label),
                }
            );
        }
        let total = app.hooks_tree().len();
        assert_eq!(total, 3, "category, source, hook");

        app.hooks.cursor = 1; // the source group
        app.toggle_fold();
        assert_eq!(app.hooks_tree().len(), 2, "the leaf folded away");
        app.toggle_fold();
        assert_eq!(app.hooks_tree().len(), total);
    }

    #[test]
    fn the_cursor_never_leaves_the_list() {
        let (_dir, mut app) = app();
        app.move_cursor(CursorMove::Next, 10);
        app.move_cursor(CursorMove::Next, 10);
        app.move_cursor(CursorMove::Next, 10);
        assert_eq!(app.mirrors.cursor, 1);
        app.move_cursor(CursorMove::Previous, 10);
        app.move_cursor(CursorMove::Previous, 10);
        assert_eq!(app.mirrors.cursor, 0);
        app.move_cursor(CursorMove::Home, 10);
        app.move_cursor(CursorMove::End, 10);
        assert_eq!(app.mirrors.cursor, 1);
    }

    #[test]
    fn hooks_tab_cursor_reaches_every_tree_row_and_survives_folded_groups() {
        let dir = tempfile::tempdir().expect("dir");
        let root = dir.path();
        crate::infra::fs::write_atomic(
            &root.join("catalog.yaml"),
            "owner: A\nrepository_url: x\nsource_root: pre_commit_hooks\noutput: o\ndocs_output: d\n",
        )
        .expect("config");
        crate::infra::fs::write_atomic(
            &root.join("mirrors.yaml"),
            "mirrors:\n  acme/py:\n    category: python\n    ref: v1.0.0\n    pins:\n      hook-a: a==1.0.0\n  zeta/rs:\n    category: rust\n    ref: v1.0.0\n    pins:\n      hook-b: b==1.0.0\n",
        )
        .expect("manifest");
        for (cat, org, repo, hook) in [
            ("python", "acme", "py", "hook-a"),
            ("rust", "zeta", "rs", "hook-b"),
        ] {
            let hooks_yaml = format!("- id: {hook}\n  language: python\n");
            crate::infra::fs::write_atomic(
                &root.join(format!(
                    "pre_commit_hooks/{cat}/{org}/{repo}/.pre-commit-hooks.yaml"
                )),
                &hooks_yaml,
            )
            .expect("hooks");
            crate::infra::fs::write_atomic(
                &root.join(format!("pre_commit_hooks/{cat}/{org}/{repo}/LICENSE")),
                "MIT License\n",
            )
            .expect("license");
            let digest = crate::infra::fs::sha256_hex(hooks_yaml.as_bytes());
            let license_digest = crate::infra::fs::sha256_hex(b"MIT License\n");
            crate::infra::fs::write_atomic(
                &root.join(format!(
                    "pre_commit_hooks/{cat}/{org}/{repo}/sync.lock.yaml"
                )),
                &format!(
                    "ref: v1.0.0\ncommit: 1111111111111111111111111111111111111111\nlicense: MIT\nfiles:\n  .pre-commit-hooks.yaml: {digest}\n  LICENSE: {license_digest}\n"
                ),
            )
            .expect("lock");
        }

        let mut app = App::new(root.to_path_buf(), Theme::plain(), Symbols::Unicode);
        app.reload().expect("loads");
        app.tab = Tab::Hooks;

        // 2 categories + 2 sources + 2 leaves = 6 tree rows, while leaf count is only 2.
        let total_rows = app.hooks_tree().len();
        assert_eq!(total_rows, 6);
        assert_eq!(app.filtered_hooks().len(), 2);

        for expected in 1..total_rows {
            app.move_cursor(CursorMove::Next, 10);
            assert_eq!(app.hooks.cursor, expected);
        }
        assert_eq!(
            app.selected_hook().map(|h| h.id.to_string()),
            Some("hook-b".to_string()),
            "cursor reaches the very last leaf in the tree"
        );

        // Reload keeps the cursor on the last tree row instead of clamping to leaf count.
        app.reload().expect("reload");
        assert_eq!(app.hooks.cursor, total_rows - 1);

        // Collapsing from a leaf jumps to its source group, then folds it, then jumps to category.
        app.collapse_selected();
        assert_eq!(app.hooks.cursor, 4, "leaf -> enclosing source group");
        app.collapse_selected();
        assert_eq!(app.hooks_tree().len(), 5, "rust/zeta/rs folded");
        app.collapse_selected();
        assert_eq!(app.hooks.cursor, 3, "folded source -> category group");
        app.collapse_selected();
        assert_eq!(app.hooks_tree().len(), 4, "rust category folded");

        // Fold python too: 0 visible leaves, 2 category rows — cursor still moves between them.
        app.move_cursor(CursorMove::Home, 10);
        assert_eq!(app.hooks.cursor, 0);
        app.collapse_selected();
        assert_eq!(app.filtered_hooks().len(), 0);
        assert_eq!(app.hooks_tree().len(), 2);
        app.move_cursor(CursorMove::End, 10);
        assert_eq!(app.hooks.cursor, 1);

        // Expand unfolds the category and then steps into its child.
        app.expand_selected();
        assert!(app.hooks_tree().len() > 2);
        app.expand_selected();
        assert_eq!(app.hooks.cursor, 2);
    }

    #[test]
    fn disabled_hooks_remain_visible_in_tree_for_reenabling() {
        let dir = tempfile::tempdir().expect("dir");
        let root = dir.path();
        crate::infra::fs::write_atomic(
            &root.join("catalog.yaml"),
            "owner: A\nrepository_url: x\nsource_root: pre_commit_hooks\noutput: .pre-commit-hooks.yaml\ndocs_output: docs/HOOKS.md\n",
        )
        .expect("config");
        crate::infra::fs::write_atomic(
            &root.join("mirrors.yaml"),
            "disabled_hooks: [orig-b]\nmirrors:\n  acme/py:\n    category: python\n    ref: v1.0.0\n    pins:\n      hook-a: a==1.0.0\n      hook-b: b==1.0.0\n    disabled_hooks: [hook-a]\n",
        )
        .expect("manifest");
        let hooks_yaml = "- id: hook-a\n  language: python\n- id: hook-b\n  language: python\n";
        crate::infra::fs::write_atomic(
            &root.join("pre_commit_hooks/python/acme/py/.pre-commit-hooks.yaml"),
            hooks_yaml,
        )
        .expect("hooks");
        crate::infra::fs::write_atomic(
            &root.join("pre_commit_hooks/python/acme/py/LICENSE"),
            "MIT License\n",
        )
        .expect("license");
        let digest = crate::infra::fs::sha256_hex(hooks_yaml.as_bytes());
        let license_digest = crate::infra::fs::sha256_hex(b"MIT License\n");
        crate::infra::fs::write_atomic(
            &root.join("pre_commit_hooks/python/acme/py/sync.lock.yaml"),
            &format!(
                "ref: v1.0.0\ncommit: 1111111111111111111111111111111111111111\nlicense: MIT\nfiles:\n  .pre-commit-hooks.yaml: {digest}\n  LICENSE: {license_digest}\n"
            ),
        )
        .expect("lock");
        crate::infra::fs::write_atomic(
            &root.join("pre_commit_hooks/python/originals/.pre-commit-hooks.yaml"),
            "- id: orig-a\n  language: system\n- id: orig-b\n  language: system\n",
        )
        .expect("originals");

        let mut app = App::new(root.to_path_buf(), Theme::plain(), Symbols::Unicode);
        app.reload().expect("loads");
        app.tab = Tab::Hooks;

        // Export only emits the 2 enabled hooks, while the tree still shows all 4 leaves.
        assert_eq!(app.export.as_ref().unwrap().len(), 2);
        let leaves = app.filtered_hooks();
        assert_eq!(leaves.len(), 4);
        assert_eq!(leaves.iter().filter(|h| h.enabled).count(), 2);

        // Cursor on category row (0): toggling disables the remaining active hooks in the category.
        app.hooks.cursor = 0;
        let toggle = app.hooks_toggle_targets().expect("group targets");
        assert_eq!(toggle.targets.len(), 4);
        assert!(
            !toggle.enabled,
            "since some hooks are active, group toggle disables all"
        );

        // Cursor on disabled leaf `hook-a` (index 2: python -> acme/py -> hook-a): toggling re-enables it.
        app.hooks.cursor = 2;
        let toggle = app.hooks_toggle_targets().expect("leaf target");
        assert_eq!(toggle.targets.len(), 1);
        assert_eq!(toggle.targets[0].1.as_str(), "hook-a");
        assert!(toggle.enabled);
    }
}
