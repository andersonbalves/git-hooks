//! The headless front end: shared output conventions for the subcommands.
//!
//! * results go to stdout, progress and diagnostics to stderr, so
//!   `harness-tui ... --json | jq` works;
//! * findings render as `error: <subject>: <message>`, colored by severity;
//! * `--no-color` and the `NO_COLOR` variable disable every escape.

pub mod list;
pub mod network;
pub mod themes;

use std::io::{self, Write};

use crate::domain::finding::{Finding, Severity};
use crate::infra::user_config::UserConfig;
use crate::theme::{self, ColorKey, Theme};

/// A stdout line that survives a closed pipe (`... | head`): the write is
/// attempted once and an error is ignored, as conventional CLI tools do.
pub fn stdout_line(text: &str) {
    let mut stdout = io::stdout().lock();
    let _ = writeln!(stdout, "{text}");
    let _ = stdout.flush();
}

/// A stdout fragment without a newline, same contract.
pub fn stdout_raw(text: &str) {
    let mut stdout = io::stdout().lock();
    let _ = write!(stdout, "{text}");
    let _ = stdout.flush();
}

/// Output state shared by every subcommand.
pub struct Ui {
    pub theme: Theme,
    color: bool,
    pub quiet: bool,
}

impl Ui {
    /// Resolves the theme from the command line, the user configuration and
    /// `NO_COLOR`.
    pub fn new(
        theme_choice: Option<&str>,
        no_color: bool,
        quiet: bool,
    ) -> Result<Self, String> {
        let env_no_color = std::env::var_os("NO_COLOR").is_some_and(|value| !value.is_empty());
        match no_color || env_no_color {
            true => Ok(Self {
                theme: Theme::plain(),
                color: false,
                quiet,
            }),
            false => {
                let config = UserConfig::load().map_err(|error| error.to_string())?;
                let themes_dir = UserConfig::themes_dir();
                let theme = Theme::resolve(theme_choice, &config, themes_dir.as_deref())
                    .map_err(|error| error.to_string())?;
                Ok(Self {
                    theme,
                    color: true,
                    quiet,
                })
            }
        }
    }

    /// `text` wrapped in the role's color, plain when colors are off.
    pub fn paint(&self, key: ColorKey, text: &str) -> String {
        match self.color {
            true => format!("{}{text}\x1b[0m", theme::ansi(self.theme.get(key))),
            false => text.to_string(),
        }
    }

    /// A result line; suppressed by `--quiet`.
    pub fn out(&self, text: &str) {
        if !self.quiet {
            stdout_line(text);
        }
    }

    /// Progress or diagnostics; never suppressed.
    pub fn err(&self, text: &str) {
        eprintln!("{text}");
    }

    /// Every finding, one line plus its hint, colored by severity.
    pub fn findings(&self, findings: &[Finding]) {
        for finding in findings {
            let key = match finding.severity {
                Severity::Error => ColorKey::Error,
                Severity::Warning => ColorKey::Warning,
            };
            self.err(&self.paint(key, &finding.line()));
            if let Some(hint) = &finding.hint {
                self.err(&format!("  hint: {}", self.paint(ColorKey::Muted, hint)));
            }
        }
    }
}
