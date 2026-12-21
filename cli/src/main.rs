//! Command-line entry point. Parsing and dispatch only: the behavior lives
//! in `app`, the output conventions in `headless`.

use std::io::IsTerminal as _;
use std::path::PathBuf;
use std::process::ExitCode;

use chrono::Local;
use clap::{Parser, Subcommand};
use serde::Serialize;

use harness_tui::app::{build, commit_flow, load, release_flow, verify};
use harness_tui::domain::finding::Finding;
use harness_tui::domain::policy;
use harness_tui::domain::release::CatalogCommit;
use harness_tui::headless::{self, Ui, stdout_line};
use harness_tui::infra::git::{GitCli, GitOps};
use harness_tui::infra::github::Mergeability;
use harness_tui::infra::paths;

#[derive(Parser)]
#[command(
    name = "harness-tui",
    version,
    about = "Administer the git-hooks catalog",
    after_help = "Run with no arguments for the interactive interface. `harness-tui theme list` shows active colors."
)]
struct Cli {
    /// Repository root (default: search upwards for catalog.yaml)
    #[arg(long, global = true)]
    root: Option<PathBuf>,

    /// Render one frame of the interface into a file and exit (development)
    #[arg(long, value_name = "FILE", global = true)]
    dump_frame: Option<PathBuf>,

    /// Which tab --dump-frame renders (mirrors, hooks, doctor or release)
    #[arg(long, value_name = "TAB", global = true)]
    dump_tab: Option<String>,

    /// Theme name or theme file (default: from the user config, else dark)
    #[arg(long, global = true)]
    theme: Option<String>,

    /// Disable colors; NO_COLOR is honored too
    #[arg(long, global = true)]
    no_color: bool,

    /// Print only essentials
    #[arg(long, global = true)]
    quiet: bool,

    /// Absent: open the interface
    #[command(subcommand)]
    command: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    /// List the mirrors and their sync state
    List {
        /// Slugs or unique repository names; all mirrors when omitted
        selectors: Vec<String>,
        #[arg(long, conflicts_with_all = ["yaml", "toml"])]
        json: bool,
        #[arg(long, conflicts_with_all = ["json", "toml"])]
        yaml: bool,
        #[arg(long, conflicts_with_all = ["json", "yaml"])]
        toml: bool,
    },
    /// Check the catalog against the manifest, the locks and the rules
    Verify {
        /// Warnings fail too
        #[arg(long)]
        strict: bool,
        /// Skip the generated-files-are-current check
        #[arg(long)]
        skip_generated: bool,
        #[arg(long)]
        json: bool,
    },
    /// (Re)generate the consolidated manifest, docs, notices and mirror READMEs
    Build {
        /// Fail when outputs are stale, writing nothing
        #[arg(long)]
        check: bool,
    },
    /// Inspect and export the color themes
    Theme {
        #[command(subcommand)]
        command: ThemeCmd,
    },
    /// Ask GitHub which mirrors have updates
    Check {
        /// Slugs or unique repository names; all mirrors when omitted
        selectors: Vec<String>,
        #[arg(long)]
        json: bool,
    },
    /// What changed upstream between the pinned commit and a target
    Diff {
        slug: String,
        /// Target ref (default: the mirror's ref, for branch followers)
        #[arg(long)]
        to: Option<String>,
    },
    /// Bump a single mirror to a newer ref, rebuild, verify and commit on `feat/YYYYMMDD`
    Bump {
        /// Mirror slug (`<owner>/<repo>`) or unique repository name
        selector: String,
        /// Move to this ref instead of the newest proposal
        #[arg(long)]
        to: Option<String>,
        /// Show the plan, commit message and diff, write nothing
        #[arg(long)]
        dry_run: bool,
        /// Leave every pin as it is
        #[arg(long)]
        skip_pins: bool,
        /// Apply and commit without asking
        #[arg(long)]
        yes: bool,
    },
    /// Build, verify and commit a pending single-unit catalog edit (`originals` or manual `pins`)
    Commit {
        /// Optional short summary for an `originals` fix (`fix(originals): <category> - <summary>`)
        #[arg(short, long)]
        message: Option<String>,
        /// Preview the inferred commit subject without committing
        #[arg(long)]
        dry_run: bool,
        /// Commit without asking
        #[arg(long)]
        yes: bool,
    },
    /// Revert the latest unpushed catalog commit on the active `feat/*` branch
    Undo {
        /// Revert without asking
        #[arg(long)]
        yes: bool,
    },
    /// Push the active `feat/*` branch and open (or update) its Pull Request targeting `main`
    Pr {
        /// Preview the PR title and body without pushing or contacting GitHub write APIs
        #[arg(long)]
        dry_run: bool,
        /// Push and open/update PR without asking
        #[arg(long)]
        yes: bool,
    },
    /// Merge an open PR into `main`, update `CHANGELOG.md`, and publish a CalVer tag + Release
    Release {
        /// Open PR number targeting `main` (prompted interactively when omitted on a TTY)
        #[arg(long)]
        pr: Option<u64>,
        /// Preview the calculated CalVer tag, CHANGELOG.md section and release notes
        #[arg(long)]
        dry_run: bool,
        /// Execute without asking
        #[arg(long)]
        yes: bool,
    },
    /// Re-download a mirror's verbatim files at its pinned ref
    Sync {
        /// Slugs or unique repository names; all mirrors when omitted
        selectors: Vec<String>,
        /// Record this commit instead of asking the API (repeatable)
        #[arg(long = "commit", value_name = "SLUG=SHA")]
        commits: Vec<String>,
        /// Record this default branch instead of asking the API (repeatable)
        #[arg(long = "branch", value_name = "SLUG=NAME")]
        branches: Vec<String>,
        /// Do not contact the GitHub API at all
        #[arg(long)]
        no_resolve: bool,
    },
    /// Mirror a new upstream repository and commit on `feat/YYYYMMDD`
    Add {
        slug: String,
        #[arg(long)]
        category: String,
        /// Tag, branch or commit (default: the newest stable tag)
        #[arg(long = "ref")]
        ref_: Option<String>,
        /// A license override, for when detection is known to be wrong
        #[arg(long)]
        license: Option<String>,
        #[arg(long)]
        yes: bool,
    },
    /// Remove a mirror permanently and commit on `feat/YYYYMMDD`
    Remove {
        slug: String,
        #[arg(long)]
        yes: bool,
    },
    /// Enable a disabled mirror, download its files, regenerate outputs and commit
    Enable {
        slug: String,
        #[arg(long)]
        yes: bool,
    },
    /// Disable a mirror: keep its manifest entry, remove local files, regenerate outputs and commit
    Disable {
        slug: String,
        #[arg(long)]
        yes: bool,
    },
    /// Rules, checksums, environment and freshness in one report
    Doctor {
        /// Apply the fix the doctor can apply on its own (missing branches)
        #[arg(long)]
        fix: bool,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
enum ThemeCmd {
    /// Every color role of the active theme
    List,
    /// Show a theme's roles and values
    Show {
        /// A built-in name or a theme file (default: the active theme)
        name: Option<String>,
    },
    /// Print a theme as TOML, ready to edit
    Dump {
        /// A built-in name or a theme file (default: the active theme)
        name: Option<String>,
    },
    /// Print the user configuration file path
    Path,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    run(cli)
}

fn run(cli: Cli) -> ExitCode {
    match dispatch(cli) {
        Ok(code) => ExitCode::from(code as u8),
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::from(1)
        }
    }
}

fn today() -> chrono::NaiveDate {
    Local::now().date_naive()
}

/// Runs the interface or one subcommand.
fn dispatch(cli: Cli) -> Result<i32, String> {
    let root = paths::root(cli.root.as_deref())?;

    if let Some(path) = cli.dump_frame {
        let config =
            harness_tui::infra::user_config::UserConfig::load().map_err(|e| e.to_string())?;
        let theme = harness_tui::theme::Theme::resolve(
            cli.theme.as_deref(),
            &config,
            harness_tui::infra::user_config::UserConfig::themes_dir().as_deref(),
        )
        .map_err(|error| error.to_string())?;
        harness_tui::tui::dump_frame(root, theme, &path, cli.dump_tab.as_deref())?;
        return Ok(0);
    }

    let Some(command) = cli.command else {
        let no_color = cli.no_color || std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty());
        let config =
            harness_tui::infra::user_config::UserConfig::load().map_err(|e| e.to_string())?;
        let theme = match no_color {
            true => harness_tui::theme::Theme::plain(),
            false => harness_tui::theme::Theme::resolve(
                cli.theme.as_deref(),
                &config,
                harness_tui::infra::user_config::UserConfig::themes_dir().as_deref(),
            )
            .map_err(|error| error.to_string())?,
        };
        return harness_tui::tui::run(root, theme, config.symbols).map(|()| 0);
    };

    let ui = Ui::new(cli.theme.as_deref(), cli.no_color, cli.quiet)?;
    let git = GitCli;

    match command {
        Cmd::List {
            selectors,
            json,
            yaml,
            toml,
        } => {
            let format = match (json, yaml, toml) {
                (true, false, false) => headless::list::Format::Json,
                (false, true, false) => headless::list::Format::Yaml,
                (false, false, true) => headless::list::Format::Toml,
                _ => headless::list::Format::Table,
            };
            headless::list::run(&root, &ui, &selectors, format)
        }
        Cmd::Verify {
            strict,
            skip_generated,
            json,
        } => {
            let options = verify::Options {
                strict,
                skip_generated,
            };
            let report = verify::run(&root, &options).map_err(|error| error.to_string())?;
            match json {
                true => stdout_line(
                    &serde_json::to_string_pretty(&JsonReport::new(&report))
                        .map_err(|error| error.to_string())?
                        .to_string(),
                ),
                false => {
                    ui.findings(&report.findings);
                    ui.out(&format!(
                        "verified: {} mirrors, {} hooks, {} files checked; {} errors, {} warnings",
                        report.mirrors,
                        report.hooks,
                        report.verified_files,
                        report.errors().len(),
                        report.warnings().len()
                    ));
                }
            }
            Ok(i32::from(!report.passes(&options)))
        }
        Cmd::Build { check } => {
            let catalog = load::catalog(&root).map_err(|error| error.to_string())?;
            let license_texts = load::license_texts(&root, &catalog);
            let generation = build::generate(&catalog, &license_texts);
            if !generation.is_ok() {
                ui.findings(&generation.findings);
                return Ok(1);
            }
            let hooks = policy::export(&catalog).len();
            if check {
                let stale = build::stale(&root, &generation);
                if stale.is_empty() {
                    ui.out(&format!("catalog is up to date: {hooks} hooks"));
                    return Ok(0);
                }
                for path in &stale {
                    ui.err(&ui.paint(
                        harness_tui::theme::ColorKey::Error,
                        &format!("out of date: {path}"),
                    ));
                }
                ui.err("run `harness-tui build` and commit the result");
                return Ok(1);
            }
            let written = build::write(&root, &generation).map_err(|error| error.to_string())?;
            ui.out(&format!(
                "wrote {hooks} hooks into {} outputs{}",
                generation.outputs.len(),
                match written.len() {
                    0 => " (all current)".to_string(),
                    n => format!("; updated {n}"),
                }
            ));
            for path in &written {
                ui.out(&format!("  {path}"));
            }
            Ok(0)
        }
        Cmd::Theme { command } => match command {
            ThemeCmd::List => headless::themes::run(headless::themes::ThemeCommand::List, &ui),
            ThemeCmd::Show { name } => {
                headless::themes::run(headless::themes::ThemeCommand::Show { name }, &ui)
            }
            ThemeCmd::Dump { name } => {
                headless::themes::run(headless::themes::ThemeCommand::Dump { name }, &ui)
            }
            ThemeCmd::Path => headless::themes::run(headless::themes::ThemeCommand::Path, &ui),
        },
        Cmd::Check { selectors, json } => {
            let catalog = load::catalog(&root).map_err(|error| error.to_string())?;
            let github = crate_gh();
            let (checks, findings) =
                harness_tui::app::check::run(&catalog, github.as_ref(), &selectors).map_err(
                    |findings| {
                        findings
                            .iter()
                            .map(Finding::line)
                            .collect::<Vec<_>>()
                            .join("\n")
                    },
                )?;
            ui.findings(&findings);
            match json {
                true => stdout_line(
                    &serde_json::to_string_pretty(&headless::network::check_rows(&checks))
                        .map_err(|error| error.to_string())?
                        .to_string(),
                ),
                false => {
                    let rows: Vec<_> = checks
                        .iter()
                        .filter_map(|check| Some((catalog.mirror(&check.slug)?, check)))
                        .collect();
                    headless::network::print_checks(&ui, &rows);
                }
            }
            Ok(match checks.iter().any(|check| check.is_outdated()) {
                true => 3,
                false => i32::from(checks.iter().any(|check| {
                    matches!(
                        check.status,
                        harness_tui::domain::check::Decision::Unreachable { .. }
                    )
                })),
            })
        }
        Cmd::Diff { slug, to } => {
            let catalog = load::catalog(&root).map_err(|error| error.to_string())?;
            let github = crate_gh();
            let parsed = resolve_selector(&catalog, &slug)?;
            let comparison =
                harness_tui::app::diff::run(&catalog, github.as_ref(), &parsed, to.as_deref())?;
            headless::network::print_comparison(&ui, &parsed, &comparison);
            Ok(0)
        }
        Cmd::Bump {
            selector,
            to,
            dry_run,
            skip_pins,
            yes,
        } => bump(
            &root,
            &ui,
            &selector,
            to.as_deref(),
            dry_run,
            skip_pins,
            yes,
            &git,
        ),
        Cmd::Commit {
            message,
            dry_run,
            yes,
        } => {
            if !git.is_dirty(&root)? {
                ui.out("working tree is clean: nothing to commit");
                return Ok(0);
            }
            let catalog = load::catalog(&root).map_err(|error| error.to_string())?;
            let inferred =
                commit_flow::infer_catalog_commit(&root, &catalog, &git, message.as_deref())?;
            ui.out(&format!(
                "commit: {}",
                ui.paint(harness_tui::theme::ColorKey::Warning, &inferred.subject())
            ));
            if dry_run {
                ui.out("dry run: nothing committed");
                return Ok(0);
            }
            if !confirm(&ui, yes)? {
                return Ok(2);
            }
            let outcome = commit_flow::commit_pending(&root, today(), message.as_deref(), &git)?;
            ui.out(&outcome.display_summary());
            Ok(0)
        }
        Cmd::Undo { yes } => {
            let branch = git.current_branch(&root)?;
            let last = git
                .commit_subjects_since(&root, "main")?
                .pop()
                .ok_or_else(|| format!("`{branch}` has no commits ahead of `main` to undo"))?;
            ui.out(&format!("undo on `{branch}`: {last}"));
            if !confirm(&ui, yes)? {
                return Ok(2);
            }
            let summary = commit_flow::undo_last_commit(&root, &git)?;
            ui.out(&summary);
            Ok(0)
        }
        Cmd::Pr { dry_run, yes } => {
            let github = crate_gh();
            let plan = release_flow::plan_pr(&root, &git, github.as_ref())?;
            headless::network::print_pr_plan(&ui, &plan);
            if dry_run {
                ui.out("dry run: nothing pushed");
                return Ok(0);
            }
            if !confirm(&ui, yes)? {
                return Ok(2);
            }
            let mut progress = |msg: &str| ui.err(msg);
            let outcome =
                release_flow::execute_pr(&root, &plan, &git, github.as_ref(), &mut progress)?;
            let verb = if outcome.updated_existing {
                "updated"
            } else {
                "opened"
            };
            ui.out(&format!("{verb} PR #{}: {}", outcome.number, outcome.url));
            Ok(0)
        }
        Cmd::Release { pr, dry_run, yes } => {
            let github = crate_gh();
            let unfinished = match pr {
                Some(_) => None,
                None => release_flow::plan_unfinished_release(&root, &git, github.as_ref())?,
            };
            let plan = match unfinished {
                Some(plan) => plan,
                None => {
                    let number = match pr {
                        Some(number) => number,
                        None => select_open_pr(&root, &ui, github.as_ref())?,
                    };
                    release_flow::plan_release(&root, number, today(), &git, github.as_ref())?
                }
            };
            headless::network::print_release_plan(&ui, &plan);
            if dry_run {
                ui.out("dry run: nothing merged or released");
                return Ok(0);
            }
            if !confirm(&ui, yes)? {
                return Ok(2);
            }
            let mut progress = |msg: &str| ui.err(msg);
            let outcome =
                release_flow::execute_release(&root, &plan, &git, github.as_ref(), &mut progress)?;
            ui.out(&format!(
                "released {} (merged PR #{}) -> {}",
                outcome.version, outcome.pr_number, outcome.release_url
            ));
            Ok(0)
        }
        Cmd::Sync {
            selectors,
            commits,
            branches,
            no_resolve,
        } => {
            let catalog = load::catalog(&root).map_err(|error| error.to_string())?;
            let selected = catalog
                .select(&selectors)
                .map_err(|error| error.to_string())?;
            let mirrors: Vec<&harness_tui::domain::catalog::Mirror> = match selectors.is_empty() {
                true => selected
                    .into_iter()
                    .filter(|mirror| mirror.entry.enabled)
                    .collect(),
                false => {
                    for mirror in &selected {
                        if !mirror.entry.enabled {
                            return Err(format!(
                                "`{}` is disabled in mirrors.yaml; run `harness-tui enable {}` first",
                                mirror.slug, mirror.slug
                            ));
                        }
                    }
                    selected
                }
            };
            let options = harness_tui::app::sync::Overrides {
                commit: parse_pairs(&commits)?,
                branch: parse_pairs(&branches)?,
                without_api: no_resolve,
            };
            let github = crate_gh();
            let downloader = harness_tui::infra::http::Http;
            let mut progress = |message: &str| ui.err(message);
            let mut failed = 0;
            for mirror in &mirrors {
                match harness_tui::app::sync::run(
                    &root,
                    &catalog.manifest,
                    mirror,
                    &downloader,
                    github.as_ref(),
                    &options,
                    &mut progress,
                ) {
                    Ok(synced) => {
                        ui.out(&format!(
                            "{}: synced at `{}` ({} written, {} removed){}",
                            synced.slug,
                            synced.reference,
                            synced.written.len(),
                            synced.removed.len(),
                            match synced.notes.is_empty() {
                                true => String::new(),
                                false => format!("; {}", synced.notes.join("; ")),
                            }
                        ));
                    }
                    Err(error) => {
                        ui.err(&ui.paint(
                            harness_tui::theme::ColorKey::Error,
                            &format!("error: {error}"),
                        ));
                        failed += 1;
                    }
                }
            }
            ui.out(&format!(
                "synced {}/{} mirrors; run `harness-tui commit` if lock files changed",
                mirrors.len() - failed,
                mirrors.len()
            ));
            Ok(i32::from(failed > 0))
        }
        Cmd::Add {
            slug,
            category,
            ref_,
            license,
            yes,
        } => {
            let catalog = load::catalog(&root).map_err(|error| error.to_string())?;
            let parsed = harness_tui::domain::ids::Slug::parse(&slug).map_err(|e| e.to_string())?;
            let category =
                harness_tui::domain::ids::Category::parse(&category).map_err(|e| e.to_string())?;
            let github = crate_gh();
            let reference = harness_tui::app::add_remove::resolve_ref(
                github.as_ref(),
                &parsed,
                ref_.as_deref(),
            )?;
            let new = harness_tui::app::add_remove::NewMirror {
                slug: parsed,
                category,
                reference,
                license,
            };
            ui.out(&format!(
                "adding {}: {} at `{}`",
                new.slug, new.category, new.reference
            ));
            if !confirm(&ui, yes)? {
                return Ok(2);
            }
            let options = harness_tui::app::sync::Overrides::default();
            let downloader = harness_tui::infra::http::Http;
            let mut progress = |message: &str| ui.err(message);
            let outcome = commit_flow::add_and_commit(
                &root,
                &catalog,
                &new,
                today(),
                &options,
                &downloader,
                github.as_ref(),
                &git,
                &mut progress,
            )?;
            ui.out(&outcome.display_summary());
            Ok(0)
        }
        Cmd::Doctor { fix, json } => {
            let catalog = load::catalog(&root).map_err(|error| error.to_string())?;
            if fix {
                let github = crate_gh();
                let mut progress = |message: &str| ui.err(message);
                let fixed = harness_tui::app::doctor::fix_branches(
                    &root,
                    &catalog,
                    github.as_ref(),
                    &mut progress,
                )?;
                ui.out(&match fixed.is_empty() {
                    true => "nothing to fix".to_string(),
                    false => format!("filled the branch for {}", fixed.join(", ")),
                });
            }
            let catalog = load::catalog(&root).map_err(|error| error.to_string())?;
            let findings = harness_tui::app::doctor::run(&root, &catalog);
            match json {
                true => println!(
                    "{}",
                    serde_json::to_string_pretty(&findings).map_err(|error| error.to_string())?
                ),
                false => ui.findings(&findings),
            }
            let errors = findings
                .iter()
                .filter(|finding| finding.severity == harness_tui::domain::finding::Severity::Error)
                .count();
            ui.out(&format!(
                "doctor: {} findings",
                ui.paint(
                    harness_tui::theme::ColorKey::Muted,
                    &findings.len().to_string()
                )
            ));
            Ok(i32::from(errors > 0))
        }
        Cmd::Remove { slug, yes } => {
            let catalog = load::catalog(&root).map_err(|error| error.to_string())?;
            let parsed = resolve_selector(&catalog, &slug)?;
            let Some(mirror) = catalog.mirror(&parsed) else {
                return Err(format!("`{parsed}` is not in mirrors.yaml"));
            };
            ui.out(&format!(
                "removing {}: the entry and the directory {} will be deleted",
                parsed, mirror.dir
            ));
            if !confirm(&ui, yes)? {
                return Ok(2);
            }
            let outcome = commit_flow::remove_and_commit(&root, &catalog, &parsed, today(), &git)?;
            ui.out(&outcome.display_summary());
            Ok(0)
        }
        Cmd::Enable { slug, yes } => {
            let catalog = load::catalog(&root).map_err(|error| error.to_string())?;
            let parsed = resolve_selector(&catalog, &slug)?;
            ui.out(&format!("enabling {parsed}"));
            if !confirm(&ui, yes)? {
                return Ok(2);
            }
            let github = crate_gh();
            let downloader = harness_tui::infra::http::Http;
            let options = harness_tui::app::sync::Overrides::default();
            let mut progress = |message: &str| ui.err(message);
            let outcome = commit_flow::enable_and_commit(
                &root,
                &catalog,
                &parsed,
                today(),
                &options,
                &downloader,
                github.as_ref(),
                &git,
                &mut progress,
            )?;
            ui.out(&outcome.display_summary());
            Ok(0)
        }
        Cmd::Disable { slug, yes } => {
            let catalog = load::catalog(&root).map_err(|error| error.to_string())?;
            let parsed = resolve_selector(&catalog, &slug)?;
            let Some(mirror) = catalog.mirror(&parsed) else {
                return Err(format!("`{parsed}` is not in mirrors.yaml"));
            };
            ui.out(&format!(
                "disabling {}: keeps mirrors.yaml entry, removes {}/ and regenerates outputs",
                parsed, mirror.dir
            ));
            if !confirm(&ui, yes)? {
                return Ok(2);
            }
            let outcome = commit_flow::disable_and_commit(&root, &catalog, &parsed, today(), &git)?;
            ui.out(&outcome.display_summary());
            Ok(0)
        }
    }
}

fn select_open_pr(
    root: &std::path::Path,
    ui: &Ui,
    github: &dyn harness_tui::infra::github::GitHubApi,
) -> Result<u64, String> {
    let prs = release_flow::open_release_prs(root, github)?;
    if prs.is_empty() {
        return Err("no open pull requests targeting `main`".to_string());
    }
    ui.out("open pull requests targeting `main`:");
    for pr in &prs {
        let state = match pr.mergeable {
            Mergeability::Mergeable => ui.paint(harness_tui::theme::ColorKey::Success, "mergeable"),
            Mergeability::Conflicting => {
                ui.paint(harness_tui::theme::ColorKey::Error, "CONFLICTING")
            }
            Mergeability::Unknown => ui.paint(harness_tui::theme::ColorKey::Muted, "checking"),
        };
        ui.out(&format!(
            "  #{:<5} {:<24} @{}  [{}]  {}",
            pr.number, pr.head_ref, pr.author, state, pr.title
        ));
    }
    if !std::io::stdin().is_terminal() {
        return Err("pass `--pr <NUMBER>` when running non-interactively".to_string());
    }
    ui.out(&ui.paint(
        harness_tui::theme::ColorKey::Key,
        "enter PR number to release:",
    ));
    let mut input = String::new();
    std::io::stdin()
        .read_line(&mut input)
        .map_err(|error| error.to_string())?;
    let trimmed = input.trim().trim_start_matches('#');
    let chosen: u64 = trimmed
        .parse()
        .map_err(|_| format!("invalid PR number {trimmed:?}"))?;
    if !prs.iter().any(|pr| pr.number == chosen) {
        return Err(format!(
            "PR #{chosen} is not in the open PR list for `main`"
        ));
    }
    Ok(chosen)
}

/// Resolves a command-line selector (slug or unique repository name).
fn resolve_selector(
    catalog: &harness_tui::domain::catalog::Catalog,
    selector: &str,
) -> Result<harness_tui::domain::ids::Slug, String> {
    match harness_tui::domain::ids::Slug::parse(selector) {
        Ok(slug) => Ok(slug),
        Err(_) => {
            let mirror = catalog
                .select(&[selector.to_string()])
                .map_err(|error| error.to_string())?;
            mirror
                .first()
                .map(|mirror| mirror.slug.clone())
                .ok_or_else(|| format!("`{selector}` is not a mirror in mirrors.yaml"))
        }
    }
}

/// The GitHub API through `gh`.
fn crate_gh() -> std::sync::Arc<dyn harness_tui::infra::github::GitHubApi> {
    std::sync::Arc::new(harness_tui::infra::github::GhApi)
}

/// `slug=value` pairs from `--commit`/`--branch`.
fn parse_pairs(pairs: &[String]) -> Result<std::collections::BTreeMap<String, String>, String> {
    pairs
        .iter()
        .map(|pair| match pair.split_once('=') {
            Some((slug, value)) => Ok((slug.to_string(), value.to_string())),
            None => Err(format!("{pair:?}: expected SLUG=VALUE")),
        })
        .collect()
}

/// Asks on the terminal when `--yes` is absent and stdin is a TTY; in scripts
/// a missing `--yes` is a refusal.
fn confirm(ui: &Ui, yes: bool) -> Result<bool, String> {
    if yes {
        return Ok(true);
    }
    if !std::io::stdin().is_terminal() {
        ui.err("not a terminal: pass --yes to proceed non-interactively");
        return Ok(false);
    }
    ui.out(&ui.paint(harness_tui::theme::ColorKey::Key, "proceed? [y/N]"));
    let mut answer = String::new();
    std::io::stdin()
        .read_line(&mut answer)
        .map_err(|error| error.to_string())?;
    Ok(matches!(
        answer.trim().to_ascii_lowercase().as_str(),
        "y" | "yes"
    ))
}

#[allow(clippy::too_many_arguments)]
fn bump(
    root: &std::path::Path,
    ui: &Ui,
    selector: &str,
    to: Option<&str>,
    dry_run: bool,
    skip_pins: bool,
    yes: bool,
    git: &dyn GitOps,
) -> Result<i32, String> {
    let catalog = load::catalog(root).map_err(|error| error.to_string())?;
    let slug = resolve_selector(&catalog, selector)?;
    let Some(mirror) = catalog.mirror(&slug) else {
        return Err(format!("`{slug}` is not in mirrors.yaml"));
    };
    if !mirror.entry.enabled {
        return Err(format!(
            "`{slug}` is disabled in mirrors.yaml; run `harness-tui enable {slug}` first"
        ));
    }

    let github = crate_gh();
    let mut plan = match to {
        Some(explicit) => harness_tui::app::update::UpdatePlan::plan(mirror, explicit, None, None),
        None => {
            let selectors = vec![slug.to_string()];
            let (checks, findings) =
                harness_tui::app::check::run(&catalog, github.as_ref(), &selectors).map_err(
                    |findings| {
                        findings
                            .iter()
                            .map(Finding::line)
                            .collect::<Vec<_>>()
                            .join("\n")
                    },
                )?;
            ui.findings(&findings);
            let plans = harness_tui::app::update::plans(&catalog, &checks, None);
            let Some(first) = plans.into_iter().next() else {
                ui.out(&format!(
                    "{slug}: already up to date at `{}`",
                    mirror.reference
                ));
                return Ok(0);
            };
            first
        }
    };

    if skip_pins {
        plan.pin_bumps.clear();
        plan.pins_after = None;
    }
    if plan.is_noop() {
        ui.out(&format!("{slug}: nothing to update"));
        return Ok(0);
    }

    headless::network::print_plan(ui, &plan);
    let subject = match plan.from != plan.to {
        true => CatalogCommit::MirrorBump {
            slug: slug.clone(),
            from: harness_tui::domain::ids::RefName::parse(&plan.from)
                .map_err(|e| e.to_string())?,
            to: harness_tui::domain::ids::RefName::parse(&plan.to).map_err(|e| e.to_string())?,
        }
        .subject(),
        false => CatalogCommit::MirrorConfigure {
            slug: slug.clone(),
            detail: "sync".to_string(),
        }
        .subject(),
    };
    ui.out(&format!(
        "commit: {}",
        ui.paint(harness_tui::theme::ColorKey::Warning, &subject)
    ));

    let text = harness_tui::app::load::manifest_text(root).map_err(|error| error.to_string())?;
    let edit = harness_tui::app::edit::ManifestEdit::plan(&text, &plan.changes())
        .map_err(|error| error.to_string())?;
    headless::network::print_manifest_diff(ui, &edit);

    if dry_run {
        ui.out("dry run: nothing written or committed");
        return Ok(0);
    }
    if !confirm(ui, yes)? {
        return Ok(2);
    }

    let options = harness_tui::app::sync::Overrides::default();
    let downloader = harness_tui::infra::http::Http;
    let mut progress = |message: &str| ui.err(message);
    let outcome = commit_flow::bump_and_commit(
        root,
        &catalog,
        &plan,
        today(),
        &options,
        &downloader,
        github.as_ref(),
        git,
        &mut progress,
    )?;
    ui.out(&outcome.display_summary());
    Ok(0)
}

/// The `verify --json` schema. Findings serialize with their stable codes.
#[derive(Serialize)]
struct JsonReport<'a> {
    mirrors: usize,
    hooks: usize,
    verified_files: usize,
    findings: &'a [Finding],
}

impl<'a> JsonReport<'a> {
    fn new(report: &'a verify::Report) -> Self {
        Self {
            mirrors: report.mirrors,
            hooks: report.hooks,
            verified_files: report.verified_files,
            findings: &report.findings,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bump_requires_exactly_one_selector_and_update_is_removed() {
        assert!(Cli::try_parse_from(["harness-tui", "bump"]).is_err());
        assert!(Cli::try_parse_from(["harness-tui", "bump", "a/b", "c/d"]).is_err());
        assert!(Cli::try_parse_from(["harness-tui", "update"]).is_err());

        let parsed = Cli::try_parse_from([
            "harness-tui",
            "bump",
            "astral-sh/ruff-pre-commit",
            "--dry-run",
        ])
        .expect("single selector bump parses");
        assert!(matches!(
            parsed.command,
            Some(Cmd::Bump {
                ref selector,
                dry_run: true,
                ..
            }) if selector == "astral-sh/ruff-pre-commit"
        ));
    }

    #[test]
    fn commit_undo_pr_and_release_subcommands_parse_cleanly() {
        assert!(
            Cli::try_parse_from(["harness-tui", "commit", "-m", "fix edge case", "--yes"]).is_ok()
        );
        assert!(Cli::try_parse_from(["harness-tui", "undo", "--yes"]).is_ok());
        assert!(Cli::try_parse_from(["harness-tui", "pr", "--dry-run"]).is_ok());
        assert!(Cli::try_parse_from(["harness-tui", "release", "--pr", "14", "--yes"]).is_ok());
    }
}
