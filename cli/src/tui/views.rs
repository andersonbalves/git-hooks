//! Pure views: state in, frames out. No I/O, no clock; the spinner frame and
//! everything else the loop knows arrives as arguments.

use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Block, Borders, Clear, List, ListItem, Paragraph, Scrollbar, ScrollbarOrientation,
    ScrollbarState, Wrap,
};

use crate::domain::check::Decision;
use crate::domain::finding::Severity;
use crate::tui::keys::{self, Action, Context};
use crate::tui::state::{App, HooksRow, Overlay, OwnedMirrorRow, Tab, WizardStep};
use ratatui::style::Color;

use crate::theme::ColorKey;

/// `text` clipped to `width`, or padded to it.
fn pad(text: &str, width: usize) -> String {
    let taken: String = text.chars().take(width).collect();
    format!("{taken:<width$}")
}

/// The role's color, or the terminal default when the theme leaves it unset.
pub(super) fn paint(app: &App, key: ColorKey) -> Color {
    match app.theme.get(key) {
        Some(color) => color,
        None => Color::Reset,
    }
}

/// The whole frame: chrome, active tab, overlays.
pub fn draw(frame: &mut Frame, app: &mut App, spinner: usize) {
    let area = frame.area();
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(1),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .split(area);
    title_bar(frame, app, rows[0], spinner);
    tab_bar(frame, app, rows[1]);
    match app.tab {
        Tab::Mirrors => mirrors_tab(frame, app, rows[2]),
        Tab::Hooks => hooks_tab(frame, app, rows[2]),
        Tab::Doctor => doctor_tab(frame, app, rows[2]),
        Tab::Release => super::release::draw(frame, app, rows[2]),
    }
    status_line(frame, app, rows[3]);
    footer(frame, app, rows[4]);
    draw_overlay(frame, app, area);
}

pub(super) fn styled<'a>(app: &App, key: ColorKey, text: impl Into<String>) -> Span<'a> {
    Span::styled(text.into(), Style::default().fg(paint(app, key)))
}

fn dimmed<'a>(app: &App, text: impl Into<String>) -> Span<'a> {
    Span::styled(
        text.into(),
        Style::default()
            .fg(paint(app, ColorKey::Muted))
            .add_modifier(Modifier::DIM),
    )
}

fn toggle_icons(app: &App) -> (&'static str, &'static str) {
    match app.symbols {
        crate::infra::user_config::Symbols::Unicode => ("◉", "○"),
        crate::infra::user_config::Symbols::Ascii => ("*", "o"),
    }
}

fn title_bar(frame: &mut Frame, app: &App, area: Rect, spinner: usize) {
    let style = Style::default().bg(paint(app, ColorKey::BgTitle));
    let mut spans = vec![
        Span::styled(" ", style),
        styled(app, ColorKey::Title, &app.repo_name),
        styled(app, ColorKey::Muted, " · "),
        styled(app, ColorKey::Info, &app.branch),
    ];
    if crate::domain::release::is_work_branch(&app.branch) && app.ahead_commits > 0 {
        let plural = if app.ahead_commits == 1 { "" } else { "s" };
        spans.push(styled(
            app,
            ColorKey::Success,
            format!(" (+{} commit{plural})", app.ahead_commits),
        ));
    }
    if let Some(pr_number) = app.open_pr_number {
        spans.push(styled(app, ColorKey::Key, format!(" · PR #{pr_number}")));
    }
    if app.dirty {
        spans.push(styled(app, ColorKey::Warning, " *"));
    }
    if let Some(busy) = &app.busy {
        let spinner_frames = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
        let symbol = spinner_frames[spinner % spinner_frames.len()];
        spans.push(Span::styled("   ", style));
        spans.push(styled(app, ColorKey::Info, symbol));
        spans.push(styled(app, ColorKey::Info, format!(" {}", busy.label)));
    }
    if let Some((text, key)) = &app.notice {
        spans.push(Span::styled("   ", style));
        spans.push(styled(app, *key, text.clone()));
    }
    let line = Line::from(spans).style(style);
    frame.render_widget(Paragraph::new(line), area);
}

fn tab_bar(frame: &mut Frame, app: &App, area: Rect) {
    let mut spans = Vec::new();
    for (index, tab) in Tab::ALL.iter().enumerate() {
        let active = app.tab == *tab;
        let (fg, bg) = match active {
            true => (ColorKey::TabActiveFg, ColorKey::TabActive),
            false => (ColorKey::Tab, ColorKey::BgTitle),
        };
        let style = Style::default()
            .fg(paint(app, fg))
            .bg(paint(app, bg))
            .add_modifier(match active {
                true => Modifier::BOLD,
                false => Modifier::empty(),
            });
        spans.push(Span::styled(format!("{} ", index + 1), style));
        spans.push(Span::styled(format!("{}  ", tab.title()), style));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

/// Scrolls a cursor so it stays inside `height`, returning the offset.
pub(super) fn scroll_offset(cursor: usize, offset: &mut usize, height: usize, len: usize) {
    if len == 0 || height == 0 {
        *offset = 0;
        return;
    }
    if cursor < *offset {
        *offset = cursor;
    }
    if cursor >= *offset + height {
        *offset = cursor + 1 - height;
    }
    let max_offset = len.saturating_sub(height);
    *offset = (*offset).min(max_offset);
}

fn mirrors_tab(frame: &mut Frame, app: &mut App, area: Rect) {
    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(56), Constraint::Percentage(44)])
        .split(area);
    mirror_list(frame, app, columns[0]);
    mirror_details(frame, app, columns[1]);
}

fn mirror_list(frame: &mut Frame, app: &mut App, area: Rect) {
    let rows: Vec<OwnedMirrorRow> = app
        .filtered_mirrors()
        .into_iter()
        .map(|row| OwnedMirrorRow {
            slug: row.mirror.slug.clone(),
            enabled: row.mirror.entry.enabled,
            reference: row.mirror.reference.clone(),
            status: row.status.cloned(),
            exported: row.exported,
        })
        .collect();
    let inner_height = area.height.saturating_sub(2) as usize;
    let (cursor, mut offset) = (app.mirrors.cursor, app.mirrors.offset);
    scroll_offset(cursor, &mut offset, inner_height, rows.len());
    app.mirrors.offset = offset;

    let (on_icon, off_icon) = toggle_icons(app);

    let items: Vec<ListItem> = rows
        .iter()
        .enumerate()
        .skip(app.mirrors.offset)
        .take(inner_height)
        .map(|(index, row)| {
            let selected = index == app.mirrors.cursor;
            let spans = if !row.enabled {
                vec![
                    dimmed(app, off_icon),
                    Span::raw(" "),
                    dimmed(app, pad(row.slug.as_str(), 34)),
                    Span::raw(" "),
                    dimmed(app, "  -"),
                    Span::raw(" "),
                    dimmed(app, format!("  {}", row.reference)),
                ]
            } else {
                let status = row.status.as_ref();
                let (symbol, key) = app.status_symbol(status);
                let mut spans = vec![
                    styled(app, ColorKey::Success, on_icon),
                    Span::raw(" "),
                    styled(app, ColorKey::Base, pad(row.slug.as_str(), 34)),
                    Span::raw(" "),
                    styled(app, ColorKey::Muted, format!("{:>3}", row.exported)),
                    Span::raw(" "),
                    styled(app, key, symbol),
                    Span::raw(" "),
                ];
                spans.push(styled(app, ColorKey::Muted, row.reference.clone()));
                match status {
                    Some(Decision::UpdateAvailable { target, commit, .. }) => {
                        // A branch keeps its name; what moves is the commit.
                        let to = match commit {
                            Some(sha) if *target == row.reference => &sha[..sha.len().min(7)],
                            _ => target,
                        };
                        spans.push(styled(app, ColorKey::Warning, format!(" → {to}")));
                    }
                    Some(Decision::Unreachable { .. }) => {
                        spans.push(styled(app, ColorKey::Error, " unreachable"));
                    }
                    Some(Decision::UpToDate) | None => {}
                }
                spans
            };
            ListItem::new(Line::from(spans)).style(match selected {
                true => Style::default().bg(paint(app, ColorKey::Accent)),
                false => Style::default(),
            })
        })
        .collect();

    let mut title = match app.filter.text.is_empty() {
        true => "mirrors".to_string(),
        false => format!("mirrors /{}█", app.filter.text),
    };
    let unchecked = rows
        .iter()
        .filter(|row| row.enabled && row.status.is_none())
        .count();
    if unchecked > 0 {
        title.push_str(&format!(" · {unchecked} not checked (ctrl-r)"));
    } else if let Some(oldest) = app.checks.values().map(|checked| checked.at).min() {
        title.push_str(&format!(" · checked {}", app.age(oldest)));
    }
    let block = Block::bordered()
        .title(styled(app, ColorKey::Header, title))
        .border_style(Style::default().fg(paint(app, ColorKey::Border)));
    frame.render_widget(List::new(items).block(block), area);
    frame.render_stateful_widget(
        Scrollbar::new(ScrollbarOrientation::VerticalRight)
            .style(Style::default().fg(paint(app, ColorKey::ScrollbarThumb))),
        area,
        &mut ScrollbarState::new(rows.len()).position(app.mirrors.offset),
    );
}

fn mirror_details(frame: &mut Frame, app: &App, area: Rect) {
    let mut lines: Vec<Line> = Vec::new();
    let Some(mirror) = app.selected_mirror() else {
        lines.push(styled(app, ColorKey::Muted, "no mirrors match the filter").into());
        render_pane(frame, app, area, "details", lines);
        return;
    };
    let slug = &mirror.slug;
    let check = app.checks.get(slug);

    lines.push(field(
        app,
        "state",
        match mirror.entry.enabled {
            true => "active (space disables)",
            false => "disabled — local files removed (space enables)",
        },
    ));
    let upstream = mirror.entry.upstream_url(slug);
    let shown = upstream.trim_start_matches("https://");
    lines.push(field(app, "upstream", shown));
    lines.push(field(app, "category", mirror.entry.category.as_str()));
    lines.push(field(app, "pinned at", &mirror.reference));
    if mirror.entry.enabled {
        match check.map(|checked| &checked.check.status) {
            Some(Decision::UpdateAvailable {
                target,
                commit,
                date,
            }) => {
                lines.push(field(app, "target", target));
                if let Some(date) = date {
                    lines.push(field(app, "released", date));
                }
                if let Some(sha) = commit {
                    lines.push(field(app, "target commit", &sha[..sha.len().min(12)]));
                }
            }
            Some(Decision::UpToDate) => lines.push(field(app, "status", "up to date")),
            Some(Decision::Unreachable { reason }) => lines.push(field(app, "unreachable", reason)),
            None => lines.push(field(app, "status", "not checked yet (ctrl-r)")),
        }
        if let Some(checked) = check {
            lines.push(field(app, "checked", &app.age(checked.at)));
        }
    }
    if let Some(lock) = &mirror.lock {
        lines.push(field(
            app,
            "commit",
            lock.commit
                .as_ref()
                .map_or("unknown", crate::domain::ids::Sha::short),
        ));
        lines.push(field(
            app,
            "synced",
            &lock.synced.map_or("unknown".to_string(), |date| {
                date.format("%Y-%m-%d").to_string()
            }),
        ));
        lines.push(field(
            app,
            "branch",
            lock.branch.as_deref().unwrap_or("unknown"),
        ));
        lines.push(field(app, "files", &lock.files.len().to_string()));
    }
    lines.push(field(
        app,
        "license",
        &mirror
            .effective_license()
            .unwrap_or_else(|| "unknown".to_string()),
    ));
    lines.push(Line::from(""));

    let exported = app
        .export
        .as_ref()
        .and_then(|export| mirror.source.map(|source| &export.hooks[source]))
        .map(Vec::len)
        .unwrap_or(0);
    lines.push(field(app, "hooks", &exported.to_string()));

    let bumps = check
        .and_then(|checked| match &checked.check.status {
            Decision::UpdateAvailable { target, .. } => Some(target),
            _ => None,
        })
        .map_or(Vec::new(), |target| {
            crate::domain::pins::PinBump::propose(&mirror.entry.pins, &mirror.reference, target)
        });
    if !mirror.entry.pins.is_empty() {
        lines.push(styled(app, ColorKey::HelpGroup, "pins").into());
        for (hook, pin) in &mirror.entry.pins {
            let marker = bumps
                .iter()
                .find(|bump| &bump.hook == hook)
                .map(|bump| format!(" → {}", bump.to.to_list().join(", ")))
                .unwrap_or_default();
            lines.push(Line::from(vec![
                styled(app, ColorKey::Base, format!("  {hook}: ")),
                styled(app, ColorKey::Muted, pin.to_list().join(", ")),
                styled(app, ColorKey::Success, marker),
            ]));
        }
    }
    if !mirror.entry.disabled_hooks.is_empty() {
        lines.push(styled(app, ColorKey::HelpGroup, "disabled hooks").into());
        for hook in &mirror.entry.disabled_hooks {
            lines.push(styled(app, ColorKey::Muted, format!("  {hook}")).into());
        }
    }
    if !mirror.entry.drop.is_empty() {
        lines.push(styled(app, ColorKey::HelpGroup, "dropped").into());
        for drop in &mirror.entry.drop {
            lines.push(Line::from(vec![
                styled(app, ColorKey::Base, format!("  {}", drop.id)),
                styled(
                    app,
                    ColorKey::Muted,
                    format!(" — {}", drop.reason.as_deref().unwrap_or("no reason")),
                ),
            ]));
        }
    }
    render_pane(frame, app, area, &slug.to_string(), lines);
}

pub(super) fn field<'a>(app: &'a App, label: &str, value: &str) -> Line<'a> {
    Line::from(vec![
        styled(app, ColorKey::Muted, format!("{label:>13} ")),
        styled(app, ColorKey::Base, value.to_string()),
    ])
}

fn hooks_tab(frame: &mut Frame, app: &mut App, area: Rect) {
    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(45), Constraint::Percentage(55)])
        .split(area);
    hook_list(frame, app, columns[0]);
    hook_details(frame, app, columns[1]);
}

fn hook_list(frame: &mut Frame, app: &mut App, area: Rect) {
    let tree = app.hooks_tree();
    let inner_height = area.height.saturating_sub(2) as usize;
    let (cursor, mut offset) = (app.hooks.cursor, app.hooks.offset);
    scroll_offset(cursor, &mut offset, inner_height, tree.len());
    app.hooks.offset = offset;

    let (on_symbol, off_symbol) = toggle_icons(app);

    let items: Vec<ListItem> = tree
        .iter()
        .enumerate()
        .skip(offset)
        .take(inner_height)
        .map(|(index, row)| {
            let selected = index == app.hooks.cursor;
            let line = match row {
                HooksRow::Group {
                    label,
                    depth,
                    folded,
                    count,
                    active_count,
                    ..
                } => {
                    let marker = if *folded { "▸" } else { "▾" };
                    let indent = "  ".repeat(*depth);
                    if *active_count == 0 && *count > 0 {
                        Line::from(vec![
                            dimmed(app, format!("{indent}{marker} {label}")),
                            dimmed(app, format!("  0/{count}")),
                        ])
                    } else {
                        let badge = if *active_count == *count {
                            styled(app, ColorKey::Muted, format!("  {count}"))
                        } else {
                            styled(app, ColorKey::Muted, format!("  {active_count}/{count}"))
                        };
                        Line::from(vec![
                            styled(app, ColorKey::Header, format!("{indent}{marker} {label}")),
                            badge,
                        ])
                    }
                }
                HooksRow::Leaf(row) => match row.enabled {
                    true => Line::from(vec![
                        Span::raw("    "),
                        styled(app, ColorKey::Success, on_symbol),
                        Span::raw(" "),
                        styled(app, ColorKey::Base, pad(row.id.as_str(), 32)),
                        Span::raw(" "),
                        styled(app, ColorKey::Muted, row.language.clone()),
                    ]),
                    false => Line::from(vec![
                        Span::raw("    "),
                        dimmed(app, off_symbol),
                        Span::raw(" "),
                        dimmed(app, pad(row.id.as_str(), 32)),
                        Span::raw(" "),
                        dimmed(app, row.language.clone()),
                    ]),
                },
            };
            ListItem::new(line).style(match selected {
                true => Style::default().bg(paint(app, ColorKey::Accent)),
                false => Style::default(),
            })
        })
        .collect();

    // Category totals, because folded groups hide their hooks from the tree.
    let (active_shown, total_shown) = tree.iter().fold((0, 0), |(active, total), row| match row {
        HooksRow::Group {
            depth: 0,
            count,
            active_count,
            ..
        } => (active + active_count, total + count),
        _ => (active, total),
    });
    let counts = match active_shown == total_shown {
        true => format!("{total_shown}"),
        false => format!("{active_shown}/{total_shown} active"),
    };
    let title = match app.filter.text.is_empty() {
        true => format!("hooks ({counts})"),
        false => format!("hooks /{}█ ({counts})", app.filter.text),
    };
    let block = Block::bordered()
        .title(styled(app, ColorKey::Header, title))
        .border_style(Style::default().fg(paint(app, ColorKey::Border)));
    frame.render_widget(List::new(items).block(block), area);
    frame.render_stateful_widget(
        Scrollbar::new(ScrollbarOrientation::VerticalRight)
            .style(Style::default().fg(paint(app, ColorKey::ScrollbarThumb))),
        area,
        &mut ScrollbarState::new(tree.len()).position(app.hooks.offset),
    );
}

fn hook_details(frame: &mut Frame, app: &App, area: Rect) {
    let mut lines: Vec<Line> = Vec::new();
    match app.selected_hook() {
        None => lines.push(
            styled(
                app,
                ColorKey::Muted,
                "select a hook; enter folds/unfolds groups, space enables/disables",
            )
            .into(),
        ),
        Some(row) => {
            lines.push(Line::from(styled(app, ColorKey::Title, row.id.to_string())));
            lines.push(Line::from(styled(app, ColorKey::Muted, row.name.clone())));
            lines.push(Line::from(""));
            lines.push(field(
                app,
                "state",
                match row.enabled {
                    true => "active (space disables)",
                    false => "disabled — excluded from generated catalog (space enables)",
                },
            ));
            lines.push(field(app, "description", &row.description));
            lines.push(field(app, "language", &row.language));
            lines.push(field(app, "entry", &row.entry));
            lines.push(field(
                app,
                "stages",
                &match row.stages.is_empty() {
                    true => "all".to_string(),
                    false => row.stages.join(", "),
                },
            ));
            lines.push(field(
                app,
                "pass_filenames",
                &row.pass_filenames.to_string(),
            ));
            lines.push(field(app, "always_run", &row.always_run.to_string()));
            if row.is_mirror {
                lines.push(field(
                    app,
                    "source",
                    &format!("{} ({})", row.source_label, row.source_reference),
                ));
                lines.push(field(app, "license", &row.license));
            } else {
                lines.push(field(app, "source", "original, proprietary"));
            }
            if !row.dependencies.is_empty() {
                lines.push(styled(app, ColorKey::HelpGroup, "installs").into());
                for dependency in &row.dependencies {
                    lines.push(styled(app, ColorKey::Base, format!("  {dependency}")).into());
                }
            }
            lines.push(Line::from(""));
            lines.push(field(app, "directory", &row.source_dir));
        }
    }
    render_pane(frame, app, area, "hook", lines);
}

fn doctor_tab(frame: &mut Frame, app: &mut App, area: Rect) {
    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(56), Constraint::Percentage(44)])
        .split(area);
    let detail = app
        .doctor
        .as_ref()
        .and_then(|findings| findings.get(app.doctor_cursor))
        .map(finding_detail)
        .unwrap_or_default()
        .into_iter()
        .map(|line| styled(app, ColorKey::Base, line).into())
        .collect();
    render_pane(frame, app, columns[1], "finding", detail);
    let area = columns[0];
    let findings = app.doctor.clone().unwrap_or_default();
    let inner_height = area.height.saturating_sub(2) as usize;
    let (cursor, offset) = (app.doctor_cursor, app.doctor_offset);
    let mut offset = offset;
    scroll_offset(cursor, &mut offset, inner_height, findings.len());
    app.doctor_offset = offset;

    let items: Vec<ListItem> = findings
        .iter()
        .enumerate()
        .skip(app.doctor_offset)
        .take(inner_height)
        .map(|(index, finding)| {
            let selected = index == app.doctor_cursor;
            let (key, label) = match finding.severity {
                Severity::Error => (ColorKey::Error, "error  "),
                Severity::Warning => (ColorKey::Warning, "warning"),
            };
            ListItem::new(Line::from(vec![
                styled(app, key, label),
                Span::raw(" "),
                styled(app, ColorKey::Muted, format!("{} ", finding.subject)),
                styled(app, ColorKey::Base, finding.message.clone()),
            ]))
            .style(match selected {
                true => Style::default().bg(paint(app, ColorKey::Accent)),
                false => Style::default(),
            })
        })
        .collect();

    let title = match app.doctor {
        Some(ref findings) => {
            let errors = findings
                .iter()
                .filter(|f| f.severity == Severity::Error)
                .count();
            format!(
                "doctor — {} errors, {} warnings",
                errors,
                findings.len() - errors
            )
        }
        None => "doctor — press ctrl-r in this tab to run the checks".to_string(),
    };
    let block = Block::bordered()
        .title(styled(app, ColorKey::Header, title))
        .border_style(Style::default().fg(paint(app, ColorKey::Border)));
    frame.render_widget(List::new(items).block(block), area);
}

/// Everything a finding has to say, for the side pane and the reader.
pub(super) fn finding_detail(finding: &crate::domain::finding::Finding) -> Vec<String> {
    let mut lines = vec![
        format!("severity: {}", finding.severity.label()),
        format!("code:     {:?}", finding.code),
        format!("subject:  {}", finding.subject),
        String::new(),
        finding.message.clone(),
    ];
    if let Some(hint) = &finding.hint {
        lines.push(String::new());
        lines.push(format!("hint: {hint}"));
    }
    lines
}

pub(super) fn render_pane(frame: &mut Frame, app: &App, area: Rect, title: &str, lines: Vec<Line>) {
    let block = Block::bordered()
        .title(styled(app, ColorKey::Header, title.to_string()))
        .border_style(Style::default().fg(paint(app, ColorKey::Border)));
    let paragraph = Paragraph::new(lines)
        .wrap(Wrap { trim: false })
        .block(block);
    frame.render_widget(paragraph, area);
}

fn status_line(frame: &mut Frame, app: &App, area: Rect) {
    let (outdated, total) = (
        app.checks
            .values()
            .filter(|checked| checked.check.is_outdated())
            .count(),
        app.checks.len(),
    );
    let mut spans = Vec::new();
    if total > 0 {
        spans.push(styled(app, ColorKey::Muted, "updates: "));
        spans.push(styled(
            app,
            ColorKey::Warning,
            format!("{outdated}/{total}"),
        ));
    }
    let hooks = app.export.as_ref().map_or(0, |export| export.len());
    if hooks > 0 {
        if !spans.is_empty() {
            spans.push(styled(app, ColorKey::Muted, " · "));
        }
        spans.push(styled(app, ColorKey::Muted, "hooks: "));
        spans.push(styled(app, ColorKey::Base, hooks.to_string()));
    }
    if !app.log.is_empty() {
        spans.push(Span::raw("  "));
        spans.push(styled(app, ColorKey::Muted, last_log(app)));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn last_log(app: &App) -> String {
    app.log
        .last()
        .map(|line| line.chars().take(60).collect())
        .unwrap_or_default()
}

fn footer(frame: &mut Frame, app: &App, area: Rect) {
    let context = match app.overlay {
        Overlay::None => match app.tab {
            Tab::Mirrors => Context::Mirrors,
            Tab::Hooks => Context::Hooks,
            Tab::Doctor => Context::Doctor,
            Tab::Release => Context::Release,
        },
        _ => Context::Overlay,
    };
    let mut items: Vec<(&str, &str)> = keys::bindings(context)
        .into_iter()
        .filter(|action| action.show_in_footer())
        .map(|action| (action.key(), action.label()))
        .collect();
    let mut pinned: Vec<(&str, &str)> = Vec::new();
    if matches!(app.overlay, Overlay::None) {
        items.push((Action::Build.key(), Action::Build.label()));
        if matches!(app.tab, Tab::Mirrors | Tab::Hooks) && !app.filter.text.is_empty() {
            pinned.push(("esc", "clear filter"));
        } else if app.cancel.is_some() {
            pinned.push(("esc", "stop queue"));
        }
        pinned.extend(
            [Action::Help, Action::Palette, Action::Quit]
                .map(|action| (action.key(), action.label())),
        );
    }
    // The pinned keys always show; the others give way on narrow terminals.
    let width = |(key, label): &(&str, &str)| key.chars().count() + label.chars().count() + 2;
    let mut free = (area.width as usize).saturating_sub(pinned.iter().map(width).sum());
    let fitting = items.into_iter().take_while(|item| {
        let fits = width(item) <= free;
        free = free.saturating_sub(width(item));
        fits
    });
    let spans: Vec<Span> = fitting
        .collect::<Vec<_>>()
        .into_iter()
        .chain(pinned)
        .flat_map(|(key, label)| {
            [
                styled(app, ColorKey::Key, format!(" {key}")),
                styled(app, ColorKey::Muted, format!(" {label}")),
            ]
        })
        .collect();
    frame.render_widget(
        Paragraph::new(Line::from(spans)).alignment(Alignment::Left),
        area,
    );
}

fn draw_overlay(frame: &mut Frame, app: &mut App, area: Rect) {
    match app.overlay.clone() {
        Overlay::None => {}
        Overlay::Help => help_overlay(frame, app, area),
        Overlay::Palette { query, cursor } => palette_overlay(app, frame, area, &query, cursor),
        Overlay::ThemePicker { names, cursor, .. } => {
            theme_overlay(frame, app, area, &names, cursor)
        }
        Overlay::Wizard { slug, step } => wizard_overlay(frame, app, area, &slug, &step),
        Overlay::Confirm {
            title,
            lines,
            scroll,
            ..
        } => confirm_overlay(frame, app, area, &title, &lines, scroll),
        Overlay::BumpQueue { items, cursor } => {
            super::queue::draw(frame, app, area, &items, cursor)
        }
        Overlay::PrPicker { prs, cursor } => pr_picker_overlay(frame, app, area, &prs, cursor),
        Overlay::AddDialog {
            slug,
            category,
            reference,
            focus,
            error,
        } => add_dialog(
            frame, app, area, &slug, &category, &reference, focus, &error,
        ),
        Overlay::EditMirror {
            slug,
            reference,
            license,
            pins,
            new_pin,
            focus,
            error,
            ..
        } => edit_mirror_overlay(
            frame, app, area, &slug, &reference, &license, &pins, &new_pin, focus, &error,
        ),
        Overlay::Reader {
            title,
            lines,
            scroll,
        } => reader_overlay(frame, app, area, &title, &lines, scroll),
    }
}

pub(super) fn centered(area: Rect, percent_x: u16, percent_y: u16) -> Rect {
    let popup = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(area);
    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(popup[1]);
    vertical[1]
}

pub(super) fn overlay_block<'a>(app: &'a App, title: &str) -> Block<'a> {
    Block::bordered()
        .title(styled(app, ColorKey::Title, title.to_string()))
        .border_style(Style::default().fg(paint(app, ColorKey::BorderFocus)))
        .style(Style::default().bg(paint(app, ColorKey::Bg)))
}

fn help_overlay(frame: &mut Frame, app: &mut App, area: Rect) {
    let popup = centered(area, 70, 85);
    frame.render_widget(Clear, popup);
    let mut lines = vec![
        Line::from(styled(app, ColorKey::HelpGroup, "navigate & tabs")),
        Line::from(vec![
            styled(app, ColorKey::Key, "     type"),
            styled(
                app,
                ColorKey::Base,
                "  filter mirrors/hooks directly (backspace edits, esc clears)",
            ),
        ]),
    ];
    for action in keys::bindings(Context::Global) {
        lines.push(help_line(app, action));
    }
    for (group, context) in [
        ("mirrors", Context::Mirrors),
        ("hooks", Context::Hooks),
        ("doctor", Context::Doctor),
        ("release", Context::Release),
        ("release workflow (ctrl-p palette)", Context::Workflow),
    ] {
        lines.push(Line::from(styled(app, ColorKey::HelpGroup, group)));
        for action in keys::bindings(context) {
            lines.push(help_line(app, action));
        }
    }
    lines.push(Line::from(styled(app, ColorKey::HelpGroup, "symbols")));
    for (symbol, meaning) in [
        ("● / !", "an update is available upstream"),
        ("✓ / +", "up to date with the pinned ref"),
        ("✗ / x", "upstream could not be reached"),
        ("? / -", "not checked yet"),
    ] {
        lines.push(Line::from(vec![
            styled(app, ColorKey::Key, symbol),
            styled(app, ColorKey::Muted, format!("  {meaning}")),
        ]));
    }
    let block = overlay_block(app, "help — esc closes").borders(Borders::ALL);
    frame.render_widget(Paragraph::new(lines).block(block), popup);
}

fn help_line<'a>(app: &'a App, action: Action) -> Line<'a> {
    let key_span = match action.key() {
        "" => styled(app, ColorKey::Muted, format!("  {:>7}", "palette")),
        key => styled(app, ColorKey::Key, format!("  {:>7}", key)),
    };
    Line::from(vec![
        key_span,
        styled(app, ColorKey::Base, format!("  {}", action.label())),
    ])
}

fn palette_overlay(app: &mut App, frame: &mut Frame, area: Rect, query: &str, cursor: usize) {
    let popup = centered(area, 58, 50);
    frame.render_widget(Clear, popup);
    let matches: Vec<Action> = keys::all_actions()
        .into_iter()
        .filter(|action| {
            let hay = format!("{} {}", action.key(), action.label()).to_lowercase();
            query.is_empty() || hay.contains(&query.to_lowercase())
        })
        .collect();
    let mut lines = vec![Line::from(vec![
        styled(app, ColorKey::Key, ":"),
        styled(app, ColorKey::Base, format!("{query}█")),
    ])];
    let inner = popup.height.saturating_sub(3) as usize;
    let clamped = cursor.min(matches.len().saturating_sub(1));
    let mut offset = 0;
    scroll_offset(clamped, &mut offset, inner, matches.len());
    for (index, action) in matches.iter().enumerate().skip(offset).take(inner) {
        let selected = index == clamped;
        let key_span = match action.key() {
            "" => styled(app, ColorKey::Muted, format!("  {:>7}  ", "palette")),
            key => styled(app, ColorKey::Key, format!("  {:>7}  ", key)),
        };
        let row = Line::from(vec![key_span, styled(app, ColorKey::Base, action.label())]);
        lines.push(match selected {
            true => row.style(Style::default().bg(paint(app, ColorKey::Accent))),
            false => row,
        });
    }
    let block = overlay_block(app, "command palette — esc closes, enter runs");
    frame.render_widget(Paragraph::new(lines).block(block), popup);
}

fn theme_overlay(frame: &mut Frame, app: &mut App, area: Rect, names: &[String], cursor: usize) {
    let popup = centered(area, 40, 30);
    frame.render_widget(Clear, popup);
    let items: Vec<ListItem> = names
        .iter()
        .enumerate()
        .map(|(index, name)| {
            ListItem::new(Line::from(vec![
                styled(app, ColorKey::Key, name.clone()),
                match index == cursor {
                    true => styled(app, ColorKey::Success, "  ← preview"),
                    false => Span::raw(""),
                },
            ]))
            .style(match index == cursor {
                true => Style::default().bg(paint(app, ColorKey::Accent)),
                false => Style::default(),
            })
        })
        .collect();
    let block = overlay_block(app, "theme — enter applies, esc cancels");
    frame.render_widget(List::new(items).block(block), popup);
}

fn wizard_overlay(
    frame: &mut Frame,
    app: &mut App,
    area: Rect,
    slug: &crate::domain::ids::Slug,
    step: &WizardStep,
) {
    let popup = centered(area, 68, 62);
    frame.render_widget(Clear, popup);
    let mut lines: Vec<Line> = Vec::new();
    match step {
        WizardStep::Target { options, cursor } => {
            lines.push(Line::from(styled(
                app,
                ColorKey::HelpGroup,
                "pick the version to move to",
            )));
            for (index, option) in options.iter().enumerate() {
                let selected = index == *cursor;
                let mut spans = vec![styled(app, ColorKey::Base, format!("  {}", option.name))];
                if let Some(date) = &option.date {
                    spans.push(styled(app, ColorKey::Muted, format!("  {date}")));
                }
                if let Some(sha) = &option.commit {
                    spans.push(styled(
                        app,
                        ColorKey::Muted,
                        format!("  {}", &sha[..sha.len().min(12)]),
                    ));
                }
                if selected {
                    spans.push(styled(app, ColorKey::Success, "  ←"));
                }
                let item_line = Line::from(spans).style(match selected {
                    true => Style::default().bg(paint(app, ColorKey::Accent)),
                    false => Style::default(),
                });
                lines.push(item_line);
            }
            let block = overlay_block(app, &format!("bump {slug} — choose target"));
            frame.render_widget(Paragraph::new(lines).block(block), popup);
        }
        WizardStep::Preview {
            target,
            commit_subject,
            bumps,
            warnings,
            ..
        } => {
            lines.push(Line::from(vec![
                styled(app, ColorKey::Muted, "commit  "),
                styled(app, ColorKey::Warning, commit_subject.clone()),
            ]));
            lines.push(Line::from(""));
            lines.push(Line::from(styled(
                app,
                ColorKey::HelpGroup,
                "pin bumps in mirrors.yaml",
            )));
            if bumps.is_empty() {
                lines.push(styled(app, ColorKey::Muted, "  (no tracked pins changed)").into());
            }
            for (index, bump) in bumps.iter().enumerate() {
                let (mark, key) = match bump.accepted {
                    true => ("[x]", ColorKey::Success),
                    false => ("[ ]", ColorKey::Muted),
                };
                let focused = index == app.wizard_cursor;
                let line = Line::from(vec![
                    styled(app, key, mark),
                    styled(app, ColorKey::Base, format!(" {} ", bump.hook)),
                    styled(app, ColorKey::Muted, bump.from.join(", ")),
                    styled(app, ColorKey::Success, format!(" → {}", bump.to.join(", "))),
                ]);
                lines.push(match focused {
                    true => line.style(Style::default().bg(paint(app, ColorKey::Accent))),
                    false => line,
                });
            }
            if !warnings.is_empty() {
                lines.push(Line::from(""));
                for warning in warnings {
                    lines.push(styled(app, ColorKey::Muted, warning).into());
                }
            }
            lines.push(Line::from(""));
            lines.push(
                styled(
                    app,
                    ColorKey::Key,
                    "enter apply & commit · space toggle pin · v other tag · esc cancel",
                )
                .into(),
            );
            let block = overlay_block(app, &format!("bump {slug} → {target}"));
            frame.render_widget(Paragraph::new(lines).block(block), popup);
        }
    }
}

fn pr_picker_overlay(
    frame: &mut Frame,
    app: &App,
    area: Rect,
    prs: &[crate::infra::github::PullRequest],
    cursor: usize,
) {
    let popup = centered(area, 76, 55);
    frame.render_widget(Clear, popup);
    let items: Vec<ListItem> = prs
        .iter()
        .enumerate()
        .map(|(index, pr)| {
            let selected = index == cursor;
            let (state_key, state_label) = match pr.mergeable {
                crate::infra::github::Mergeability::Mergeable => (ColorKey::Success, "mergeable  "),
                crate::infra::github::Mergeability::Conflicting => (ColorKey::Error, "CONFLICTING"),
                crate::infra::github::Mergeability::Unknown => (ColorKey::Muted, "checking   "),
            };
            ListItem::new(Line::from(vec![
                styled(app, ColorKey::Key, format!(" #{:<5}", pr.number)),
                styled(app, ColorKey::Info, format!("{:<18} ", pr.head_ref)),
                styled(app, ColorKey::Muted, format!("@{:<12} ", pr.author)),
                styled(app, state_key, format!("[{state_label}] ")),
                styled(app, ColorKey::Base, pr.title.clone()),
            ]))
            .style(match selected {
                true => Style::default().bg(paint(app, ColorKey::Accent)),
                false => Style::default(),
            })
        })
        .collect();
    let block = overlay_block(
        app,
        "Generate Release — select open PR targeting `main` (enter previews, esc cancels)",
    );
    frame.render_widget(List::new(items).block(block), popup);
}

fn confirm_overlay(
    frame: &mut Frame,
    app: &App,
    area: Rect,
    title: &str,
    lines: &[String],
    scroll: usize,
) {
    let is_preview = lines.len() > 8;
    let popup = match is_preview {
        true => centered(area, 76, 80),
        false => centered(area, 62, 36),
    };
    frame.render_widget(Clear, popup);

    if !is_preview {
        let mut text: Vec<Line> = lines.iter().map(|line| Line::from(line.clone())).collect();
        text.push(Line::from(""));
        text.push(styled(app, ColorKey::Key, "enter confirms · esc cancels").into());
        let block = overlay_block(app, &format!("{title} — enter confirms"));
        frame.render_widget(Paragraph::new(text).block(block), popup);
        return;
    }

    let inner_height = popup.height.saturating_sub(2) as usize;
    let clamped_scroll = scroll.min(lines.len().saturating_sub(1));
    let shown: Vec<Line> = lines
        .iter()
        .skip(clamped_scroll)
        .take(inner_height)
        .map(|line| {
            if line.starts_with("## ") || line.starts_with("### ") {
                styled(app, ColorKey::HelpGroup, line.clone()).into()
            } else if line.starts_with("- ") {
                styled(app, ColorKey::Base, line.clone()).into()
            } else {
                styled(app, ColorKey::Muted, line.clone()).into()
            }
        })
        .collect();
    let block = overlay_block(
        app,
        &format!("{title} — ↑↓/pgup/pgdn scroll · enter confirms · esc cancels"),
    );
    frame.render_widget(Paragraph::new(shown).block(block), popup);
    frame.render_stateful_widget(
        Scrollbar::new(ScrollbarOrientation::VerticalRight)
            .style(Style::default().fg(paint(app, ColorKey::ScrollbarThumb))),
        popup,
        &mut ScrollbarState::new(lines.len()).position(clamped_scroll),
    );
}

fn input_field<'a>(app: &'a App, label: &str, text: &str, focused: bool) -> Line<'a> {
    let marker = match focused {
        true => "> ",
        false => "  ",
    };
    let cursor = match focused {
        true => "\u{2588}",
        false => "",
    };
    Line::from(vec![
        styled(app, ColorKey::Muted, format!("{marker}{label:<11}")),
        styled(app, ColorKey::Base, format!("{text}{cursor}")),
    ])
}

fn add_dialog(
    frame: &mut Frame,
    app: &mut App,
    area: Rect,
    slug: &crate::tui::state::Input,
    category: &crate::tui::state::Input,
    reference: &crate::tui::state::Input,
    focus: usize,
    error: &Option<String>,
) {
    let popup = centered(area, 55, 32);
    frame.render_widget(Clear, popup);
    let fields = [
        ("<owner>/<repo>", slug),
        ("category", category),
        ("ref (empty=new)", reference),
    ];
    let mut lines: Vec<Line> = Vec::new();
    for (index, (label, input)) in fields.iter().enumerate() {
        lines.push(input_field(app, label, &input.text, index == focus));
    }
    lines.push(Line::from(""));
    match error {
        Some(message) => lines.push(styled(app, ColorKey::Error, message.clone()).into()),
        None => lines.push(
            styled(
                app,
                ColorKey::Muted,
                "tab cycles \u{b7} enter adds \u{b7} esc cancels",
            )
            .into(),
        ),
    }
    let block = overlay_block(app, "install a mirror");
    frame.render_widget(Paragraph::new(lines).block(block), popup);
}

#[allow(clippy::too_many_arguments)]
fn edit_mirror_overlay(
    frame: &mut Frame,
    app: &mut App,
    area: Rect,
    slug: &crate::domain::ids::Slug,
    reference: &crate::tui::state::Input,
    license: &crate::tui::state::Input,
    pins: &[(crate::domain::ids::HookId, crate::tui::state::Input)],
    new_pin: &crate::tui::state::Input,
    focus: usize,
    error: &Option<String>,
) {
    let popup = centered(area, 62, 72);
    frame.render_widget(Clear, popup);
    let idx_new_pin = 2 + pins.len();
    let idx_save = idx_new_pin + 1;
    let idx_uninstall = idx_new_pin + 2;

    let mut focused_line: usize = 0;
    let mut lines: Vec<Line> = Vec::new();

    if focus == 0 {
        focused_line = lines.len();
    }
    lines.push(input_field(app, "ref", &reference.text, focus == 0));

    if focus == 1 {
        focused_line = lines.len();
    }
    lines.push(input_field(app, "license", &license.text, focus == 1));
    lines.push(Line::from(""));
    lines.push(
        styled(
            app,
            ColorKey::HelpGroup,
            "pins \u{2014} ctrl-d removes focused, empty value clears",
        )
        .into(),
    );

    for (index, (hook, input)) in pins.iter().enumerate() {
        let focused = focus == 2 + index;
        if focused {
            focused_line = lines.len();
        }
        let marker = match focused {
            true => "> ",
            false => "  ",
        };
        let cursor = match focused {
            true => "\u{2588}",
            false => "",
        };
        lines.push(Line::from(vec![
            styled(app, ColorKey::Muted, marker),
            styled(app, ColorKey::Base, format!("{:<34}", hook.to_string())),
            styled(app, ColorKey::Base, format!("{}{cursor}", input.text)),
        ]));
    }
    if focus == idx_new_pin {
        focused_line = lines.len();
    }
    lines.push(input_field(
        app,
        "new pin",
        &format!("hook: req \u{2014} {}", new_pin.text),
        focus == idx_new_pin,
    ));

    lines.push(Line::from(""));
    lines.push(styled(app, ColorKey::HelpGroup, "actions").into());

    if focus == idx_save {
        focused_line = lines.len();
    }
    let save_line = Line::from(vec![
        styled(
            app,
            ColorKey::Muted,
            if focus == idx_save { "> " } else { "  " },
        ),
        styled(app, ColorKey::Success, "[ save changes ]"),
    ]);
    lines.push(match focus == idx_save {
        true => save_line.style(Style::default().bg(paint(app, ColorKey::Accent))),
        false => save_line,
    });

    if focus == idx_uninstall {
        focused_line = lines.len();
    }
    let uninstall_line = Line::from(vec![
        styled(
            app,
            ColorKey::Muted,
            if focus == idx_uninstall { "> " } else { "  " },
        ),
        styled(app, ColorKey::Error, format!("[ uninstall {slug} ]")),
    ]);
    lines.push(match focus == idx_uninstall {
        true => uninstall_line.style(Style::default().bg(paint(app, ColorKey::Accent))),
        false => uninstall_line,
    });

    lines.push(Line::from(""));
    match error {
        Some(message) => lines.push(styled(app, ColorKey::Error, message.clone()).into()),
        None => lines.push(
            styled(
                app,
                ColorKey::Muted,
                "tab/\u{2191}\u{2193} navigate \u{b7} ctrl-n add pin \u{b7} ctrl-x uninstall \u{b7} enter confirm \u{b7} esc close",
            )
            .into(),
        ),
    }

    let inner_height = popup.height.saturating_sub(2) as usize;
    let mut scroll = 0;
    scroll_offset(focused_line, &mut scroll, inner_height, lines.len());

    let block = overlay_block(app, &format!("mirror \u{2014} {slug}"));
    frame.render_widget(
        Paragraph::new(lines)
            .block(block)
            .scroll((scroll as u16, 0)),
        popup,
    );
    frame.render_stateful_widget(
        Scrollbar::new(ScrollbarOrientation::VerticalRight)
            .style(Style::default().fg(paint(app, ColorKey::ScrollbarThumb))),
        popup,
        &mut ScrollbarState::new(focused_line.max(inner_height)).position(scroll),
    );
}

fn reader_overlay(
    frame: &mut Frame,
    app: &App,
    area: Rect,
    title: &str,
    lines: &[String],
    scroll: usize,
) {
    let popup = centered(area, 75, 80);
    frame.render_widget(Clear, popup);
    let inner_height = popup.height.saturating_sub(2) as usize;
    let shown: Vec<Line> = lines
        .iter()
        .skip(scroll)
        .take(inner_height)
        .map(|line| match line.starts_with("+") {
            true => styled(app, ColorKey::DiffAdd, line.clone()).into(),
            false => match line.starts_with('-') {
                true => styled(app, ColorKey::DiffRemove, line.clone()).into(),
                false => styled(app, ColorKey::Base, line.clone()).into(),
            },
        })
        .collect();
    let block = overlay_block(app, &format!("{title} — ↑↓/pgup/pgdn scrolls, esc closes"));
    frame.render_widget(
        Paragraph::new(shown)
            .wrap(Wrap { trim: false })
            .block(block),
        popup,
    );
    frame.render_stateful_widget(
        Scrollbar::new(ScrollbarOrientation::VerticalRight)
            .style(Style::default().fg(paint(app, ColorKey::ScrollbarThumb))),
        popup,
        &mut ScrollbarState::new(lines.len()).position(scroll),
    );
}
