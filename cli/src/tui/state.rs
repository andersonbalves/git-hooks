//! Interface state: what is on screen, what is running, and the messages the
//! background operations send back.
//!
//! The state is plain data, so transitions are testable without a terminal.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Instant;

use crate::app::check::MirrorCheck;
use crate::domain::catalog::{Catalog, Mirror};
use crate::domain::check::Decision;
use crate::domain::finding::Finding;
use crate::domain::ids::{HookId, Slug};
use crate::domain::policy::Export;
use crate::infra::user_config::Symbols;
use crate::theme::Theme;

/// The three tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Mirrors,
    Hooks,
    Doctor,
}

impl Tab {
    pub const ALL: [Tab; 3] = [Tab::Mirrors, Tab::Hooks, Tab::Doctor];

    pub fn title(self) -> &'static str {
        match self {
            Self::Mirrors => "Mirrors",
            Self::Hooks => "Hooks",
            Self::Doctor => "Doctor",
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
    Confirm {
        title: String,
        lines: Vec<String>,
        action: PendingAction,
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
    /// Preview and toggle the pin bumps before applying.
    Preview {
        target: String,
        target_commit: Option<String>,
        bumps: Vec<BumpToggle>,
        warnings: Vec<String>,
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

    pub catalog: Option<Catalog>,
    pub export: Option<Export>,
    pub checks: HashMap<Slug, MirrorCheck>,
    pub doctor: Option<Vec<Finding>>,

    pub tab: Tab,
    pub mirrors: ListState,
    pub hooks: ListState,
    pub doctor_cursor: usize,
    pub doctor_offset: usize,
    pub filter: Input,
    /// Whether the filter input is being typed right now (mirrors and hooks
    /// share the filter).
    pub filtering: bool,

    pub overlay: Overlay,
    pub log: Vec<String>,
    pub busy: Option<Busy>,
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
            catalog: None,
            export: None,
            checks: HashMap::new(),
            doctor: None,
            tab: Tab::Mirrors,
            mirrors: ListState::default(),
            hooks: ListState::default(),
            doctor_cursor: 0,
            doctor_offset: 0,
            filter: Input::default(),
            filtering: false,
            overlay: Overlay::None,
            log: Vec::new(),
            busy: None,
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
        let checks = self
            .checks
            .iter()
            .filter(|(slug, _)| catalog.mirror(slug).is_some())
            .map(|(slug, check)| (slug.clone(), check.clone()))
            .collect();
        self.catalog = Some(catalog);
        self.export = Some(export);
        self.checks = checks;
        self.clamp_cursors();
        self.doctor = None;
        Ok(())
    }

    fn clamp_cursors(&mut self) {
        let mirrors = self.filtered_mirrors().len();
        self.mirrors.cursor = self.mirrors.cursor.min(mirrors.saturating_sub(1));
        let hooks = self.filtered_hooks().len();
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

    /// The visible mirror rows, after the filter.
    pub fn filtered_mirrors(&self) -> Vec<MirrorRow<'_>> {
        let Some(catalog) = &self.catalog else {
            return Vec::new();
        };
        catalog
            .mirrors
            .iter()
            .filter(|mirror| self.filter.matches(mirror.slug.as_str()))
            .map(|mirror| MirrorRow {
                status: self.checks.get(&mirror.slug).map(|check| &check.status),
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
            .collect()
    }

    /// The selected mirror, if any.
    pub fn selected_mirror(&self) -> Option<&Mirror> {
        let rows = self.filtered_mirrors();
        rows.get(self.mirrors.cursor).map(|row| row.mirror)
    }

    /// The visible hook rows after the filter: `(hook, source directory,
    /// category, mirror slug)`.
    pub fn filtered_hooks(&self) -> Vec<crate::app::render::HookInfo<'_>> {
        let Some(catalog) = &self.catalog else {
            return Vec::new();
        };
        let Some(export) = &self.export else {
            return Vec::new();
        };
        let groups = crate::app::render::groups(catalog, export);
        groups
            .into_iter()
            .flatten()
            .filter(|info| {
                self.filter.matches(info.hook.id.as_str())
                    || self.filter.matches(info.hook.name())
                    || self.filter.matches(info.hook.description())
                    || self.filter.matches(info.hook.language())
                    || self.filter.matches(info.category)
            })
            .collect()
    }

    /// The selected hook.
    pub fn selected_hook(&self) -> Option<crate::app::render::HookInfo<'_>> {
        let hooks = self.filtered_hooks();
        hooks.get(self.hooks.cursor).cloned()
    }

    /// The mirror the pending operation acts on: the one under the cursor.
    pub fn operation_target(&self) -> Option<Slug> {
        self.selected_mirror().map(|mirror| mirror.slug.clone())
    }

    /// Mirrors marked with space, falling back to the one under the cursor.
    pub fn marked_or_selected(&self) -> Vec<Slug> {
        self.selected_mirror()
            .map(|mirror| vec![mirror.slug.clone()])
            .unwrap_or_default()
    }

    pub fn outdated(&self) -> Vec<&MirrorCheck> {
        self.checks
            .values()
            .filter(|check| check.is_outdated())
            .collect()
    }

    /// Move the cursor of the active list, keeping it on screen.
    pub fn move_cursor(&mut self, by: CursorMove, viewport: usize) {
        let (len, filtering_list) = match self.tab {
            Tab::Mirrors => (self.filtered_mirrors().len(), &mut self.mirrors.cursor),
            Tab::Hooks => (self.filtered_hooks().len(), &mut self.hooks.cursor),
            Tab::Doctor => (
                self.doctor.as_ref().map_or(0, Vec::len),
                &mut self.doctor_cursor,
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
}
