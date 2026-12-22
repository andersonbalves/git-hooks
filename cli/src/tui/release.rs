//! The Release tab: where the batch stands and the one step that moves it on.

use std::sync::mpsc;

use chrono::Local;
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::text::Line;

use super::views::{field, render_pane, styled};
use super::{
    notify, open_commit_catalog_confirm, start_finalize_branch, start_generate_release,
    start_release_preview,
};
use crate::app::release_flow::{self, NextStep, ReleaseOverview};
use crate::domain::release::is_work_branch;
use crate::infra::git::GitCli;
use crate::infra::github::{GhApi, GitHubApi, Mergeability};
use crate::theme::ColorKey;
use crate::tui::state::{App, Message};

/// Reads the batch state in the background, without blocking operations.
pub(super) fn refresh(app: &mut App, sender: &mpsc::Sender<Message>) {
    app.release_generation += 1;
    app.release_loading = true;
    let generation = app.release_generation;
    let root = app.root.clone();
    let sender = sender.clone();
    std::thread::spawn(move || {
        let result =
            release_flow::overview(&root, Local::now().date_naive(), &GitCli, &GhApi).map(Box::new);
        let _ = sender.send(Message::ReleaseOverview { generation, result });
    });
}

pub(super) fn receive(
    app: &mut App,
    generation: u64,
    result: Result<Box<ReleaseOverview>, String>,
) {
    if generation != app.release_generation {
        return;
    }
    app.release_loading = false;
    match result {
        Ok(overview) => {
            if overview.github_error.is_none() {
                app.open_pr_number = overview.pr().map(|pr| pr.number);
            }
            app.release_scroll = 0;
            app.release = Some(*overview);
        }
        Err(error) => {
            app.release = None;
            notify(app, ColorKey::Error, &error);
        }
    }
}

/// Finds the branch's open PR for the title bar when a session starts.
pub(super) fn find_open_pr(app: &App, sender: &mpsc::Sender<Message>) {
    if !is_work_branch(&app.branch) {
        return;
    }
    let (root, branch, sender) = (app.root.clone(), app.branch.clone(), sender.clone());
    std::thread::spawn(move || {
        if let Ok(pr) = GhApi.find_open_pr(&root, &branch, "main") {
            let _ = sender.send(Message::PrUpdated(pr.map(|pr| pr.number)));
        }
    });
}

pub(super) fn run_next_step(app: &mut App, sender: &mpsc::Sender<Message>) {
    if app.release_loading {
        notify(app, ColorKey::Info, "still reading the release state");
        return;
    }
    let Some(step) = app.release.as_ref().map(ReleaseOverview::next_step) else {
        refresh(app, sender);
        return;
    };
    match step {
        NextStep::CommitPending => open_commit_catalog_confirm(app),
        NextStep::FinalizeBranch => start_finalize_branch(app, sender),
        NextStep::PublishUnfinished | NextStep::ChooseRelease => {
            start_generate_release(app, sender)
        }
        NextStep::Release(number) => start_release_preview(app, sender, number),
        NextStep::Blocked(reason) => notify(app, ColorKey::Warning, &reason),
        NextStep::Nothing => notify(app, ColorKey::Info, "nothing to release yet"),
    }
}

/// What the next step does, in one sentence.
fn describe(overview: &ReleaseOverview) -> String {
    match overview.next_step() {
        NextStep::CommitPending => "commit the pending catalog change".to_string(),
        NextStep::PublishUnfinished => match overview.unfinished {
            Some((version, number)) => {
                format!("publish {version}: PR #{number} was merged but never tagged")
            }
            None => "publish the unfinished release".to_string(),
        },
        NextStep::FinalizeBranch => match overview.pr() {
            Some(pr) => format!(
                "push {} commit(s) and update PR #{}",
                overview.unpushed, pr.number
            ),
            None => format!(
                "push the branch and open a PR with {} commit(s)",
                overview.commits.len()
            ),
        },
        NextStep::Release(number) => {
            format!("release {} by merging PR #{number}", overview.version)
        }
        NextStep::ChooseRelease => format!(
            "choose which of the {} open PRs to release",
            overview.open_prs.len()
        ),
        NextStep::Blocked(reason) => reason,
        NextStep::Nothing => {
            "nothing to release yet; bump a mirror first (alt-1, then ctrl-b or ctrl-a)".to_string()
        }
    }
}

pub(super) fn draw(frame: &mut Frame, app: &App, area: Rect) {
    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(56), Constraint::Percentage(44)])
        .split(area);
    let title = match app.release_loading {
        true => "release · reading git and GitHub…",
        false => "release",
    };
    let Some(overview) = &app.release else {
        render_pane(frame, app, columns[0], title, Vec::new());
        render_pane(frame, app, columns[1], "changelog", Vec::new());
        return;
    };

    let step = overview.next_step();
    let (key, prefix) = match step {
        NextStep::Blocked(_) => (ColorKey::Error, "blocked"),
        NextStep::Nothing => (ColorKey::Muted, "next"),
        _ => (ColorKey::Key, "enter"),
    };
    let mut lines: Vec<Line> = vec![
        Line::from(vec![
            styled(app, key, format!(" {prefix} → ")),
            styled(app, ColorKey::Base, describe(overview)),
        ]),
        Line::from(""),
        field(app, "branch", &overview.branch),
    ];
    if overview.dirty {
        lines.push(field(app, "working tree", "uncommitted changes"));
    }
    if !overview.changelog.is_empty() {
        lines.push(field(app, "next version", &overview.version.to_string()));
    }
    if let Some(error) = &overview.github_error {
        lines.push(field(app, "GitHub", error));
    }
    lines.push(Line::from(""));

    if !overview.open_prs.is_empty() {
        lines.push(styled(app, ColorKey::HelpGroup, "open pull requests").into());
        for pr in &overview.open_prs {
            let (state_key, state) = match pr.mergeable {
                Mergeability::Mergeable => (ColorKey::Success, "mergeable"),
                Mergeability::Conflicting => (ColorKey::Error, "conflicting"),
                Mergeability::Unknown => (ColorKey::Muted, "checking"),
            };
            lines.push(Line::from(vec![
                styled(app, ColorKey::Key, format!("  #{} ", pr.number)),
                styled(app, ColorKey::Info, format!("{} ", pr.head_ref)),
                styled(app, ColorKey::Muted, format!("@{} ", pr.author)),
                styled(app, state_key, state),
            ]));
        }
        lines.push(Line::from(""));
    }

    if !overview.commits.is_empty() {
        lines.push(
            styled(
                app,
                ColorKey::HelpGroup,
                format!(
                    "commits — {} ahead of main, {} not pushed",
                    overview.commits.len(),
                    overview.unpushed
                ),
            )
            .into(),
        );
        // Newest first, so what is still local is always on screen.
        for (index, subject) in overview.commits.iter().rev().enumerate() {
            let (key, state) = match index < overview.unpushed {
                true => (ColorKey::Warning, "local "),
                false => (ColorKey::Success, "pushed"),
            };
            lines.push(Line::from(vec![
                styled(app, key, format!("  {state} ")),
                styled(app, ColorKey::Base, subject.clone()),
            ]));
        }
    }
    render_pane(frame, app, columns[0], title, lines);

    let changelog = overview
        .changelog
        .lines()
        .skip(app.release_scroll)
        .map(|line| {
            let key = match line.starts_with('#') {
                true => ColorKey::HelpGroup,
                false => ColorKey::Base,
            };
            styled(app, key, line.to_string()).into()
        })
        .collect();
    render_pane(frame, app, columns[1], "changelog preview (↑↓)", changelog);
}
