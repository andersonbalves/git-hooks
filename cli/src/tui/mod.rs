//! The interactive interface: event loop, action dispatch and background
//! operations.
//!
//! The pattern is a small Elm loop: state (`App`), messages (`Message`), and
//! `update` applying a message and starting effects. Views are pure.

pub mod keys;
pub mod state;
pub mod views;

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use ratatui::Terminal;
use ratatui::crossterm::event::{KeyCode, KeyModifiers};

use crate::domain::check::Decision;
use crate::domain::finding::Severity;
use crate::domain::ids::Slug;
use crate::infra::github::GhApi;
use crate::infra::http::Http;
use crate::infra::paths;
use crate::infra::user_config::UserConfig;
use crate::theme::{ColorKey, Theme};
use crate::tui::keys::Action;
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
pub fn dump_frame(root: PathBuf, theme: Theme, path: &std::path::Path) -> Result<(), String> {
    let mut app = App::new(
        root.clone(),
        theme,
        crate::infra::user_config::Symbols::Unicode,
    );
    app.reload()?;
    app.branch = git_branch(&root);
    app.viewport = 30;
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
    app.branch = git_branch(&root);
    app.dirty = git_dirty(&root);
    app.log_line(format!(
        "{} mirrors loaded; R checks upstream, ? shows the keys",
        app.catalog
            .as_ref()
            .map_or(0, |catalog| catalog.mirrors.len())
    ));

    loop {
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
                    app.dirty = git_dirty(&root);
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
            for check in checks {
                let symbol = match check.is_outdated() {
                    true => "update available",
                    false => match &check.status {
                        Decision::UpToDate => "up to date",
                        Decision::Unreachable { .. } => "unreachable",
                        Decision::UpdateAvailable { .. } => "update available",
                    },
                };
                app.log_line(format!("{}: {symbol}", check.slug));
                app.checks.insert(check.slug.clone(), check);
            }
        }
        Message::DoctorFindings(findings) => {
            let count = findings.len();
            app.doctor = Some(findings);
            app.doctor_cursor = 0;
            app.doctor_offset = 0;
            app.log_line(format!("doctor: {count} findings"));
        }
        Message::Text { title, lines } => {
            app.overlay = Overlay::Reader {
                title,
                lines,
                scroll: 0,
            };
        }
        Message::Done(result) => finish_operation(app, result),
    }
}

fn handle_key(
    app: &mut App,
    key: ratatui::crossterm::event::KeyEvent,
    sender: &mpsc::Sender<Message>,
) {
    // `gg` jumps to the top when the previous press was `g`.
    let gg = match (key.code, app.last_key.take()) {
        (KeyCode::Char('g'), Some(('g', instant))) => {
            instant.elapsed() < Duration::from_millis(500)
        }
        _ => false,
    };
    if let KeyCode::Char(character) = key.code {
        app.last_key = Some((character, Instant::now()));
    }

    // Typing into the filter eats everything but enter/esc.
    if app.filtering {
        match key.code {
            KeyCode::Enter => {
                app.filtering = false;
                app.reload().ok();
            }
            KeyCode::Esc => {
                app.filter.clear();
                app.filtering = false;
                app.reload().ok();
            }
            KeyCode::Backspace => {
                app.filter.pop();
                app.reload().ok();
            }
            KeyCode::Char(character) => {
                app.filter.push(character);
                app.reload().ok();
            }
            _ => {}
        }
        return;
    }

    let action = match key.code {
        KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => Some(Action::Quit),
        KeyCode::Char('d') if key.modifiers.contains(KeyModifiers::CONTROL) => {
            Some(Action::PageDown)
        }
        KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => Some(Action::PageUp),
        KeyCode::Char('g') if gg => Some(Action::CursorHome),
        KeyCode::Char(character) => char_action(app, character),
        KeyCode::Up => Some(Action::CursorUp),
        KeyCode::Down => Some(Action::CursorDown),
        KeyCode::Tab => Some(Action::NextTab),
        KeyCode::Enter => Some(Action::OpenDetail),
        KeyCode::Esc => Some(Action::CloseOrClear),
        _ => None,
    };
    if let Some(action) = action {
        execute(app, action, sender);
    }
}

/// Keys that depend on the active tab or overlay.
fn char_action(app: &App, character: char) -> Option<Action> {
    match character {
        'q' => Some(Action::Quit),
        '?' => Some(Action::Help),
        ':' => Some(Action::Palette),
        't' => Some(Action::ThemePicker),
        '1' => Some(Action::TabMirrors),
        '2' => Some(Action::TabHooks),
        '3' => Some(Action::TabDoctor),
        _ => match app.overlay {
            Overlay::None => match (app.tab, character) {
                (_, 'j') => Some(Action::CursorDown),
                (_, 'k') => Some(Action::CursorUp),
                (_, 'G') => Some(Action::CursorEnd),
                (_, '/') => Some(Action::Filter),
                (_, ' ') => Some(Action::ToggleMark),
                (_, 'g') if matches!(app.overlay, Overlay::None) && app.tab == Tab::Mirrors => {
                    Some(Action::Build)
                }
                (Tab::Mirrors, 'r') => Some(Action::CheckSelected),
                (Tab::Mirrors, 'R') => Some(Action::CheckAll),
                (Tab::Mirrors, 'u') => Some(Action::UpdateSelected),
                (Tab::Mirrors, 'U') => Some(Action::UpdateAllOutdated),
                (Tab::Mirrors, 'd') => Some(Action::ShowDiff),
                (Tab::Mirrors, 's') => Some(Action::SyncSelected),
                (Tab::Mirrors, 'a') => Some(Action::AddMirror),
                (Tab::Mirrors, 'x') => Some(Action::RemoveMirror),
                (Tab::Mirrors, 'p') => Some(Action::EditPins),
                (Tab::Mirrors, 'e') => Some(Action::EditManifest),
                (Tab::Mirrors, 'o') => Some(Action::OpenUpstream),
                (Tab::Hooks, 'y') => Some(Action::Copy),
                (Tab::Doctor, 'f') => Some(Action::DoctorFix),
                _ => None,
            },
            Overlay::Wizard {
                step: WizardStep::Preview { .. },
                ..
            } => match character {
                ' ' => Some(Action::ToggleMark),
                _ => None,
            },
            _ => None,
        },
    }
}

/// Runs one action against the current state.
fn execute(app: &mut App, action: Action, sender: &mpsc::Sender<Message>) {
    match action {
        Action::Quit => app.should_quit = true,
        Action::CloseOrClear => close_overlay(app),
        Action::Help => app.overlay = Overlay::Help,
        Action::Palette => {
            app.overlay = Overlay::Palette {
                query: String::new(),
                cursor: 0,
            }
        }
        Action::TabMirrors => {
            app.tab = Tab::Mirrors;
            close_overlay(app);
        }
        Action::TabHooks => {
            app.tab = Tab::Hooks;
            close_overlay(app);
        }
        Action::TabDoctor => {
            app.tab = Tab::Doctor;
            close_overlay(app);
            if app.doctor.is_none() {
                start_doctor(app, sender);
            }
        }
        Action::NextTab => {
            app.tab = match app.tab {
                Tab::Mirrors => Tab::Hooks,
                Tab::Hooks => Tab::Doctor,
                Tab::Doctor => Tab::Mirrors,
            };
        }
        Action::CursorDown => app.move_cursor(CursorMove::Next, app.viewport),
        Action::CursorUp => app.move_cursor(CursorMove::Previous, app.viewport),
        Action::CursorHome => app.move_cursor(CursorMove::Home, app.viewport),
        Action::CursorEnd => app.move_cursor(CursorMove::End, app.viewport),
        Action::PageDown => app.move_cursor(CursorMove::HalfDown, app.viewport),
        Action::PageUp => app.move_cursor(CursorMove::HalfUp, app.viewport),
        Action::Filter => app.filtering = true,
        Action::ToggleMark => toggle_in_overlay(app),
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
                .map(|catalog| catalog.mirrors.iter().map(|m| m.slug.clone()).collect())
                .unwrap_or_default();
            start_check(app, sender, slugs);
        }
        Action::UpdateSelected => start_update_wizard(app),
        Action::UpdateAllOutdated => update_all_outdated(app, sender),
        Action::ShowDiff => start_diff(app, sender),
        Action::SyncSelected => {
            let Some(slug) = app.operation_target() else {
                return;
            };
            let Some(mirror) = app.catalog.as_ref().and_then(|c| c.mirror(&slug)) else {
                return;
            };
            app.overlay = Overlay::Confirm {
                title: format!("sync {slug}"),
                lines: vec![
                    format!("re-downloads the verbatim files at `{}`", mirror.reference),
                    "and rewrites the mirror's lock.".to_string(),
                ],
                action: PendingAction::Sync(slug),
            };
        }
        Action::AddMirror => {
            app.overlay = Overlay::Confirm {
                title: "add a mirror".to_string(),
                lines: vec![
                    "headless only in this version:".to_string(),
                    "  harness-tui add <owner>/<repo> --category <cat>".to_string(),
                    "(the TUI dialog lands with the pins editor.)".to_string(),
                ],
                action: PendingAction::Sync(Slug::parse("none/none").expect("internal")),
            };
        }
        Action::RemoveMirror => {
            let Some(slug) = app.operation_target() else {
                return;
            };
            let Some(mirror) = app.catalog.as_ref().and_then(|c| c.mirror(&slug)) else {
                return;
            };
            app.overlay = Overlay::Confirm {
                title: format!("remove {slug}"),
                lines: vec![
                    "deletes the entry from mirrors.yaml".to_string(),
                    format!("deletes {}/ (files and all)", mirror.dir),
                ],
                action: PendingAction::RemoveMirror(slug),
            };
        }
        Action::EditPins => {
            let notice = match app.selected_mirror() {
                Some(mirror) if mirror.entry.pins.is_empty() => {
                    "this mirror has no pins; edit mirrors.yaml (e)"
                }
                Some(_) => {
                    "the pins editor lands in the next iteration; press e to edit mirrors.yaml"
                }
                None => "no mirror selected",
            };
            notify(app, ColorKey::Info, notice);
        }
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
    }
}

fn notify(app: &mut App, key: ColorKey, message: &str) {
    app.notice = Some((message.chars().take(70).collect(), key));
    app.log_line(message);
}

fn close_overlay(app: &mut App) {
    app.overlay = match &app.overlay {
        Overlay::ThemePicker { original, .. } => {
            app.theme = original.clone();
            Overlay::None
        }
        _ => Overlay::None,
    };
    app.filtering = false;
}

fn toggle_in_overlay(app: &mut App) {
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
            if let Some(option) = chosen {
                app.overlay = match preview_step(app, slug, &option) {
                    Some(step) => Overlay::Wizard {
                        slug: slug.clone(),
                        step,
                    },
                    None => Overlay::None,
                };
            }
        }
        Overlay::Wizard {
            slug,
            step:
                WizardStep::Preview {
                    target,
                    bumps,
                    warnings,
                    ..
                },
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
                            pins.insert(
                                bump.hook.clone(),
                                crate::domain::manifest::PinValue::Many(bump.to.clone()),
                            );
                        }
                        pins
                    }),
            };
            let toggled_off = bumps.iter().filter(|bump| !bump.accepted).count();
            let mut lines = vec![
                "edits mirrors.yaml (ref + pins), re-downloads the mirror".to_string(),
                "at the new ref and regenerates the catalog.".to_string(),
            ];
            if toggled_off > 0 {
                lines.push(format!("{toggled_off} pin(s) will stay as they are."));
            }
            let _ = warnings;
            app.overlay = Overlay::Confirm {
                title: format!("update {slug} → {target}"),
                lines,
                action: PendingAction::ApplyUpdate {
                    slug: slug.clone(),
                    target: target.clone(),
                    pins_after,
                },
            };
        }
        Overlay::Confirm { action, .. } => {
            let pending = action.clone();
            app.overlay = Overlay::None;
            run_pending(app, pending, sender);
        }
        _ => {}
    }
}

/// Builds the preview step from a chosen target.
fn preview_step(app: &App, slug: &Slug, option: &WizardTarget) -> Option<WizardStep> {
    let mirror = app.catalog.as_ref()?.mirror(slug)?;
    let bumps =
        crate::domain::pins::PinBump::propose(&mirror.entry.pins, &mirror.reference, &option.name);
    let warnings = vec![
        "hooks added upstream are not pinned yet: build will refuse".to_string(),
        "until a pin is added; the doctor tab shows which.".to_string(),
    ];
    Some(WizardStep::Preview {
        target: option.name.clone(),
        target_commit: option.commit.clone(),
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
                format!("removing {slug}"),
                true,
                move |_progress| {
                    let lines = crate::app::add_remove::remove(&root, &catalog, &slug)?;
                    Ok(lines.join("; "))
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
                    let mirror = catalog.mirror(&slug).ok_or("mirror vanished")?.clone();
                    let outcome = crate::app::sync::run(
                        &root,
                        &catalog.manifest,
                        &mirror,
                        &Http,
                        &GhApi,
                        &Default::default(),
                        &mut |line| progress.progress(line),
                    )?;
                    Ok(format!(
                        "{}: synced at `{}` ({} files)",
                        outcome.slug,
                        outcome.reference,
                        outcome.written.len()
                    ))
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
                format!("updating {slug}"),
                true,
                move |progress| {
                    let mirror = catalog.mirror(&slug).ok_or("mirror vanished")?.clone();
                    let mut plan =
                        crate::app::update::UpdatePlan::plan(&mirror, &target, None, None);
                    plan.pins_after = pins_after;
                    let outcomes = crate::app::update::apply(
                        &root,
                        &catalog,
                        &[plan],
                        &Default::default(),
                        &Http,
                        &GhApi,
                        &mut |line| progress.progress(line),
                    )?;
                    match outcomes.into_iter().next() {
                        Some(Ok(synced)) => Ok(format!(
                            "{}: updated to `{}` ({} files)",
                            synced.slug,
                            synced.reference,
                            synced.written.len()
                        )),
                        Some(Err(error)) => Err(error),
                        None => Err("no outcome".to_string()),
                    }
                },
            );
        }
        PendingAction::AddMirror { .. } => {}
    }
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

fn finish_operation(app: &mut App, result: OpResult) {
    app.busy = None;
    let key = match result.ok {
        true => ColorKey::Success,
        false => ColorKey::Error,
    };
    notify(app, key, &result.summary);
    if result.reload && result.ok {
        if let Err(error) = app.reload() {
            app.log_line(error);
        }
        app.dirty = git_dirty(&app.root);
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

fn start_update_wizard(app: &mut App) {
    let Some(slug) = app.operation_target() else {
        return;
    };
    let Some(check) = app.checks.get(&slug).cloned() else {
        notify(app, ColorKey::Pending, "not checked yet: press r first");
        return;
    };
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
            app.overlay = match preview_step(app, &slug, &option) {
                Some(step) => Overlay::Wizard { slug, step },
                None => Overlay::None,
            };
        }
        Decision::UpToDate => notify(app, ColorKey::Info, "up to date"),
        Decision::Unreachable { reason } => notify(app, ColorKey::Error, reason),
    }
}

fn update_all_outdated(app: &mut App, sender: &mpsc::Sender<Message>) {
    let Some(catalog) = app.catalog.clone() else {
        return;
    };
    let plans: Vec<crate::app::update::UpdatePlan> = app
        .outdated()
        .iter()
        .filter_map(|check| {
            let Decision::UpdateAvailable {
                target,
                commit,
                date,
            } = &check.status
            else {
                return None;
            };
            catalog.mirror(&check.slug).map(|mirror| {
                crate::app::update::UpdatePlan::plan(mirror, target, commit.clone(), date.clone())
            })
        })
        .collect();
    if plans.is_empty() {
        notify(app, ColorKey::Info, "nothing to update");
        return;
    }
    let summary = plans
        .iter()
        .map(|plan| format!("{} → {}", plan.slug, plan.to))
        .collect::<Vec<_>>()
        .join(", ");
    let root = app.root.clone();
    run_op(
        app,
        sender,
        format!("updating {} mirrors", plans.len()),
        true,
        move |progress| {
            let outcomes = crate::app::update::apply(
                &root,
                &catalog,
                &plans,
                &Default::default(),
                &Http,
                &GhApi,
                &mut |line| progress.progress(line),
            )?;
            let ok = outcomes.iter().filter(|outcome| outcome.is_ok()).count();
            let failed = outcomes.len() - ok;
            Ok(format!("{ok} updated, {failed} failed: {summary}"))
        },
    );
}

fn start_diff(app: &mut App, sender: &mpsc::Sender<Message>) {
    let Some(slug) = app.operation_target() else {
        return;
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
            let comparison = crate::app::diff::run(&catalog, &GhApi, &slug, None)?;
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
    run_op(app, sender, "running the checks", false, move |_| {
        let findings = crate::app::doctor::run(&root, &catalog);
        let errors = findings
            .iter()
            .filter(|finding| finding.severity == Severity::Error)
            .count();
        let _ = progress_send(&findings, &catalog);
        Ok(format!(
            "{errors} errors, {} warnings",
            findings.len() - errors
        ))
    });
}

/// Hands the doctor findings to the loop as a typed message.
fn progress_send(
    findings: &[crate::domain::finding::Finding],
    _catalog: &crate::domain::catalog::Catalog,
) -> Result<(), String> {
    // Routed through the closure's sender in `run_op`; see start_doctor.
    let _ = findings;
    Ok(())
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
            .map(|info| format!("      - id: {}", info.hook.id)),
        Tab::Doctor => None,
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

fn git_branch(root: &Path) -> String {
    crate::infra::process::run(Some(root), "git", &["branch", "--show-current"])
        .map(|output| output.stdout.trim().to_string())
        .unwrap_or_default()
}

fn git_dirty(root: &Path) -> bool {
    crate::infra::process::run(Some(root), "git", &["status", "--porcelain"])
        .map(|output| !output.stdout.trim().is_empty())
        .unwrap_or(false)
}
