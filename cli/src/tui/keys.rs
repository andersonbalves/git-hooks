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
    TabRelease,
    NextTab,
    PrevTab,
    CursorDown,
    CursorUp,
    CursorHome,
    CursorEnd,
    PageDown,
    PageUp,
    ToggleMark,
    OpenDetail,
    CheckSelected,
    CheckAll,
    BumpSelected,
    BumpQueue,
    ShowDiff,
    SyncSelected,
    AddMirror,
    RemoveMirror,
    EditMirror,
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
    /// Release tab: run the suggested step, or read the state again.
    NextStep,
    ReleaseRefresh,
    /// Palette-only workflow actions.
    CommitCatalogChange,
    UndoLastCommit,
    FinalizeBranch,
    GenerateRelease,
}

impl Action {
    /// The key that triggers the action, as shown to the user (`""` for palette-only actions).
    pub fn key(self) -> &'static str {
        match self {
            Self::Quit => "ctrl-q",
            Self::CloseOrClear => "esc",
            Self::Help => "f1",
            Self::Palette => "ctrl-p",
            Self::TabMirrors => "alt-1",
            Self::TabHooks => "alt-2",
            Self::TabDoctor => "alt-3",
            Self::TabRelease => "alt-4",
            Self::NextTab => "tab",
            Self::PrevTab => "shift-tab",
            Self::CursorDown => "↓",
            Self::CursorUp => "↑",
            Self::CursorHome => "home",
            Self::CursorEnd => "end",
            Self::PageDown => "pgdn",
            Self::PageUp => "pgup",
            Self::ToggleMark => "space",
            Self::OpenDetail => "enter",
            Self::CheckSelected => "ctrl-f",
            Self::CheckAll => "ctrl-r",
            Self::BumpSelected => "ctrl-b",
            Self::BumpQueue => "ctrl-a",
            Self::ShowDiff => "ctrl-d",
            Self::SyncSelected => "ctrl-s",
            Self::AddMirror => "ctrl-n",
            Self::RemoveMirror => "ctrl-x",
            Self::EditMirror => "enter",
            Self::EditManifest => "ctrl-e",
            Self::Build => "ctrl-g",
            Self::ThemePicker => "ctrl-t",
            Self::OpenUpstream => "ctrl-o",
            Self::Copy => "ctrl-y",
            Self::DoctorFix => "ctrl-f",
            Self::Collapse => "←",
            Self::Expand => "→",
            Self::DoctorRun | Self::ReleaseRefresh => "ctrl-r",
            Self::NextStep => "enter",
            Self::CommitCatalogChange
            | Self::UndoLastCommit
            | Self::FinalizeBranch
            | Self::GenerateRelease => "",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Quit => "quit",
            Self::CloseOrClear => "back",
            Self::Help => "help",
            Self::Palette => "palette",
            Self::TabMirrors => "mirrors tab",
            Self::TabHooks => "hooks tab",
            Self::TabDoctor => "doctor tab",
            Self::TabRelease => "release tab",
            Self::NextTab => "next tab",
            Self::PrevTab => "previous tab",
            Self::CursorDown => "cursor down",
            Self::CursorUp => "cursor up",
            Self::CursorHome => "cursor to top",
            Self::CursorEnd => "cursor to end",
            Self::PageDown => "page down",
            Self::PageUp => "page up",
            Self::ToggleMark => "toggle",
            Self::OpenDetail => "details",
            Self::CheckSelected => "check selected",
            Self::CheckAll => "check all",
            Self::BumpSelected => "bump",
            Self::BumpQueue => "bump queue",
            Self::ShowDiff => "diff",
            Self::SyncSelected => "sync",
            Self::AddMirror => "install",
            Self::RemoveMirror => "uninstall mirror",
            Self::EditMirror => "edit",
            Self::EditManifest => "edit yaml",
            Self::Build => "build",
            Self::ThemePicker => "theme",
            Self::OpenUpstream => "open url",
            Self::Copy => "copy",
            Self::DoctorFix => "apply fix",
            Self::Collapse => "fold group",
            Self::Expand => "unfold group",
            Self::DoctorRun => "run checks",
            Self::NextStep => "next release step",
            Self::ReleaseRefresh => "refresh",
            Self::CommitCatalogChange => "Commit catalog change",
            Self::UndoLastCommit => "Undo last catalog commit",
            Self::FinalizeBranch => "Finalize branch",
            Self::GenerateRelease => "Generate Release",
        }
    }

    /// Which alias keys also trigger it.
    pub fn aliases(self) -> &'static [&'static str] {
        match self {
            Self::Quit => &["ctrl-c"],
            Self::CursorDown => &["down"],
            Self::CursorUp => &["up"],
            Self::CursorHome => &["home"],
            Self::CursorEnd => &["end"],
            Self::PageDown => &["pgdn"],
            Self::PageUp => &["pgup"],
            _ => &[],
        }
    }

    /// Obvious navigation, secondary keys, and palette-only actions stay out of
    /// the single-line footer so it always fits cleanly.
    pub fn show_in_footer(self) -> bool {
        if self.key().is_empty() {
            return false;
        }
        // Help, palette and quit are pinned by the footer itself.
        !matches!(
            self,
            Self::CursorDown
                | Self::CursorUp
                | Self::CursorHome
                | Self::CursorEnd
                | Self::PageDown
                | Self::PageUp
                | Self::Collapse
                | Self::Expand
                | Self::TabMirrors
                | Self::TabHooks
                | Self::TabDoctor
                | Self::TabRelease
                | Self::NextTab
                | Self::PrevTab
                | Self::CheckSelected
                | Self::EditManifest
                | Self::OpenUpstream
                | Self::ThemePicker
                | Self::Help
                | Self::Palette
                | Self::Quit
        )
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
    Release,
    /// Palette-only release workflow commands.
    Workflow,
    /// Inside overlays: keys that interact with them.
    Overlay,
}

/// The bindings of one context, in display order.
pub fn bindings(context: Context) -> Vec<Action> {
    match context {
        Context::Global => vec![
            Action::NextTab,
            Action::PrevTab,
            Action::TabMirrors,
            Action::TabHooks,
            Action::TabDoctor,
            Action::TabRelease,
            Action::Build,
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
            Action::ToggleMark,
            Action::BumpSelected,
            Action::BumpQueue,
            Action::EditMirror,
            Action::AddMirror,
            Action::CheckAll,
            Action::CheckSelected,
            Action::ShowDiff,
            Action::SyncSelected,
            Action::EditManifest,
            Action::OpenUpstream,
            Action::Copy,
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
            Action::ToggleMark,
            Action::Copy,
        ],
        Context::Doctor => vec![
            Action::CursorDown,
            Action::CursorUp,
            Action::DoctorRun,
            Action::OpenDetail,
            Action::DoctorFix,
        ],
        Context::Release => vec![
            Action::CursorDown,
            Action::CursorUp,
            Action::NextStep,
            Action::ReleaseRefresh,
        ],
        Context::Workflow => vec![
            Action::CommitCatalogChange,
            Action::UndoLastCommit,
            Action::FinalizeBranch,
            Action::GenerateRelease,
        ],
    }
}

/// Every action, for the palette.
pub fn all_actions() -> Vec<Action> {
    Action::iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bump_replaces_update_all_and_workflow_actions_are_palette_only() {
        let keys: Vec<&str> = all_actions().into_iter().map(Action::key).collect();
        assert!(!keys.contains(&"ctrl-u"), "update all is gone");
        assert_eq!(Action::BumpSelected.key(), "ctrl-b");
        for action in bindings(Context::Workflow) {
            assert!(action.key().is_empty());
            assert!(!action.show_in_footer());
        }
        let labels: Vec<&str> = all_actions().into_iter().map(Action::label).collect();
        for expected in [
            "Finalize branch",
            "Generate Release",
            "Commit catalog change",
            "Undo last catalog commit",
        ] {
            assert!(labels.contains(&expected), "{expected} in the palette");
        }
    }
}
