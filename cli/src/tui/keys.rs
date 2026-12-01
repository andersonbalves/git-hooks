//! The key bindings.
//!
//! One registry, used by the footer, the help overlay and the palette, so a
//! key can never be documented differently from what it does. Contexts select
//! which bindings are live; the same `Action` is what the event loop executes.

use strum::{EnumIter, IntoEnumIterator};

/// Everything the interface can do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, EnumIter)]
pub enum Action {
    Quit,
    CloseOrClear,
    Help,
    Palette,
    TabMirrors,
    TabHooks,
    TabDoctor,
    NextTab,
    CursorDown,
    CursorUp,
    CursorHome,
    CursorEnd,
    PageDown,
    PageUp,
    Filter,
    ToggleMark,
    OpenDetail,
    CheckSelected,
    CheckAll,
    UpdateSelected,
    UpdateAllOutdated,
    ShowDiff,
    SyncSelected,
    AddMirror,
    RemoveMirror,
    EditPins,
    EditManifest,
    Build,
    ThemePicker,
    OpenUpstream,
    Copy,
    DoctorFix,
    /// Hooks tab: fold the selected group.
    Collapse,
    /// Hooks tab: unfold the selected group.
    Expand,
    /// Doctor tab: run the checks again.
    DoctorRun,
}

impl Action {
    /// The key that triggers the action, as shown to the user.
    pub fn key(self) -> &'static str {
        match self {
            Self::Quit => "q",
            Self::CloseOrClear => "esc",
            Self::Help => "?",
            Self::Palette => ":",
            Self::TabMirrors => "1",
            Self::TabHooks => "2",
            Self::TabDoctor => "3",
            Self::NextTab => "tab",
            Self::CursorDown => "j/↓",
            Self::CursorUp => "k/↑",
            Self::CursorHome => "home",
            Self::CursorEnd => "G",
            Self::PageDown => "ctrl-d",
            Self::PageUp => "ctrl-u",
            Self::Filter => "/",
            Self::ToggleMark => "space",
            Self::OpenDetail => "enter",
            Self::CheckSelected => "r",
            Self::CheckAll => "R",
            Self::UpdateSelected => "u",
            Self::UpdateAllOutdated => "U",
            Self::ShowDiff => "d",
            Self::SyncSelected => "s",
            Self::AddMirror => "a",
            Self::RemoveMirror => "x",
            Self::EditPins => "p",
            Self::EditManifest => "e",
            Self::Build => "g",
            Self::ThemePicker => "t",
            Self::OpenUpstream => "o",
            Self::Copy => "y",
            Self::DoctorFix => "f",
            Self::Collapse => "h",
            Self::Expand => "l",
            Self::DoctorRun => "r",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Quit => "quit",
            Self::CloseOrClear => "close / clear",
            Self::Help => "help",
            Self::Palette => "command palette",
            Self::TabMirrors => "mirrors tab",
            Self::TabHooks => "hooks tab",
            Self::TabDoctor => "doctor tab",
            Self::NextTab => "next tab",
            Self::CursorDown => "cursor down",
            Self::CursorUp => "cursor up",
            Self::CursorHome => "cursor to top",
            Self::CursorEnd => "cursor to end",
            Self::PageDown => "half page down",
            Self::PageUp => "half page up",
            Self::Filter => "filter",
            Self::ToggleMark => "mark / unmark",
            Self::OpenDetail => "open details",
            Self::CheckSelected => "check for updates",
            Self::CheckAll => "check everything",
            Self::UpdateSelected => "update this mirror",
            Self::UpdateAllOutdated => "update every outdated mirror",
            Self::ShowDiff => "see what changed upstream",
            Self::SyncSelected => "re-download verbatim files",
            Self::AddMirror => "add a mirror",
            Self::RemoveMirror => "remove this mirror",
            Self::EditPins => "edit pins",
            Self::EditManifest => "edit mirrors.yaml in $EDITOR",
            Self::Build => "generate the catalog files",
            Self::ThemePicker => "pick a theme",
            Self::OpenUpstream => "open the upstream in a browser",
            Self::Copy => "copy to clipboard",
            Self::DoctorFix => "apply the available fix",
            Self::Collapse => "fold the selected group",
            Self::Expand => "unfold the selected group",
            Self::DoctorRun => "run the checks again",
        }
    }

    /// Which keys trigger it. Two names for the same action (vim and arrows)
    /// share one entry in the help.
    pub fn aliases(self) -> &'static [&'static str] {
        match self {
            Self::CursorDown => &["j", "down"],
            Self::CursorUp => &["k", "up"],
            Self::CursorHome => &["home"],
            Self::PageDown => &["ctrl-d"],
            Self::PageUp => &["ctrl-u"],
            _ => &[],
        }
    }
}

/// Where a binding is live. The footer and the help group by context.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Context {
    /// Always live, whatever is open.
    Global,
    Mirrors,
    Hooks,
    Doctor,
    /// Inside overlays: keys that interact with them.
    Overlay,
}

/// The bindings of one context, in display order.
pub fn bindings(context: Context) -> Vec<Action> {
    match context {
        Context::Global => vec![
            Action::TabMirrors,
            Action::TabHooks,
            Action::TabDoctor,
            Action::NextTab,
            Action::Help,
            Action::Palette,
            Action::ThemePicker,
            Action::Quit,
        ],
        Context::Overlay => vec![
            Action::CloseOrClear,
            Action::CursorDown,
            Action::CursorUp,
            Action::ToggleMark,
            Action::OpenDetail,
        ],
        Context::Mirrors => vec![
            Action::CursorDown,
            Action::CursorUp,
            Action::CursorHome,
            Action::CursorEnd,
            Action::PageDown,
            Action::PageUp,
            Action::Filter,
            Action::ToggleMark,
            Action::CheckSelected,
            Action::CheckAll,
            Action::UpdateSelected,
            Action::UpdateAllOutdated,
            Action::ShowDiff,
            Action::SyncSelected,
            Action::AddMirror,
            Action::RemoveMirror,
            Action::EditPins,
            Action::EditManifest,
            Action::OpenUpstream,
            Action::Copy,
            Action::Build,
        ],
        Context::Hooks => vec![
            Action::CursorDown,
            Action::CursorUp,
            Action::CursorHome,
            Action::CursorEnd,
            Action::PageDown,
            Action::PageUp,
            Action::Collapse,
            Action::Expand,
            Action::Filter,
            Action::ToggleMark,
            Action::Copy,
        ],
        Context::Doctor => vec![
            Action::CursorDown,
            Action::CursorUp,
            Action::DoctorRun,
            Action::OpenDetail,
            Action::DoctorFix,
            Action::Build,
        ],
    }
}

/// Every action, for the palette.
pub fn all_actions() -> Vec<Action> {
    Action::iter().collect()
}
