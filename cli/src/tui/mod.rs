//! The interactive interface: event loop, action dispatch and background
//! operations.
//!
//! The pattern is a small Elm loop: state (`App`), messages (`Message`), and
//! `update` applying a message and starting effects. Views are pure.

pub mod keys;
mod queue;
mod release;
pub mod state;
pub mod views;

use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use chrono::Local;
use ratatui::Terminal;
use ratatui::crossterm::event::{KeyCode, KeyModifiers};

use crate::app::{commit_flow, release_flow};
use crate::domain::check::Decision;
use crate::domain::finding::Severity;
use crate::domain::ids::Slug;
use crate::domain::ids::{Category, HookId, RefName};
use crate::domain::manifest::{PinValue, Pins};
use crate::domain::release::{CatalogCommit, is_work_branch};
use crate::infra::git::{GitCli, GitOps};
use crate::infra::github::{GhApi, GitHubApi};
use crate::infra::http::Http;
use crate::infra::paths;
use crate::infra::user_config::UserConfig;
use crate::theme::{ColorKey, Theme};
use crate::tui::keys::Action;
use crate::tui::state::Input;
use crate::tui::state::{
    App, BumpToggle, Busy, CursorMove, Message, OpResult, Overlay, PendingAction, Tab, WizardStep,
    WizardTarget,
};

/// Runs the interface until the user quits.
pub fn run(
    root: PathBuf,
    theme: Theme,
    symbols: crate::infra::user_config::Symbols,
) -> Result<(), String> {
    let result = event_loop(root, theme, symbols);
    ratatui::restore();
    result
}

/// Renders one frame into a file, without a terminal (`--dump-frame`).
pub fn dump_frame(
    root: PathBuf,
    theme: Theme,
    path: &std::path::Path,
    tab: Option<&str>,
) -> Result<(), String> {
    let mut app = App::new(
        root.clone(),
        theme,
        crate::infra::user_config::Symbols::Unicode,
    );
    app.reload()?;
    app.check_cache = paths::check_cache_path(&root);
    app.now = Local::now().timestamp();
    app.load_remembered_checks();
    app.fold_categories();
    refresh_git_state(&mut app);
    app.viewport = 30;
    match tab {
        Some("hooks") => app.tab = Tab::Hooks,
        Some("doctor") => {
            app.tab = Tab::Doctor;
            app.doctor = Some(crate::app::doctor::run(
                &root,
                app.catalog.as_ref().expect("catalog loaded"),
            ));
        }
        Some("release") => {
            app.tab = Tab::Release;
            app.release = Some(release_flow::overview(
                &root,
                Local::now().date_naive(),
                &GitCli,
                &GhApi,
            )?);
        }
        _ => {}
    }
    // `TestBackend::new` cannot fail (its error type is `!`).
    let mut terminal = Terminal::new(ratatui::backend::TestBackend::new(120, 38)).unwrap();
    // The test backend cannot fail, so the result carries no information.
    let _ = terminal.draw(|frame| views::draw(frame, &mut app, 0));
    let buffer = terminal.backend().buffer();
    let mut out = String::new();
    for y in 0..buffer.area.height {
        for x in 0..buffer.area.width {
            out.push_str(buffer[(x, y)].symbol());
        }
        out.push('\n');
    }
    std::fs::write(path, out).map_err(|error| error.to_string())?;
    Ok(())
}

fn event_loop(
    root: PathBuf,
    theme: Theme,
    symbols: crate::infra::user_config::Symbols,
) -> Result<(), String> {
    let mut terminal = ratatui::try_init().map_err(|error| error.to_string())?;
    let (sender, receiver) = mpsc::channel::<Message>();
    state::spawn_key_reader(sender.clone());

    let mut app = App::new(root.clone(), theme, symbols);
    app.reload()?;
    app.check_cache = paths::check_cache_path(&root);
    app.now = Local::now().timestamp();
    app.load_remembered_checks();
    app.fold_categories();
    refresh_git_state(&mut app);
    release::find_open_pr(&app, &sender);
    app.log_line(format!(
        "{} mirrors loaded; ctrl-r checks upstream, ctrl-b bumps selected, f1 shows keys",
        app.catalog
            .as_ref()
            .map_or(0, |catalog| catalog.mirrors.len())
    ));

    loop {
        app.now = Local::now().timestamp();
        app.viewport = terminal
            .size()
            .map(|size| size.height as usize)
            .unwrap_or(30);
        let spinner =
            app.busy
                .as_ref()
                .map_or(0, |busy| busy.started.elapsed().as_millis() / 80) as usize;
        terminal
            .draw(|frame| views::draw(frame, &mut app, spinner))
            .map_err(|error| error.to_string())?;

        let wait = match app.busy {
            Some(_) => Duration::from_millis(80),
            None => {
                // Idle: the key reader blocks on `read()`, so a timeout here
                // is only the redraw cadence for the spinner.
                Duration::from_millis(250)
            }
        };
        match receiver.recv_timeout(wait) {
            Ok(message) => update(&mut app, message, &sender),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
        if app.should_quit {
            return Ok(());
        }
        // The editor runs outside the alternate screen; the loop recreates
        // its own terminal afterwards, which is why it owns it.
        if let Some(path) = app.editor_request.take() {
            ratatui::restore();
            let editor = std::env::var_os("EDITOR").or_else(|| std::env::var_os("VISUAL"));
            match editor {
                Some(editor) => {
                    let _ = std::process::Command::new(editor).arg(&path).status();
                    if let Err(error) = app.reload() {
                        app.log_line(error);
                    }
                    refresh_git_state(&mut app);
                    app.log_line("mirrors.yaml edited");
                }
                None => notify(&mut app, ColorKey::Warning, "set $EDITOR to use this"),
            }
            terminal = ratatui::try_init().map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

/// Applies one message to the state.
fn update(app: &mut App, message: Message, sender: &mpsc::Sender<Message>) {
    match message {
        Message::Key(key) => handle_key(app, key, sender),
        Message::Resized => {}
        Message::Progress(line) => {
            app.log_line(&line);
            if let Some(busy) = &mut app.busy {
                busy.label = line.chars().take(50).collect();
            }
        }
        Message::Checks(checks) => {
            for check in &checks {
                let symbol = match check.is_outdated() {
                    true => "update available",
                    false => match &check.status {
                        Decision::UpToDate => "up to date",
                        Decision::Unreachable { .. } => "unreachable",
                        Decision::UpdateAvailable { .. } => "update available",
                    },
                };
                app.log_line(format!("{}: {symbol}", check.slug));
            }
            app.record_checks(checks);
        }
        Message::DoctorFindings(findings) => {
            let count = findings.len();
            app.doctor = Some(findings);
            app.doctor_cursor = 0;
            app.doctor_offset = 0;
            app.log_line(format!("doctor: {count} findings"));
        }
        Message::Text { title, lines } => {
            push_overlay(
                app,
                Overlay::Reader {
                    title,
                    lines,
                    scroll: 0,
                },
            );
        }
        Message::BumpReady { slug, check, tags } => {
            app.record_checks(vec![check.clone()]);
            open_bump_from_check(app, slug, &check, tags);
        }
        Message::TagsLoaded { slug, options } => {
            if options.is_empty() {
                notify(app, ColorKey::Info, "no upstream tags found");
            } else {
                push_overlay(
                    app,
                    Overlay::Wizard {
                        slug,
                        step: WizardStep::Target { options, cursor: 0 },
                    },
                );
            }
        }
        Message::PrPreviewReady(plan) => {
            let header = match &plan.existing_pr {
                Some(pr) => format!("action: update existing PR #{} ({})", pr.number, pr.url),
                None => "action: push branch & open new PR -> main".to_string(),
            };
            let mut lines = vec![
                format!("branch: {}", plan.branch),
                format!("title:  {}", plan.title),
                header,
                String::new(),
            ];
            lines.extend(plan.body.lines().map(str::to_string));
            app.overlay = Overlay::Confirm {
                title: format!("Finalize branch `{}`", plan.branch),
                lines,
                scroll: 0,
                action: PendingAction::FinalizeBranch(plan),
            };
        }
        Message::OpenPrsLoaded(prs) => {
            if prs.is_empty() {
                notify(
                    app,
                    ColorKey::Info,
                    "no open pull requests targeting `main`",
                );
            } else {
                app.overlay = Overlay::PrPicker { prs, cursor: 0 };
            }
        }
        Message::ReleasePreviewReady(plan) => {
            let mut lines = vec![
                format!(
                    "PR:      #{} (`{}` by @{})",
                    plan.pr.number, plan.pr.head_ref, plan.pr.author
                ),
                format!("version: {}", plan.version),
                match &plan.merged_sha {
                    Some(_) => "resume:  PR already merged; publishes the missing tag and release"
                        .to_string(),
                    None => format!("commit:  chore(release): {}", plan.version),
                },
                String::new(),
            ];
            lines.extend(plan.changelog_section.lines().map(str::to_string));
            app.overlay = Overlay::Confirm {
                title: format!("Generate Release {}", plan.version),
                lines,
                scroll: 0,
                action: PendingAction::GenerateRelease(plan),
            };
        }
        Message::BumpQueueReady => queue::review(app),
        Message::ReleaseOverview { generation, result } => {
            release::receive(app, generation, result)
        }
        Message::PrUpdated(pr_num) => {
            app.open_pr_number = pr_num;
        }
        Message::Done(result) => finish_operation(app, result, sender),
    }
}

fn handle_key(
    app: &mut App,
    key: ratatui::crossterm::event::KeyEvent,
    sender: &mpsc::Sender<Message>,
) {
    // Typing into a dialog eats everything but its keys.
    if dialog_key(app, &key, sender) {
        return;
    }

    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let alt = key.modifiers.contains(KeyModifiers::ALT);

    if !ctrl
        && !alt
        && matches!(key.code, KeyCode::Char('v') | KeyCode::Char('V'))
        && matches!(
            app.overlay,
            Overlay::Wizard {
                step: WizardStep::Preview { .. },
                ..
            }
        )
    {
        switch_preview_to_tag_picker(app, sender);
        return;
    }

    if let Some(action) = match key.code {
        KeyCode::F(1) => Some(Action::Help),
        KeyCode::Char(character) if ctrl => ctrl_action(app, character.to_ascii_lowercase()),
        KeyCode::Char(character) if alt => alt_action(character),
        KeyCode::Char(' ') => match &app.overlay {
            Overlay::None => Some(Action::ToggleMark),
            Overlay::Wizard {
                step: WizardStep::Preview { .. },
                ..
            }
            | Overlay::BumpQueue { .. } => Some(Action::ToggleMark),
            _ => None,
        },
        KeyCode::Char(character)
            if matches!(app.overlay, Overlay::None)
                && matches!(app.tab, Tab::Mirrors | Tab::Hooks) =>
        {
            app.filter.push(character);
            app.clamp_cursors();
            return;
        }
        KeyCode::Backspace
            if matches!(app.overlay, Overlay::None)
                && matches!(app.tab, Tab::Mirrors | Tab::Hooks) =>
        {
            if !app.filter.text.is_empty() {
                app.filter.pop();
                app.clamp_cursors();
            }
            return;
        }
        KeyCode::Up => Some(Action::CursorUp),
        KeyCode::Down => Some(Action::CursorDown),
        KeyCode::Left if matches!(app.overlay, Overlay::None) && app.tab == Tab::Hooks => {
            Some(Action::Collapse)
        }
        KeyCode::Right if matches!(app.overlay, Overlay::None) && app.tab == Tab::Hooks => {
            Some(Action::Expand)
        }
        KeyCode::Home => Some(Action::CursorHome),
        KeyCode::End => Some(Action::CursorEnd),
        KeyCode::PageDown => Some(Action::PageDown),
        KeyCode::PageUp => Some(Action::PageUp),
        KeyCode::Tab => Some(Action::NextTab),
        KeyCode::BackTab => Some(Action::PrevTab),
        KeyCode::Enter => Some(Action::OpenDetail),
        KeyCode::Esc => Some(Action::CloseOrClear),
        _ => None,
    } {
        execute(app, action, sender);
    }
}

/// `Ctrl+<letter>` bindings, global and tab-scoped.
fn ctrl_action(app: &App, lower: char) -> Option<Action> {
    match lower {
        'c' | 'q' => Some(Action::Quit),
        'p' => Some(Action::Palette),
        't' => Some(Action::ThemePicker),
        'd' if matches!(app.overlay, Overlay::BumpQueue { .. }) => Some(Action::ShowDiff),
        _ if !matches!(app.overlay, Overlay::None) => None,
        'g' => Some(Action::Build),
        _ => match (app.tab, lower) {
            (Tab::Mirrors, 'n') => Some(Action::AddMirror),
            (Tab::Mirrors, 'x') => Some(Action::RemoveMirror),
            (Tab::Mirrors, 'r') => Some(Action::CheckAll),
            (Tab::Mirrors, 'f') => Some(Action::CheckSelected),
            (Tab::Mirrors, 'b') => Some(Action::BumpSelected),
            (Tab::Mirrors, 'a') => Some(Action::BumpQueue),
            (Tab::Mirrors, 'd') => Some(Action::ShowDiff),
            (Tab::Mirrors, 's') => Some(Action::SyncSelected),
            (Tab::Mirrors, 'e') => Some(Action::EditManifest),
            (Tab::Mirrors, 'o') => Some(Action::OpenUpstream),
            (Tab::Mirrors | Tab::Hooks, 'y') => Some(Action::Copy),
            (Tab::Doctor, 'r') => Some(Action::DoctorRun),
            (Tab::Doctor, 'f') => Some(Action::DoctorFix),
            (Tab::Release, 'r') => Some(Action::ReleaseRefresh),
            _ => None,
        },
    }
}

/// `Alt+<digit>` direct tab jumps.
fn alt_action(character: char) -> Option<Action> {
    match character {
        '1' => Some(Action::TabMirrors),
        '2' => Some(Action::TabHooks),
        '3' => Some(Action::TabDoctor),
        '4' => Some(Action::TabRelease),
        _ => None,
    }
}

/// Runs one action against the current state.
fn execute(app: &mut App, action: Action, sender: &mpsc::Sender<Message>) {
    match action {
        Action::Quit => app.should_quit = true,
        Action::CloseOrClear => go_back(app),
        Action::Help => {
            app.overlay_stack.clear();
            app.overlay = Overlay::Help;
        }
        Action::Palette => {
            app.overlay_stack.clear();
            app.overlay = Overlay::Palette {
                query: String::new(),
                cursor: 0,
            };
        }
        Action::TabMirrors => open_tab(app, Tab::Mirrors, sender),
        Action::TabHooks => open_tab(app, Tab::Hooks, sender),
        Action::TabDoctor => open_tab(app, Tab::Doctor, sender),
        Action::TabRelease => open_tab(app, Tab::Release, sender),
        Action::NextTab => step_tab(app, 1, sender),
        Action::PrevTab => step_tab(app, Tab::ALL.len() - 1, sender),
        Action::CursorDown => move_or_scroll(app, CursorMove::Next),
        Action::CursorUp => move_or_scroll(app, CursorMove::Previous),
        Action::CursorHome => move_or_scroll(app, CursorMove::Home),
        Action::CursorEnd => move_or_scroll(app, CursorMove::End),
        Action::PageDown => move_or_scroll(app, CursorMove::HalfDown),
        Action::PageUp => move_or_scroll(app, CursorMove::HalfUp),
        Action::ToggleMark => handle_toggle(app, sender),
        Action::OpenDetail => open_detail(app, sender),
        Action::CheckSelected => {
            if let Some(slug) = app.operation_target() {
                start_check(app, sender, vec![slug]);
            }
        }
        Action::CheckAll => {
            let slugs = app
                .catalog
                .as_ref()
                .map(|catalog| {
                    catalog
                        .mirrors
                        .iter()
                        .filter(|m| m.entry.enabled)
                        .map(|m| m.slug.clone())
                        .collect()
                })
                .unwrap_or_default();
            start_check(app, sender, slugs);
        }
        Action::BumpSelected => start_bump_fast_path(app, sender),
        Action::BumpQueue => queue::start(app, sender),
        Action::NextStep => release::run_next_step(app, sender),
        Action::ReleaseRefresh => release::refresh(app, sender),
        Action::ShowDiff => start_diff(app, sender),
        Action::SyncSelected => {
            let Some(slug) = app.operation_target() else {
                return;
            };
            let Some(mirror) = app.catalog.as_ref().and_then(|c| c.mirror(&slug)) else {
                return;
            };
            if !mirror.entry.enabled {
                notify(
                    app,
                    ColorKey::Info,
                    "mirror is disabled: press space to enable it first",
                );
                return;
            }
            app.overlay = Overlay::Confirm {
                title: format!("sync {slug}"),
                lines: vec![
                    format!("re-downloads the verbatim files at `{}`", mirror.reference),
                    "and commits if lock checksums changed.".to_string(),
                ],
                scroll: 0,
                action: PendingAction::Sync(slug),
            };
        }
        Action::AddMirror => {
            app.overlay = Overlay::AddDialog {
                slug: crate::tui::state::Input::default(),
                category: crate::tui::state::Input::default(),
                reference: crate::tui::state::Input::default(),
                focus: 0,
                error: None,
            };
        }
        Action::RemoveMirror => {
            if let Some(slug) = app.operation_target() {
                open_uninstall_confirm(app, slug);
            }
        }
        Action::EditMirror => match open_mirror_editor(app) {
            Ok(()) => {}
            Err(message) => notify(app, ColorKey::Warning, &message),
        },
        Action::EditManifest => edit_manifest(app),
        Action::Build => start_build(app, sender),
        Action::ThemePicker => {
            app.overlay = Overlay::ThemePicker {
                names: theme_names(),
                cursor: 0,
                original: app.theme.clone(),
            };
        }
        Action::OpenUpstream => {
            if let Some(mirror) = app.selected_mirror() {
                let url = mirror.entry.upstream_url(&mirror.slug);
                match open::that(&url) {
                    Ok(()) => app.log_line(format!("opened {url}")),
                    Err(error) => notify(app, ColorKey::Error, &format!("open: {error}")),
                }
            }
        }
        Action::Copy => copy_selection(app),
        Action::DoctorFix => start_doctor_fix(app, sender),
        Action::DoctorRun => start_doctor(app, sender),
        Action::Collapse => app.collapse_selected(),
        Action::Expand => app.expand_selected(),
        Action::CommitCatalogChange => open_commit_catalog_confirm(app),
        Action::UndoLastCommit => open_undo_confirm(app),
        Action::FinalizeBranch => start_finalize_branch(app, sender),
        Action::GenerateRelease => start_generate_release(app, sender),
    }
}

fn move_or_scroll(app: &mut App, by: CursorMove) {
    match &mut app.overlay {
        Overlay::Reader { lines, scroll, .. } | Overlay::Confirm { lines, scroll, .. } => {
            let max_scroll = lines.len().saturating_sub(1);
            let half = (app.viewport.max(2) / 2) as isize;
            let next = match by {
                CursorMove::Next => (*scroll as isize + 1).min(max_scroll as isize),
                CursorMove::Previous => *scroll as isize - 1,
                CursorMove::Home => 0,
                CursorMove::End => max_scroll as isize,
                CursorMove::HalfDown => (*scroll as isize + half).min(max_scroll as isize),
                CursorMove::HalfUp => *scroll as isize - half,
            };
            *scroll = next.max(0) as usize;
            return;
        }
        Overlay::BumpQueue { items, cursor } => {
            let max = items.len().saturating_sub(1);
            *cursor = match by {
                CursorMove::Next => (*cursor + 1).min(max),
                CursorMove::Previous => cursor.saturating_sub(1),
                CursorMove::HalfDown => (*cursor + 10).min(max),
                CursorMove::HalfUp => cursor.saturating_sub(10),
                CursorMove::Home => 0,
                CursorMove::End => max,
            };
            return;
        }
        Overlay::PrPicker { prs, cursor } => {
            let max = prs.len().saturating_sub(1);
            *cursor = match by {
                CursorMove::Next | CursorMove::HalfDown => (*cursor + 1).min(max),
                CursorMove::Previous | CursorMove::HalfUp => cursor.saturating_sub(1),
                CursorMove::Home => 0,
                CursorMove::End => max,
            };
            return;
        }
        Overlay::ThemePicker { names, cursor, .. } => {
            let max = names.len().saturating_sub(1);
            *cursor = match by {
                CursorMove::Next | CursorMove::HalfDown => (*cursor + 1).min(max),
                CursorMove::Previous | CursorMove::HalfUp => cursor.saturating_sub(1),
                CursorMove::Home => 0,
                CursorMove::End => max,
            };
            if let Some(name) = names.get(*cursor).cloned()
                && let Ok(theme) = Theme::resolve(
                    Some(&name),
                    &UserConfig::default(),
                    paths::themes_dir().as_deref(),
                )
            {
                app.theme = theme;
            }
            return;
        }
        Overlay::Wizard {
            step: WizardStep::Target { options, cursor },
            ..
        } => {
            let max = options.len().saturating_sub(1);
            *cursor = match by {
                CursorMove::Next | CursorMove::HalfDown => (*cursor + 1).min(max),
                CursorMove::Previous | CursorMove::HalfUp => cursor.saturating_sub(1),
                CursorMove::Home => 0,
                CursorMove::End => max,
            };
            return;
        }
        Overlay::Wizard {
            step: WizardStep::Preview { bumps, .. },
            ..
        } => {
            let max = bumps.len().saturating_sub(1);
            app.wizard_cursor = match by {
                CursorMove::Next | CursorMove::HalfDown => (app.wizard_cursor + 1).min(max),
                CursorMove::Previous | CursorMove::HalfUp => app.wizard_cursor.saturating_sub(1),
                CursorMove::Home => 0,
                CursorMove::End => max,
            };
            return;
        }
        _ => {}
    }
    app.move_cursor(by, app.viewport);
}

const NOTICE_WIDTH: usize = 70;

/// Shows the first line in the title bar. An error that does not fit there
/// opens in the reader, so its cause is never cut off.
fn notify(app: &mut App, key: ColorKey, message: &str) {
    let first = message.lines().next().unwrap_or_default();
    let cut = message.trim_end() != first || first.chars().count() > NOTICE_WIDTH;
    let mut notice: String = first.chars().take(NOTICE_WIDTH).collect();
    if cut {
        notice.push('…');
    }
    app.notice = Some((notice, key));
    app.log_line(first);
    if cut && key == ColorKey::Error {
        push_overlay(
            app,
            Overlay::Reader {
                title: "error".to_string(),
                lines: message.lines().map(str::to_string).collect(),
                scroll: 0,
            },
        );
    }
}

/// A deferred commit still needs the user, so it reports like an error.
fn settle(outcome: commit_flow::MutationOutcome) -> Result<String, String> {
    match outcome {
        commit_flow::MutationOutcome::Deferred { .. } => Err(outcome.display_summary()),
        _ => Ok(outcome.display_summary()),
    }
}

fn reset_overlays(app: &mut App) {
    if let Overlay::ThemePicker { original, .. } = &app.overlay {
        app.theme = original.clone();
    }
    app.overlay = Overlay::None;
    app.overlay_stack.clear();
}

/// Steps back one level: nested modal → previous modal → tab → clear filter.
fn go_back(app: &mut App) {
    match &app.overlay {
        Overlay::None => {
            if matches!(app.tab, Tab::Mirrors | Tab::Hooks) && !app.filter.text.is_empty() {
                app.filter.clear();
                app.clamp_cursors();
            } else if let Some(cancel) = &app.cancel {
                cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                notify(app, ColorKey::Info, "stopping after the current mirror");
            }
        }
        Overlay::ThemePicker { original, .. } => {
            app.theme = original.clone();
            app.overlay = app.overlay_stack.pop().unwrap_or(Overlay::None);
        }
        _ => {
            app.overlay = app.overlay_stack.pop().unwrap_or(Overlay::None);
        }
    }
}

fn push_overlay(app: &mut App, next: Overlay) {
    let current = std::mem::replace(&mut app.overlay, next);
    if !matches!(current, Overlay::None) {
        app.overlay_stack.push(current);
    }
}

fn open_uninstall_confirm(app: &mut App, slug: Slug) {
    let Some(mirror) = app.catalog.as_ref().and_then(|c| c.mirror(&slug)) else {
        return;
    };
    let dir = mirror.dir.clone();
    push_overlay(
        app,
        Overlay::Confirm {
            title: format!("uninstall {slug}"),
            lines: vec![
                "deletes the entry permanently from mirrors.yaml,".to_string(),
                format!("deletes {dir}/, regenerates the catalog and commits."),
            ],
            scroll: 0,
            action: PendingAction::RemoveMirror(slug),
        },
    );
}

fn handle_toggle(app: &mut App, sender: &mpsc::Sender<Message>) {
    if !matches!(app.overlay, Overlay::None) {
        toggle_in_overlay(app);
        return;
    }
    match app.tab {
        Tab::Mirrors => {
            if app.busy.is_some() {
                notify(app, ColorKey::Warning, "an operation is already running");
                return;
            }
            let Some(mirror) = app.selected_mirror().cloned() else {
                return;
            };
            let Some(catalog) = app.catalog.clone() else {
                return;
            };
            let slug = mirror.slug;
            match !mirror.entry.enabled {
                true => {
                    let root = app.root.clone();
                    run_op(
                        app,
                        sender,
                        format!("enabling {slug}"),
                        true,
                        move |progress| {
                            commit_flow::enable_and_commit(
                                &root,
                                &catalog,
                                &slug,
                                Local::now().date_naive(),
                                &Default::default(),
                                &Http,
                                &GhApi,
                                &GitCli,
                                &mut |line| progress.progress(line),
                            )
                            .and_then(settle)
                        },
                    );
                }
                false => {
                    app.overlay = Overlay::Confirm {
                        title: format!("disable {slug}"),
                        lines: vec![
                            format!("deletes the local files in {}/,", mirror.dir),
                            "keeps the mirrors.yaml entry, regenerates the catalog and commits."
                                .to_string(),
                        ],
                        scroll: 0,
                        action: PendingAction::DisableMirror(slug),
                    };
                }
            }
        }
        Tab::Hooks => {
            if app.busy.is_some() {
                notify(app, ColorKey::Warning, "an operation is already running");
                return;
            }
            let Some(toggle) = app.hooks_toggle_targets() else {
                return;
            };
            let Some(catalog) = app.catalog.clone() else {
                return;
            };
            let root = app.root.clone();
            let label = match toggle.enabled {
                true => "enabling hooks",
                false => "disabling hooks",
            };
            run_op(app, sender, label, true, move |_progress| {
                commit_flow::toggle_hooks_and_commit(
                    &root,
                    &catalog,
                    &toggle.targets,
                    toggle.enabled,
                    Local::now().date_naive(),
                    &GitCli,
                )
                .and_then(settle)
            });
        }
        Tab::Doctor | Tab::Release => {}
    }
}

fn toggle_in_overlay(app: &mut App) {
    if let Overlay::BumpQueue { items, cursor } = &mut app.overlay {
        if let Some((_, accepted)) = items.get_mut(*cursor) {
            *accepted = !*accepted;
        }
        return;
    }
    let in_preview = matches!(
        &app.overlay,
        Overlay::Wizard {
            step: WizardStep::Preview { .. },
            ..
        }
    );
    if in_preview {
        let Overlay::Wizard { step, .. } = &mut app.overlay else {
            return;
        };
        let WizardStep::Preview { bumps, .. } = step else {
            return;
        };
        let index = app.wizard_cursor.min(bumps.len().saturating_sub(1));
        if let Some(bump) = bumps.get_mut(index) {
            bump.accepted = !bump.accepted;
        }
    }
}

fn open_detail(app: &mut App, sender: &mpsc::Sender<Message>) {
    // Tab-local behavior when nothing is open: mirrors open their editor, hooks
    // groups fold, doctor findings open their full detail.
    if matches!(app.overlay, Overlay::None) {
        match app.tab {
            Tab::Mirrors => {
                if let Err(message) = open_mirror_editor(app) {
                    notify(app, ColorKey::Warning, &message);
                }
                return;
            }
            Tab::Hooks => {
                if let Some(crate::tui::state::HooksRow::Group { .. }) = app.selected_tree_row() {
                    app.toggle_fold();
                }
                return;
            }
            Tab::Release => {
                release::run_next_step(app, sender);
                return;
            }
            Tab::Doctor => {
                let detail = app
                    .doctor
                    .as_ref()
                    .and_then(|findings| findings.get(app.doctor_cursor))
                    .map(|finding| (finding.subject.to_string(), views::finding_detail(finding)));
                if let Some((title, lines)) = detail {
                    app.overlay = Overlay::Reader {
                        title,
                        lines,
                        scroll: 0,
                    };
                }
                return;
            }
        }
    }

    match &app.overlay {
        Overlay::Palette { query, cursor } => {
            let matches: Vec<Action> = keys::all_actions()
                .into_iter()
                .filter(|action| {
                    let hay = format!("{} {}", action.key(), action.label()).to_lowercase();
                    query.is_empty() || hay.contains(&query.to_lowercase())
                })
                .collect();
            let cursor = (*cursor).min(matches.len().saturating_sub(1));
            if let Some(action) = matches.get(cursor).copied() {
                app.overlay = Overlay::None;
                execute(app, action, sender);
            }
        }
        Overlay::ThemePicker { names, cursor, .. } => {
            if let Some(name) = names.get(*cursor) {
                match Theme::resolve(
                    Some(name),
                    &UserConfig::default(),
                    paths::themes_dir().as_deref(),
                ) {
                    Ok(theme) => {
                        app.theme = theme;
                        persist_theme(name);
                        app.log_line(format!("theme set to {name} in config.toml"));
                    }
                    Err(error) => app.log_line(error.to_string()),
                }
            }
            app.overlay = Overlay::None;
        }
        Overlay::Wizard {
            slug,
            step: WizardStep::Target { options, cursor },
        } => {
            let chosen = options.get(*cursor).cloned();
            let all_targets = options.clone();
            if let Some(option) = chosen {
                if let Some(step) = preview_step(app, slug, &option, all_targets) {
                    let slug = slug.clone();
                    app.overlay = Overlay::Wizard { slug, step };
                    app.overlay_stack.clear();
                } else {
                    app.overlay = Overlay::None;
                    app.overlay_stack.clear();
                }
            }
        }
        Overlay::Wizard {
            slug,
            step: WizardStep::Preview { target, bumps, .. },
        } => {
            let pins_after = match bumps.is_empty() {
                true => None,
                false => app
                    .catalog
                    .as_ref()
                    .and_then(|catalog| catalog.mirror(slug))
                    .map(|mirror| {
                        let mut pins = mirror.entry.pins.clone();
                        for bump in bumps.iter().filter(|bump| bump.accepted) {
                            let value = match bump.to.as_slice() {
                                [one] => crate::domain::manifest::PinValue::One(one.clone()),
                                _ => crate::domain::manifest::PinValue::Many(bump.to.clone()),
                            };
                            pins.insert(bump.hook.clone(), value);
                        }
                        pins
                    }),
            };
            let pending = PendingAction::ApplyUpdate {
                slug: slug.clone(),
                target: target.clone(),
                pins_after,
            };
            app.overlay = Overlay::None;
            app.overlay_stack.clear();
            run_pending(app, pending, sender);
        }
        Overlay::PrPicker { prs, cursor } => {
            if let Some(pr_number) = prs.get(*cursor).map(|pr| pr.number) {
                app.overlay = Overlay::None;
                app.overlay_stack.clear();
                start_release_preview(app, sender, pr_number);
            }
        }
        Overlay::BumpQueue { .. } if app.busy.is_some() => {
            notify(app, ColorKey::Warning, "an operation is already running");
        }
        Overlay::BumpQueue { items, .. } => {
            let plans = queue::accepted(items);
            app.overlay = Overlay::None;
            app.overlay_stack.clear();
            queue::run(app, sender, plans);
        }
        Overlay::Confirm { action, .. } => {
            let pending = action.clone();
            app.overlay = Overlay::None;
            app.overlay_stack.clear();
            run_pending(app, pending, sender);
        }
        _ => {}
    }
}

/// Builds the fast-path preview step from a chosen target.
fn preview_step(
    app: &App,
    slug: &Slug,
    option: &WizardTarget,
    all_targets: Vec<WizardTarget>,
) -> Option<WizardStep> {
    let mirror = app.catalog.as_ref()?.mirror(slug)?;
    let bumps =
        crate::domain::pins::PinBump::propose(&mirror.entry.pins, &mirror.reference, &option.name);
    let commit_subject = match mirror.reference != option.name {
        true => match (
            RefName::parse(&mirror.reference),
            RefName::parse(&option.name),
        ) {
            (Ok(from), Ok(to)) => CatalogCommit::MirrorBump {
                slug: slug.clone(),
                from,
                to,
            }
            .subject(),
            _ => format!(
                "feat(mirror): bump {slug} from {} to {}",
                mirror.reference, option.name
            ),
        },
        false => CatalogCommit::MirrorConfigure {
            slug: slug.clone(),
            detail: "sync".to_string(),
        }
        .subject(),
    };
    let warnings = vec![
        "if upstream added unpinned hooks, files stay on feat/YYYYMMDD for `commit`.".to_string(),
    ];
    Some(WizardStep::Preview {
        target: option.name.clone(),
        target_commit: option.commit.clone(),
        commit_subject,
        bumps: bumps
            .into_iter()
            .map(|bump| BumpToggle {
                hook: bump.hook,
                from: bump.from.to_list(),
                to: bump.to.to_list(),
                accepted: true,
            })
            .collect(),
        warnings,
        all_targets,
    })
}

fn run_pending(app: &mut App, pending: PendingAction, sender: &mpsc::Sender<Message>) {
    match pending {
        PendingAction::RemoveMirror(slug) => {
            let Some(catalog) = app.catalog.clone() else {
                return;
            };
            let root = app.root.clone();
            run_op(
                app,
                sender,
                format!("uninstalling {slug}"),
                true,
                move |_progress| {
                    commit_flow::remove_and_commit(
                        &root,
                        &catalog,
                        &slug,
                        Local::now().date_naive(),
                        &GitCli,
                    )
                    .and_then(settle)
                },
            );
        }
        PendingAction::DisableMirror(slug) => {
            let Some(catalog) = app.catalog.clone() else {
                return;
            };
            let root = app.root.clone();
            run_op(
                app,
                sender,
                format!("disabling {slug}"),
                true,
                move |_progress| {
                    commit_flow::disable_and_commit(
                        &root,
                        &catalog,
                        &slug,
                        Local::now().date_naive(),
                        &GitCli,
                    )
                    .and_then(settle)
                },
            );
        }
        PendingAction::Sync(slug) => {
            let Some(catalog) = app.catalog.clone() else {
                return;
            };
            let root = app.root.clone();
            run_op(
                app,
                sender,
                format!("syncing {slug}"),
                true,
                move |progress| {
                    commit_flow::sync_and_commit(
                        &root,
                        &catalog,
                        &slug,
                        Local::now().date_naive(),
                        &Default::default(),
                        &Http,
                        &GhApi,
                        &GitCli,
                        &mut |line| progress.progress(line),
                    )
                    .and_then(settle)
                },
            );
        }
        PendingAction::ApplyUpdate {
            slug,
            target,
            pins_after,
        } => {
            let Some(catalog) = app.catalog.clone() else {
                return;
            };
            let root = app.root.clone();
            run_op(
                app,
                sender,
                format!("bumping {slug}"),
                true,
                move |progress| {
                    let mirror = catalog.mirror(&slug).ok_or("mirror vanished")?.clone();
                    let mut plan =
                        crate::app::update::UpdatePlan::plan(&mirror, &target, None, None);
                    plan.pins_after = pins_after;
                    commit_flow::bump_and_commit(
                        &root,
                        &catalog,
                        &plan,
                        Local::now().date_naive(),
                        &Default::default(),
                        &Http,
                        &GhApi,
                        &GitCli,
                        &mut |line| progress.progress(line),
                    )
                    .and_then(settle)
                },
            );
        }
        PendingAction::AddMirror {
            slug,
            category,
            reference,
        } => {
            let Some(catalog) = app.catalog.clone() else {
                return;
            };
            let root = app.root.clone();
            run_op(
                app,
                sender,
                format!("adding {slug}"),
                true,
                move |progress| {
                    let parsed = Slug::parse(&slug).map_err(|e| e.to_string())?;
                    let category = crate::domain::ids::Category::parse(&category)
                        .map_err(|e| e.to_string())?;
                    let resolved = crate::app::add_remove::resolve_ref(
                        &GhApi,
                        &parsed,
                        match reference.trim().is_empty() {
                            true => None,
                            false => Some(reference.trim()),
                        },
                    )?;
                    let new = crate::app::add_remove::NewMirror {
                        slug: parsed,
                        category,
                        reference: resolved,
                        license: None,
                    };
                    commit_flow::add_and_commit(
                        &root,
                        &catalog,
                        &new,
                        Local::now().date_naive(),
                        &Default::default(),
                        &Http,
                        &GhApi,
                        &GitCli,
                        &mut |line| progress.progress(line),
                    )
                    .and_then(settle)
                },
            );
        }
        PendingAction::EditMirror {
            slug,
            reference,
            license,
            pins,
        } => {
            let Some(catalog) = app.catalog.clone() else {
                return;
            };
            let root = app.root.clone();
            run_op(
                app,
                sender,
                format!("editing {slug}"),
                true,
                move |progress| {
                    commit_flow::edit_mirror_and_commit(
                        &root,
                        &catalog,
                        &slug,
                        reference,
                        license,
                        pins,
                        Local::now().date_naive(),
                        &Http,
                        &GhApi,
                        &GitCli,
                        &mut |line| progress.progress(line),
                    )
                    .and_then(settle)
                },
            );
        }
        PendingAction::CommitCatalog => {
            let root = app.root.clone();
            run_op(
                app,
                sender,
                "committing catalog change",
                true,
                move |_progress| {
                    commit_flow::commit_pending(&root, Local::now().date_naive(), None, &GitCli)
                        .and_then(settle)
                },
            );
        }
        PendingAction::UndoLastCommit => {
            let root = app.root.clone();
            run_op(
                app,
                sender,
                "reverting last commit",
                true,
                move |_progress| commit_flow::undo_last_commit(&root, &GitCli),
            );
        }
        PendingAction::FinalizeBranch(plan) => {
            let root = app.root.clone();
            run_op(
                app,
                sender,
                format!("finalizing {}", plan.branch),
                true,
                move |progress| {
                    let outcome =
                        release_flow::execute_pr(&root, &plan, &GitCli, &GhApi, &mut |line| {
                            progress.progress(line)
                        })?;
                    let _ = progress
                        .progress
                        .send(Message::PrUpdated(Some(outcome.number)));
                    let verb = if outcome.updated_existing {
                        "updated"
                    } else {
                        "opened"
                    };
                    Ok(format!("{verb} PR #{}: {}", outcome.number, outcome.url))
                },
            );
        }
        PendingAction::GenerateRelease(plan) => {
            let root = app.root.clone();
            run_op(
                app,
                sender,
                format!("releasing {}", plan.version),
                true,
                move |progress| {
                    let outcome = release_flow::execute_release(
                        &root,
                        &plan,
                        &GitCli,
                        &GhApi,
                        &mut |line| progress.progress(line),
                    )?;
                    let _ = progress.progress.send(Message::PrUpdated(None));
                    Ok(format!(
                        "released {} (merged PR #{}) -> {}",
                        outcome.version, outcome.pr_number, outcome.release_url
                    ))
                },
            );
        }
    }
}

fn open_tab(app: &mut App, tab: Tab, sender: &mpsc::Sender<Message>) {
    reset_overlays(app);
    app.tab = tab;
    match tab {
        Tab::Doctor if app.doctor.is_none() => start_doctor(app, sender),
        Tab::Release => release::refresh(app, sender),
        _ => {}
    }
}

fn step_tab(app: &mut App, by: usize, sender: &mpsc::Sender<Message>) {
    let current = Tab::ALL.iter().position(|tab| *tab == app.tab).unwrap_or(0);
    open_tab(app, Tab::ALL[(current + by) % Tab::ALL.len()], sender);
}

/// Runs one operation on a background thread, marking the interface busy.
fn run_op<F>(
    app: &mut App,
    sender: &mpsc::Sender<Message>,
    label: impl Into<String>,
    reload: bool,
    operation: F,
) where
    F: FnOnce(&crate::tui::state::OpSender) -> Result<String, String> + Send + 'static,
{
    if app.busy.is_some() {
        notify(app, ColorKey::Warning, "an operation is already running");
        return;
    }
    app.busy = Some(Busy {
        label: label.into(),
        started: Instant::now(),
    });
    let progress_sender = sender.clone();
    let done_sender = sender.clone();
    std::thread::spawn(move || {
        let op = crate::tui::state::OpSender {
            progress: progress_sender,
        };
        let result = operation(&op);
        let _ = done_sender.send(Message::Done(OpResult {
            label: String::new(),
            ok: result.is_ok(),
            summary: match result {
                Ok(summary) => summary,
                Err(error) => error,
            },
            reload,
        }));
    });
}

fn finish_operation(app: &mut App, result: OpResult, sender: &mpsc::Sender<Message>) {
    app.busy = None;
    app.cancel = None;
    let key = match result.ok {
        true => ColorKey::Success,
        false => ColorKey::Error,
    };
    notify(app, key, &result.summary);
    if result.reload {
        if let Err(error) = app.reload() {
            app.log_line(error);
        }
        refresh_git_state(app);
        if app.tab == Tab::Release {
            release::refresh(app, sender);
        }
    }
}

fn start_check(app: &mut App, sender: &mpsc::Sender<Message>, slugs: Vec<Slug>) {
    let Some(catalog) = app.catalog.clone() else {
        return;
    };
    run_op(app, sender, "checking upstream", false, move |progress| {
        let github = GhApi;
        let selectors = slugs.iter().map(ToString::to_string).collect::<Vec<_>>();
        let (checks, findings) =
            crate::app::check::run(&catalog, &github, &selectors).map_err(|findings| {
                findings
                    .iter()
                    .map(|finding| finding.line())
                    .collect::<Vec<_>>()
                    .join("\n")
            })?;
        for finding in &findings {
            progress.progress(finding.line());
        }
        let _ = progress.progress.send(Message::Checks(checks));
        Ok(match slugs.len() {
            1 => "checked 1 mirror".to_string(),
            n => format!("checked {n} mirrors"),
        })
    });
}

/// Fast-path `ctrl-b`: opens the bump preview immediately when checked, or auto-checks first.
fn start_bump_fast_path(app: &mut App, sender: &mpsc::Sender<Message>) {
    let Some(slug) = app.operation_target() else {
        return;
    };
    if app.dirty {
        notify(
            app,
            ColorKey::Warning,
            "working tree has uncommitted changes; commit or clean first",
        );
        return;
    }
    if app
        .catalog
        .as_ref()
        .and_then(|c| c.mirror(&slug))
        .is_some_and(|m| !m.entry.enabled)
    {
        notify(
            app,
            ColorKey::Info,
            "mirror is disabled: press space to enable it first",
        );
        return;
    }
    if let Some(checked) = app.checks.get(&slug).cloned() {
        open_bump_from_check(app, slug, &checked.check, Vec::new());
        return;
    }

    let Some(catalog) = app.catalog.clone() else {
        return;
    };
    run_op(
        app,
        sender,
        format!("checking {slug}"),
        false,
        move |progress| {
            let github = GhApi;
            let selectors = vec![slug.to_string()];
            let (mut checks, findings) = crate::app::check::run(&catalog, &github, &selectors)
                .map_err(|findings| {
                    findings
                        .iter()
                        .map(|finding| finding.line())
                        .collect::<Vec<_>>()
                        .join("\n")
                })?;
            for finding in &findings {
                progress.progress(finding.line());
            }
            let check = checks
                .pop()
                .ok_or_else(|| format!("no check result for {slug}"))?;
            let tags = fetch_tag_options(&github, &slug).unwrap_or_default();
            let _ = progress
                .progress
                .send(Message::BumpReady { slug, check, tags });
            Ok("upstream checked".to_string())
        },
    );
}

fn fetch_tag_options(github: &dyn GitHubApi, slug: &Slug) -> Result<Vec<WizardTarget>, String> {
    Ok(github
        .tags(slug.owner(), slug.repo())?
        .into_iter()
        .take(30)
        .map(|t| WizardTarget {
            name: t.name,
            commit: (!t.sha.is_empty()).then_some(t.sha),
            date: t.date,
        })
        .collect())
}

fn open_bump_from_check(
    app: &mut App,
    slug: Slug,
    check: &crate::app::check::MirrorCheck,
    tags: Vec<WizardTarget>,
) {
    match &check.status {
        Decision::UpdateAvailable {
            target,
            commit,
            date,
        } => {
            let option = WizardTarget {
                name: target.clone(),
                commit: commit.clone(),
                date: date.clone(),
            };
            app.wizard_cursor = 0;
            app.overlay = match preview_step(app, &slug, &option, tags) {
                Some(step) => Overlay::Wizard { slug, step },
                None => Overlay::None,
            };
        }
        Decision::UpToDate => notify(app, ColorKey::Info, "already up to date"),
        Decision::Unreachable { reason } => notify(app, ColorKey::Error, reason),
    }
}

fn switch_preview_to_tag_picker(app: &mut App, sender: &mpsc::Sender<Message>) {
    let Overlay::Wizard {
        slug,
        step: WizardStep::Preview { all_targets, .. },
    } = app.overlay.clone()
    else {
        return;
    };
    if !all_targets.is_empty() {
        push_overlay(
            app,
            Overlay::Wizard {
                slug,
                step: WizardStep::Target {
                    options: all_targets,
                    cursor: 0,
                },
            },
        );
        return;
    }
    run_op(
        app,
        sender,
        format!("fetching tags for {slug}"),
        false,
        move |progress| {
            let options = fetch_tag_options(&GhApi, &slug)?;
            let _ = progress
                .progress
                .send(Message::TagsLoaded { slug, options });
            Ok("tags loaded".to_string())
        },
    );
}

fn open_commit_catalog_confirm(app: &mut App) {
    let git = GitCli;
    match git.is_dirty(&app.root) {
        Ok(false) => {
            notify(
                app,
                ColorKey::Info,
                "working tree is clean: nothing to commit",
            );
            return;
        }
        Err(error) => {
            notify(app, ColorKey::Error, &error);
            return;
        }
        Ok(true) => {}
    }
    let Some(catalog) = app.catalog.as_ref() else {
        return;
    };
    match commit_flow::infer_catalog_commit(&app.root, catalog, &git, None) {
        Ok(commit) => {
            app.overlay = Overlay::Confirm {
                title: "Commit catalog change".to_string(),
                lines: vec![
                    "runs `build` + `verify`, ensures `feat/YYYYMMDD`, and commits:".to_string(),
                    String::new(),
                    format!("  {}", commit.subject()),
                ],
                scroll: 0,
                action: PendingAction::CommitCatalog,
            };
        }
        Err(error) => notify(app, ColorKey::Error, &error),
    }
}

fn open_undo_confirm(app: &mut App) {
    let git = GitCli;
    if !is_work_branch(&app.branch) {
        notify(
            app,
            ColorKey::Warning,
            "undo is only available on a `feat/*` work branch",
        );
        return;
    }
    if app.dirty {
        notify(
            app,
            ColorKey::Warning,
            "working tree has uncommitted changes; discard or commit them first",
        );
        return;
    }
    match git.is_head_pushed(&app.root, &app.branch) {
        Ok(true) => {
            notify(
                app,
                ColorKey::Warning,
                "latest commit was already pushed to origin and cannot be undone locally",
            );
            return;
        }
        Err(error) => {
            notify(app, ColorKey::Error, &error);
            return;
        }
        Ok(false) => {}
    }
    let last = git
        .commit_subjects_since(&app.root, "main")
        .ok()
        .and_then(|mut list| list.pop());
    let Some(subject) = last else {
        notify(app, ColorKey::Info, "no commits ahead of `main` to undo");
        return;
    };
    app.overlay = Overlay::Confirm {
        title: "Undo last catalog commit".to_string(),
        lines: vec![
            format!("reverts `HEAD~1` on `{}`:", app.branch),
            String::new(),
            format!("  {subject}"),
        ],
        scroll: 0,
        action: PendingAction::UndoLastCommit,
    };
}

fn start_finalize_branch(app: &mut App, sender: &mpsc::Sender<Message>) {
    let root = app.root.clone();
    run_op(
        app,
        sender,
        "preparing pull request preview",
        false,
        move |progress| {
            let plan = release_flow::plan_pr(&root, &GitCli, &GhApi)?;
            let branch = plan.branch.clone();
            let _ = progress.progress.send(Message::PrPreviewReady(plan));
            Ok(format!("PR preview ready for {branch}"))
        },
    );
}

fn start_release_preview(app: &mut App, sender: &mpsc::Sender<Message>, pr_number: u64) {
    let root = app.root.clone();
    run_op(
        app,
        sender,
        format!("preparing release for PR #{pr_number}"),
        false,
        move |progress| {
            let plan = release_flow::plan_release(
                &root,
                pr_number,
                Local::now().date_naive(),
                &GitCli,
                &GhApi,
            )?;
            let version = plan.version;
            let _ = progress
                .progress
                .send(Message::ReleasePreviewReady(Box::new(plan)));
            Ok(format!("release {version} ready to review"))
        },
    );
}

fn start_generate_release(app: &mut App, sender: &mpsc::Sender<Message>) {
    if app.dirty {
        notify(
            app,
            ColorKey::Warning,
            "working tree has uncommitted changes; commit or clean first",
        );
        return;
    }
    let root = app.root.clone();
    run_op(
        app,
        sender,
        "listing open PRs targeting main",
        false,
        move |progress| {
            if let Some(plan) = release_flow::plan_unfinished_release(&root, &GitCli, &GhApi)? {
                let version = plan.version;
                let _ = progress
                    .progress
                    .send(Message::ReleasePreviewReady(Box::new(plan)));
                return Ok(format!("release {version} is unfinished"));
            }
            let prs = release_flow::open_release_prs(&root, &GhApi)?;
            let count = prs.len();
            let _ = progress.progress.send(Message::OpenPrsLoaded(prs));
            Ok(format!("{count} open PR(s) found"))
        },
    );
}

fn start_diff(app: &mut App, sender: &mpsc::Sender<Message>) {
    let target = match &app.overlay {
        Overlay::BumpQueue { items, cursor } => {
            items.get(*cursor).map(|(plan, _)| plan.slug.clone())
        }
        _ => app.operation_target(),
    };
    let Some(slug) = target else {
        return;
    };
    // A tag cannot tell what is newer; the last check can.
    let to = match app.checks.get(&slug).map(|checked| &checked.check.status) {
        Some(Decision::UpdateAvailable { target, .. }) => Some(target.clone()),
        Some(Decision::UpToDate) => {
            notify(
                app,
                ColorKey::Info,
                "already up to date: nothing to compare",
            );
            return;
        }
        Some(Decision::Unreachable { .. }) | None => None,
    };
    let Some(catalog) = app.catalog.clone() else {
        return;
    };
    run_op(
        app,
        sender,
        "fetching the compare",
        false,
        move |progress| {
            let comparison = crate::app::diff::run(&catalog, &GhApi, &slug, to.as_deref())?;
            let mut lines = vec![format!("compare: {}", comparison.html_url)];
            for commit in comparison.commits.iter().take(60) {
                lines.push(format!(
                    "{} {} {}",
                    &commit.sha[..commit.sha.len().min(12)],
                    commit.date.as_deref().unwrap_or(""),
                    commit.subject
                ));
            }
            if comparison.truncated {
                lines.push("… more commits exist; open the compare URL".to_string());
            }
            lines.push(String::new());
            for file in &comparison.files {
                lines.push(format!("  {} {}", file.status, file.name));
            }
            let _ = progress.progress.send(Message::Text {
                title: slug.to_string(),
                lines,
            });
            Ok("compare fetched".to_string())
        },
    );
}

fn start_build(app: &mut App, sender: &mpsc::Sender<Message>) {
    let Some(catalog) = app.catalog.clone() else {
        return;
    };
    let root = app.root.clone();
    run_op(app, sender, "building", true, move |progress| {
        let license_texts = crate::app::load::license_texts(&root, &catalog);
        let generation = crate::app::build::generate(&catalog, &license_texts);
        if !generation.is_ok() {
            return Err(generation
                .errors()
                .iter()
                .map(|finding| finding.line())
                .collect::<Vec<_>>()
                .join("\n"));
        }
        let written = crate::app::build::write(&root, &generation).map_err(|e| e.to_string())?;
        progress.progress(format!("{} outputs", generation.outputs.len()));
        Ok(match written.len() {
            0 => format!("catalog is up to date ({} hooks)", generation.outputs.len()),
            n => format!("rebuilt {n} outputs"),
        })
    });
}

fn start_doctor(app: &mut App, sender: &mpsc::Sender<Message>) {
    let Some(catalog) = app.catalog.clone() else {
        return;
    };
    let root = app.root.clone();
    run_op(app, sender, "running the checks", false, move |progress| {
        let findings = crate::app::doctor::run(&root, &catalog);
        let errors = findings
            .iter()
            .filter(|finding| finding.severity == Severity::Error)
            .count();
        let warnings = findings.len() - errors;
        let _ = progress.progress.send(Message::DoctorFindings(findings));
        Ok(format!("{errors} errors, {warnings} warnings"))
    });
}

fn start_doctor_fix(app: &mut App, sender: &mpsc::Sender<Message>) {
    let Some(catalog) = app.catalog.clone() else {
        return;
    };
    let root = app.root.clone();
    run_op(app, sender, "applying fixes", true, move |progress| {
        let fixed = crate::app::doctor::fix_branches(&root, &catalog, &GhApi, &mut |line| {
            progress.progress(line)
        })?;
        Ok(match fixed.is_empty() {
            true => "nothing to fix".to_string(),
            false => format!("filled the branch for {}", fixed.join(", ")),
        })
    });
}

fn edit_manifest(app: &mut App) {
    let has_editor = std::env::var_os("EDITOR").is_some() || std::env::var_os("VISUAL").is_some();
    match has_editor {
        true => app.editor_request = Some(paths::manifest_path(&app.root)),
        false => notify(app, ColorKey::Warning, "set $EDITOR to use this"),
    }
}

fn copy_selection(app: &mut App) {
    let copied = match app.tab {
        Tab::Mirrors => app
            .selected_mirror()
            .map(|mirror| format!("  - id: {}", mirror.slug.repo())),
        Tab::Hooks => app
            .selected_hook()
            .map(|row| format!("      - id: {}", row.id)),
        Tab::Doctor | Tab::Release => None,
    };
    match copied {
        Some(text) => {
            crate::infra::clipboard::copy(&text);
            notify(app, ColorKey::Success, "copied (OSC 52)");
            app.log_line(format!("copied:\n{text}"));
        }
        None => notify(app, ColorKey::Pending, "nothing to copy"),
    }
}

fn persist_theme(name: &str) {
    let Some(path) = crate::infra::paths::user_config_path() else {
        return;
    };
    let _ = std::fs::create_dir_all(path.parent().unwrap_or(&path));
    let content = match std::fs::read_to_string(&path) {
        Ok(text) => {
            let mut replaced = false;
            let text = text
                .lines()
                .map(|line| {
                    if line.trim_start().starts_with("theme ")
                        || line.trim_start().starts_with("theme=")
                    {
                        replaced = true;
                        format!("theme = \"{name}\"")
                    } else {
                        line.to_string()
                    }
                })
                .collect::<Vec<_>>()
                .join("\n");
            match replaced {
                true => text,
                false => format!("theme = \"{name}\"\n{text}"),
            }
        }
        Err(_) => format!("theme = \"{name}\"\n"),
    };
    let _ = crate::infra::fs::write_atomic(&path, &content);
}

fn theme_names() -> Vec<String> {
    let mut names = vec!["dark".to_string(), "light".to_string()];
    if let Some(dir) = paths::themes_dir()
        && let Ok(entries) = std::fs::read_dir(dir)
    {
        for entry in entries.flatten() {
            if entry.path().extension().is_some_and(|ext| ext == "toml")
                && let Some(stem) = entry.path().file_stem()
            {
                names.push(stem.to_string_lossy().into_owned());
            }
        }
    }
    names
}

fn refresh_git_state(app: &mut App) {
    let git = GitCli;
    app.branch = git.current_branch(&app.root).unwrap_or_default();
    app.dirty = git.is_dirty(&app.root).unwrap_or(false);
    if is_work_branch(&app.branch) {
        app.ahead_commits = git.ahead_count(&app.root, "main").unwrap_or(0);
    } else {
        app.ahead_commits = 0;
        app.open_pr_number = None;
    }
}

/// Routes a key into the add or edit dialog. Returns whether the key was
/// consumed.
#[allow(clippy::too_many_lines)]
fn dialog_key(
    app: &mut App,
    key: &ratatui::crossterm::event::KeyEvent,
    sender: &mpsc::Sender<Message>,
) -> bool {
    let mut consumed = false;
    match app.overlay.clone() {
        Overlay::Palette {
            mut query,
            mut cursor,
        } => {
            let text_mods = !key
                .modifiers
                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
            let matching_count = |q: &str| {
                keys::all_actions()
                    .into_iter()
                    .filter(|action| {
                        let hay = format!("{} {}", action.key(), action.label()).to_lowercase();
                        q.is_empty() || hay.contains(&q.to_lowercase())
                    })
                    .count()
            };
            match key.code {
                KeyCode::Esc => {
                    go_back(app);
                    return true;
                }
                KeyCode::Enter => {
                    open_detail(app, sender);
                    return true;
                }
                KeyCode::Up => cursor = cursor.saturating_sub(1),
                KeyCode::Down => {
                    let max = matching_count(&query).saturating_sub(1);
                    cursor = (cursor + 1).min(max);
                }
                KeyCode::Backspace => {
                    query.pop();
                    cursor = 0;
                }
                KeyCode::Char(character) if text_mods => {
                    query.push(character);
                    cursor = 0;
                }
                _ => {}
            }
            app.overlay = Overlay::Palette { query, cursor };
            consumed = true;
        }
        Overlay::AddDialog {
            mut slug,
            mut category,
            mut reference,
            mut focus,
            mut error,
        } => {
            let fields = 3;
            let text_mods = !key
                .modifiers
                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
            match key.code {
                KeyCode::Esc => {
                    go_back(app);
                    return true;
                }
                KeyCode::Tab | KeyCode::Down => focus = (focus + 1) % fields,
                KeyCode::BackTab | KeyCode::Up => focus = (focus + fields - 1) % fields,
                KeyCode::Enter => {
                    let problem = Slug::parse(slug.text.trim())
                        .err()
                        .map(|e| e.to_string())
                        .or_else(|| {
                            Category::parse(category.text.trim())
                                .err()
                                .map(|e| e.to_string())
                        });
                    match problem {
                        Some(message) => error = Some(message),
                        None => {
                            let pending = PendingAction::AddMirror {
                                slug: slug.text.trim().to_string(),
                                category: category.text.trim().to_string(),
                                reference: reference.text.trim().to_string(),
                            };
                            app.overlay = Overlay::None;
                            run_pending(app, pending, sender);
                        }
                    }
                }
                KeyCode::Backspace => match focus {
                    0 => slug.pop(),
                    1 => category.pop(),
                    _ => reference.pop(),
                },
                KeyCode::Char(character) if text_mods => match focus {
                    0 => slug.push(character),
                    1 => category.push(character),
                    _ => reference.push(character),
                },
                _ => {}
            }
            app.overlay = Overlay::AddDialog {
                slug,
                category,
                reference,
                focus,
                error,
            };
            consumed = true;
        }
        Overlay::EditMirror {
            slug,
            mut reference,
            mut license,
            mut pins,
            mut new_pin,
            mut focus,
            original_license,
            original_reference,
            mut error,
        } => {
            let idx_new_pin = 2 + pins.len();
            let idx_uninstall = idx_new_pin + 2;
            let fields = idx_uninstall + 1;
            let pin_focus = |focus: usize| focus.checked_sub(2).filter(|&index| index < pins.len());
            let text_mods = !key
                .modifiers
                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
            let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);

            match key.code {
                KeyCode::Esc => {
                    go_back(app);
                    return true;
                }
                KeyCode::Char('x') if ctrl => {
                    app.overlay = Overlay::EditMirror {
                        slug: slug.clone(),
                        reference,
                        license,
                        pins,
                        new_pin,
                        focus,
                        original_license,
                        original_reference,
                        error,
                    };
                    open_uninstall_confirm(app, slug);
                    return true;
                }
                KeyCode::Tab | KeyCode::Down => focus = (focus + 1) % fields,
                KeyCode::BackTab | KeyCode::Up => focus = (focus + fields - 1) % fields,
                KeyCode::Char('n') if ctrl => {
                    let (hook, initial) = match parse_new_pin(&new_pin.text) {
                        Ok((hook, req)) => (hook, Input { text: req }),
                        Err(_) => (
                            HookId::parse(new_pin.text.trim())
                                .unwrap_or_else(|_| HookId::parse("new-hook").expect("constant")),
                            Input::default(),
                        ),
                    };
                    pins.push((hook, initial));
                    new_pin.clear();
                    focus = 2 + pins.len() - 1;
                }
                KeyCode::Delete => {
                    if let Some(index) = pin_focus(focus) {
                        let _ = pins.remove(index);
                        focus = focus.min(2 + pins.len());
                    }
                }
                KeyCode::Char('d') if ctrl => {
                    if let Some(index) = pin_focus(focus) {
                        let _ = pins.remove(index);
                        focus = focus.min(2 + pins.len());
                    }
                }
                KeyCode::Enter if focus == idx_uninstall => {
                    app.overlay = Overlay::EditMirror {
                        slug: slug.clone(),
                        reference,
                        license,
                        pins,
                        new_pin,
                        focus,
                        original_license,
                        original_reference,
                        error,
                    };
                    open_uninstall_confirm(app, slug);
                    return true;
                }
                KeyCode::Enter => {
                    let reference_text = reference.text.trim().to_string();
                    let mut problem = if reference_text.is_empty() {
                        Some("`ref` cannot be empty".to_string())
                    } else {
                        RefName::parse(&reference_text).err().map(|e| e.to_string())
                    };
                    // A new pin must read `hook: requirement`.
                    if problem.is_none() && !new_pin.text.trim().is_empty() {
                        problem = parse_new_pin(&new_pin.text).err().map(|e| e.to_string());
                    }
                    match problem {
                        Some(message) => error = Some(message),
                        None => {
                            let mut next_pins = Pins::new();
                            for (hook, value) in &pins {
                                let text = value.text.trim().to_string();
                                if text.is_empty() {
                                    continue; // an emptied value removes the pin
                                }
                                next_pins.insert(hook.clone(), PinValue::One(text));
                            }
                            if !new_pin.text.trim().is_empty()
                                && let Ok((hook, value)) = parse_new_pin(&new_pin.text)
                            {
                                next_pins.insert(hook, PinValue::One(value));
                            }
                            let reference_changed = reference_text != original_reference;
                            let license_changed =
                                license.text.trim() != original_license.clone().unwrap_or_default();
                            let license_change = if !license_changed {
                                None
                            } else if license.text.trim().is_empty() {
                                Some(None)
                            } else {
                                Some(Some(license.text.trim().to_string()))
                            };
                            let pending = PendingAction::EditMirror {
                                slug: slug.clone(),
                                reference: reference_changed
                                    .then(|| RefName::parse(&reference_text).expect("validated")),
                                license: license_change,
                                pins: Some(next_pins),
                            };
                            app.overlay = Overlay::None;
                            run_pending(app, pending, sender);
                            return true;
                        }
                    }
                }
                KeyCode::Backspace => match focus {
                    0 => reference.pop(),
                    1 => license.pop(),
                    other if other == idx_new_pin => new_pin.pop(),
                    other => {
                        if let Some(index) = pin_focus(other)
                            && let Some((_, value)) = pins.get_mut(index)
                        {
                            value.pop();
                        }
                    }
                },
                KeyCode::Char(character) if text_mods => match focus {
                    0 => reference.push(character),
                    1 => license.push(character),
                    other if other == idx_new_pin => new_pin.push(character),
                    other => {
                        if let Some(index) = pin_focus(other)
                            && let Some((_, value)) = pins.get_mut(index)
                        {
                            value.push(character);
                        }
                    }
                },
                _ => {}
            }
            app.overlay = Overlay::EditMirror {
                slug,
                reference,
                license,
                pins,
                new_pin,
                focus,
                original_license,
                original_reference,
                error,
            };
            consumed = true;
        }
        _ => {}
    }
    consumed
}

/// `hook: requirement` from the new-pin field.
fn parse_new_pin(text: &str) -> Result<(HookId, String), String> {
    let (hook, value) = text
        .trim()
        .split_once(':')
        .ok_or_else(|| format!("{text:?}: expected `hook: requirement`"))?;
    let hook = HookId::parse(hook.trim()).map_err(|error| error.to_string())?;
    let value = value.trim().to_string();
    if value.is_empty() {
        return Err(format!("{text:?}: the requirement is empty"));
    }
    Ok((hook, value))
}

/// Opens the in-place editor for the mirror under the cursor.
fn open_mirror_editor(app: &mut App) -> Result<(), String> {
    let Some(mirror) = app.selected_mirror() else {
        return Err("no mirror selected".to_string());
    };
    let entry = &mirror.entry;
    app.overlay = Overlay::EditMirror {
        slug: mirror.slug.clone(),
        reference: Input {
            text: mirror.reference.clone(),
        },
        license: Input {
            text: entry.license.clone().unwrap_or_default(),
        },
        pins: entry
            .pins
            .iter()
            .map(|(hook, pin)| {
                let value = match pin {
                    PinValue::One(one) => one.clone(),
                    PinValue::Many(many) => many.join(", "),
                };
                (
                    hook.clone(),
                    Input {
                        text: value.clone(),
                    },
                )
            })
            .collect(),
        new_pin: Input::default(),
        focus: 0,
        original_license: entry.license.clone(),
        original_reference: mirror.reference.clone(),
        error: None,
    };
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::crossterm::event::KeyEvent;

    #[test]
    fn enter_opens_edit_modal_and_destructive_actions_ask_first() {
        let dir = tempfile::tempdir().expect("dir");
        let root = dir.path();
        let _ = crate::app::testing::catalog_fixture(root);
        // Make hook ids distinct so rebuild succeeds cleanly.
        let branchy_hooks = "- id: branchy-check\n  language: python\n";
        crate::infra::fs::write_atomic(
            &root.join("pre_commit_hooks/rust/org/branchy/.pre-commit-hooks.yaml"),
            branchy_hooks,
        )
        .expect("hooks");
        let branchy_lock = crate::domain::lock::LockFile {
            reference: crate::domain::ids::RefName::parse("main").unwrap(),
            commit: Some(
                crate::domain::ids::Sha::parse("2222222222222222222222222222222222222222").unwrap(),
            ),
            synced: None,
            branch: Some("main".into()),
            license: Some("MIT".into()),
            files: std::collections::BTreeMap::from([
                (
                    ".pre-commit-hooks.yaml".into(),
                    crate::infra::fs::sha256_hex(branchy_hooks.as_bytes()),
                ),
                (
                    "LICENSE".into(),
                    crate::infra::fs::sha256_hex(b"MIT License\n"),
                ),
            ]),
        };
        crate::infra::fs::write_atomic(
            &root.join("pre_commit_hooks/rust/org/branchy/sync.lock.yaml"),
            &crate::infra::yaml::emit::lock(&branchy_lock),
        )
        .expect("lock");
        let manifest_text = crate::infra::fs::read(&root.join("mirrors.yaml"))
            .unwrap()
            .replace(
                "  org/branchy:\n    category: rust\n    pins:\n      check: tool==2.0.0\n",
                "  org/branchy:\n    category: rust\n    pins:\n      branchy-check: tool==2.0.0\n",
            );
        crate::infra::fs::write_atomic(&root.join("mirrors.yaml"), &manifest_text).unwrap();
        let _ = crate::app::add_remove::rebuild_outputs(root).unwrap();
        assert!(
            crate::infra::process::run(Some(root), "git", &["init", "-b", "main"])
                .unwrap()
                .ok
        );
        assert!(
            crate::infra::process::run(Some(root), "git", &["config", "user.name", "Test"])
                .unwrap()
                .ok
        );
        assert!(
            crate::infra::process::run(
                Some(root),
                "git",
                &["config", "user.email", "test@example.com"]
            )
            .unwrap()
            .ok
        );
        GitCli
            .stage_and_commit(root, &[], "chore: initial")
            .unwrap();

        let (sender, receiver) = mpsc::channel();
        let mut app = App::new(
            root.to_path_buf(),
            Theme::plain(),
            crate::infra::user_config::Symbols::Unicode,
        );
        app.reload().unwrap();
        refresh_git_state(&mut app);

        // Space on an active mirror asks first; confirming disables it in the background,
        // switching to feat/YYYYMMDD and committing.
        let selected_slug = app.selected_mirror().unwrap().slug.clone();
        handle_key(
            &mut app,
            KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE),
            &sender,
        );
        assert!(matches!(
            &app.overlay,
            Overlay::Confirm {
                action: PendingAction::DisableMirror(slug),
                ..
            } if slug == &selected_slug
        ));
        assert_eq!(app.branch, "main", "nothing runs before the confirmation");
        handle_key(
            &mut app,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
            &sender,
        );
        assert!(app.busy.is_some(), "runs off the interface thread");
        while app.busy.is_some() {
            let message = receiver
                .recv_timeout(Duration::from_secs(30))
                .expect("the operation finishes");
            update(&mut app, message, &sender);
        }
        assert_eq!(app.overlay, Overlay::None);
        assert!(is_work_branch(&app.branch));
        assert_eq!(app.ahead_commits, 1);
        assert!(
            !app.catalog
                .as_ref()
                .unwrap()
                .mirror(&selected_slug)
                .unwrap()
                .entry
                .enabled
        );

        // `x` on the main Mirrors list types into the filter instead of uninstalling;
        // Esc clears the filter, and Enter opens the EditMirror modal.
        handle_key(
            &mut app,
            KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE),
            &sender,
        );
        assert_eq!(app.overlay, Overlay::None);
        assert_eq!(app.filter.text, "x");
        handle_key(
            &mut app,
            KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
            &sender,
        );
        assert!(app.filter.text.is_empty());

        handle_key(
            &mut app,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
            &sender,
        );
        assert!(matches!(app.overlay, Overlay::EditMirror { .. }));

        // Pressing Up wraps directly to `[ uninstall <slug> ]`, and Enter asks for confirmation.
        handle_key(
            &mut app,
            KeyEvent::new(KeyCode::Up, KeyModifiers::NONE),
            &sender,
        );
        handle_key(
            &mut app,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
            &sender,
        );
        assert!(matches!(
            &app.overlay,
            Overlay::Confirm {
                action: PendingAction::RemoveMirror(slug),
                ..
            } if slug == &selected_slug
        ));

        // Esc steps back one level at a time: Confirm -> EditMirror -> root tab.
        handle_key(
            &mut app,
            KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
            &sender,
        );
        assert!(
            matches!(app.overlay, Overlay::EditMirror { .. }),
            "first esc returns from Confirm to EditMirror"
        );
        handle_key(
            &mut app,
            KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
            &sender,
        );
        assert_eq!(app.overlay, Overlay::None);
        assert!(!app.should_quit);
        assert_eq!(app.mirrors.cursor, 0);
        for key in [
            KeyEvent::new(KeyCode::Char('j'), KeyModifiers::NONE),
            KeyEvent::new(KeyCode::Char('G'), KeyModifiers::NONE),
            KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE),
        ] {
            handle_key(&mut app, key, &sender);
        }
        assert_eq!(
            app.filter.text, "jGa",
            "plain characters type directly into filter"
        );
        handle_key(
            &mut app,
            KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE),
            &sender,
        );
        assert_eq!(app.filter.text, "jG");
        handle_key(
            &mut app,
            KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
            &sender,
        );
        assert!(app.filter.text.is_empty(), "esc clears the active filter");

        // Typing a mirror's name narrows the list immediately, and space still toggles it.
        for ch in "branchy".chars() {
            handle_key(
                &mut app,
                KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE),
                &sender,
            );
        }
        assert_eq!(app.filtered_mirrors().len(), 1);
        assert_eq!(app.selected_mirror().unwrap().slug.as_str(), "org/branchy");
        handle_key(
            &mut app,
            KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
            &sender,
        );
        assert_eq!(app.filtered_mirrors().len(), 2);

        // F1 opens help, Esc closes it; Ctrl+P opens palette, Ctrl+N opens AddDialog, Ctrl+Q quits.
        handle_key(
            &mut app,
            KeyEvent::new(KeyCode::F(1), KeyModifiers::NONE),
            &sender,
        );
        assert_eq!(app.overlay, Overlay::Help);
        handle_key(
            &mut app,
            KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
            &sender,
        );
        assert_eq!(app.overlay, Overlay::None);

        handle_key(
            &mut app,
            KeyEvent::new(KeyCode::Char('p'), KeyModifiers::CONTROL),
            &sender,
        );
        assert!(matches!(app.overlay, Overlay::Palette { .. }));
        handle_key(
            &mut app,
            KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
            &sender,
        );

        handle_key(
            &mut app,
            KeyEvent::new(KeyCode::Char('n'), KeyModifiers::CONTROL),
            &sender,
        );
        assert!(matches!(app.overlay, Overlay::AddDialog { .. }));
        handle_key(
            &mut app,
            KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
            &sender,
        );
        assert_eq!(app.overlay, Overlay::None);
        assert!(
            !app.should_quit,
            "closing AddDialog returns to root without quitting"
        );

        // Esc at the root screen does nothing; only Ctrl+Q quits.
        handle_key(
            &mut app,
            KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
            &sender,
        );
        assert!(!app.should_quit);
        handle_key(
            &mut app,
            KeyEvent::new(KeyCode::Char('q'), KeyModifiers::CONTROL),
            &sender,
        );
        assert!(app.should_quit);
    }

    #[test]
    fn long_errors_open_in_full_and_the_footer_keeps_help_visible() {
        let dir = tempfile::tempdir().expect("dir");
        let _ = crate::app::testing::catalog_fixture(dir.path());
        let mut app = App::new(
            dir.path().to_path_buf(),
            Theme::plain(),
            crate::infra::user_config::Symbols::Unicode,
        );
        app.reload().unwrap();

        for (width, filter) in [(60, ""), (80, "org"), (120, "")] {
            app.filter.text = filter.to_string();
            let mut terminal =
                Terminal::new(ratatui::backend::TestBackend::new(width, 20)).unwrap();
            let _ = terminal.draw(|frame| views::draw(frame, &mut app, 0));
            let buffer = terminal.backend().buffer();
            let footer: String = (0..width).map(|x| buffer[(x, 19)].symbol()).collect();
            for key in ["f1 help", "ctrl-p palette", "ctrl-q quit"] {
                assert!(footer.contains(key), "{key} at {width}: {footer}");
            }
        }

        notify(&mut app, ColorKey::Error, "short");
        assert_eq!(app.overlay, Overlay::None);
        notify(&mut app, ColorKey::Success, "done\ncommitted");
        assert_eq!(app.overlay, Overlay::None);
        notify(&mut app, ColorKey::Error, "verify failed\nthe actual cause");
        assert!(matches!(
            &app.overlay,
            Overlay::Reader { lines, .. } if lines[1] == "the actual cause"
        ));
    }
}
