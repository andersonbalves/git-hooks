//! The bump queue: review every outdated mirror once, then bump them in
//! sequence, one commit each.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, mpsc};

use chrono::Local;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::Line;
use ratatui::widgets::{Clear, Paragraph};

use super::views::{centered, overlay_block, paint, scroll_offset, styled};
use super::{notify, push_overlay, run_op};
use crate::app::commit_flow::{self, QueueReport};
use crate::app::update::{self, UpdatePlan};
use crate::domain::ids::Slug;
use crate::domain::version::may_break;
use crate::infra::git::GitCli;
use crate::infra::github::GhApi;
use crate::infra::http::Http;
use crate::theme::ColorKey;
use crate::tui::state::{App, Message, Overlay};

/// Checks older than this are asked again before a whole batch relies on them.
const FRESH_SECONDS: i64 = 3600;

/// Opens the review, asking upstream first about mirrors without a fresh check.
pub(super) fn start(app: &mut App, sender: &mpsc::Sender<Message>) {
    if app.dirty {
        notify(
            app,
            ColorKey::Warning,
            "working tree has uncommitted changes; commit or clean first",
        );
        return;
    }
    let Some(catalog) = app.catalog.clone() else {
        return;
    };
    let stale: Vec<String> = catalog
        .mirrors
        .iter()
        .filter(|mirror| mirror.entry.enabled)
        .filter(|mirror| {
            app.checks
                .get(&mirror.slug)
                .is_none_or(|checked| app.now - checked.at > FRESH_SECONDS)
        })
        .map(|mirror| mirror.slug.to_string())
        .collect();
    if stale.is_empty() {
        review(app);
        return;
    }
    let label = format!("checking {} mirrors", stale.len());
    run_op(app, sender, label, false, move |progress| {
        let (checks, _) = crate::app::check::run(&catalog, &GhApi, &stale).map_err(|findings| {
            findings
                .iter()
                .map(|finding| finding.line())
                .collect::<Vec<_>>()
                .join("\n")
        })?;
        let _ = progress.progress.send(Message::Checks(checks));
        let _ = progress.progress.send(Message::BumpQueueReady);
        Ok("upstream checked".to_string())
    });
}

/// Lists every outdated mirror, all of them accepted.
pub(super) fn review(app: &mut App) {
    let Some(catalog) = &app.catalog else {
        return;
    };
    let checks: Vec<_> = app
        .checks
        .values()
        .map(|checked| checked.check.clone())
        .collect();
    let mut plans = update::plans(catalog, &checks, None);
    if plans.is_empty() {
        notify(app, ColorKey::Info, "no mirror has an update");
        return;
    }
    plans.sort_by(|a, b| a.slug.cmp(&b.slug));
    push_overlay(
        app,
        Overlay::BumpQueue {
            items: plans.into_iter().map(|plan| (plan, true)).collect(),
            cursor: 0,
        },
    );
}

pub(super) fn accepted(items: &[(UpdatePlan, bool)]) -> Vec<UpdatePlan> {
    items
        .iter()
        .filter(|(_, accepted)| *accepted)
        .map(|(plan, _)| plan.clone())
        .collect()
}

pub(super) fn run(app: &mut App, sender: &mpsc::Sender<Message>, plans: Vec<UpdatePlan>) {
    if plans.is_empty() {
        notify(app, ColorKey::Info, "no mirror selected");
        return;
    }
    if app.busy.is_some() {
        notify(app, ColorKey::Warning, "an operation is already running");
        return;
    }
    let cancel = Arc::new(AtomicBool::new(false));
    app.cancel = Some(Arc::clone(&cancel));
    let root = app.root.clone();
    let label = format!("bumping {} mirrors", plans.len());
    run_op(app, sender, label, true, move |progress| {
        let report = commit_flow::bump_queue(
            &root,
            &plans,
            Local::now().date_naive(),
            &Default::default(),
            &Http,
            &GhApi,
            &GitCli,
            &cancel,
            &mut |line| progress.progress(line),
        );
        summarize(&report)
    });
}

/// A stopped queue is an error only when a mirror failed.
fn summarize(report: &QueueReport) -> Result<String, String> {
    let list = |slugs: &[Slug]| {
        slugs
            .iter()
            .map(|slug| format!("  {slug}"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let done = report.done.len();
    let Some((slug, problem)) = &report.failed else {
        return Ok(match report.remaining.len() {
            0 => format!("{done} mirrors bumped, one commit each"),
            left => format!("queue stopped: {done} bumped, {left} left"),
        });
    };
    let mut text = format!("queue stopped at {slug}\n\n{problem}\n");
    if done > 0 {
        text.push_str(&format!("\nalready committed:\n{}\n", list(&report.done)));
    }
    if !report.remaining.is_empty() {
        text.push_str(&format!("\nnot started:\n{}\n", list(&report.remaining)));
    }
    text.push_str(
        "\nIf the title bar shows `*`, this mirror left files uncommitted: \
         finish them with `Commit catalog change` or discard them before going on.",
    );
    Err(text)
}

pub(super) fn draw(
    frame: &mut Frame,
    app: &App,
    area: Rect,
    items: &[(UpdatePlan, bool)],
    cursor: usize,
) {
    let popup = centered(area, 80, 70);
    frame.render_widget(Clear, popup);
    let height = popup.height.saturating_sub(4) as usize;
    let mut offset = 0;
    scroll_offset(cursor, &mut offset, height, items.len());

    let mut lines: Vec<Line> = items
        .iter()
        .enumerate()
        .skip(offset)
        .take(height)
        .map(|(index, (plan, accepted))| {
            let (mark, key) = match accepted {
                true => ("[x]", ColorKey::Success),
                false => ("[ ]", ColorKey::Muted),
            };
            // A branch keeps its name; what moves is the commit.
            let to = match &plan.target_commit {
                Some(sha) if plan.from == plan.to => &sha[..sha.len().min(7)],
                _ => plan.to.as_str(),
            };
            let pins = match plan.pin_bumps.len() {
                0 => String::new(),
                1 => "  +1 pin".to_string(),
                n => format!("  +{n} pins"),
            };
            let line = Line::from(vec![
                styled(app, key, format!(" {mark} ")),
                styled(app, ColorKey::Base, format!("{:<36}", plan.slug.as_str())),
                styled(app, ColorKey::Muted, plan.from.clone()),
                styled(app, ColorKey::Warning, format!(" → {to}")),
                styled(app, ColorKey::Muted, pins),
                styled(
                    app,
                    ColorKey::Error,
                    match may_break(&plan.from, &plan.to) {
                        true => "  may break",
                        false => "",
                    },
                ),
            ]);
            match index == cursor {
                true => line.style(Style::default().bg(paint(app, ColorKey::Accent))),
                false => line,
            }
        })
        .collect();
    lines.push(Line::from(""));
    lines.push(
        styled(
            app,
            ColorKey::Key,
            " enter bumps in sequence · space toggles · ctrl-d diff · esc cancels",
        )
        .into(),
    );
    let title = format!(
        "bump queue — {} of {} mirrors, one commit each",
        items.iter().filter(|(_, accepted)| *accepted).count(),
        items.len()
    );
    frame.render_widget(
        Paragraph::new(lines).block(overlay_block(app, &title)),
        popup,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_queue_says_what_was_kept_and_what_is_left() {
        let slug = |text| Slug::parse(text).unwrap();
        let report = QueueReport {
            done: vec![slug("a/one")],
            failed: Some((slug("b/two"), "download failed".into())),
            remaining: vec![slug("c/three")],
        };
        let text = summarize(&report).unwrap_err();
        for part in ["b/two", "download failed", "a/one", "c/three"] {
            assert!(text.contains(part), "{part} in {text}");
        }
        let stopped = QueueReport {
            failed: None,
            ..report
        };
        assert_eq!(
            summarize(&stopped).unwrap(),
            "queue stopped: 1 bumped, 1 left"
        );
    }
}
