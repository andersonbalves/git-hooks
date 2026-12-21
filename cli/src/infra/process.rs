//! Child processes: the only way this tool talks to `gh`.
//!
//! Every spawn disables terminal prompts and normalizes the locale, so output
//! never depends on the user's language, and never blocks asking for login.

use std::io;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::domain::finding::{Code, Finding, Subject};

/// What a finished child process had to say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    pub ok: bool,
    pub stdout: String,
    pub stderr: String,
}

impl Output {
    /// Everything the process said, for failures whose cause is rarely on the
    /// first line (Git hooks print every check they ran).
    pub fn details(&self) -> String {
        let text = [self.stderr.trim(), self.stdout.trim()]
            .into_iter()
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        match text.is_empty() {
            true => self.problem(),
            false => text,
        }
    }

    /// The first problem line, for error messages.
    pub fn problem(&self) -> String {
        let line = self
            .stderr
            .lines()
            .chain(self.stdout.lines())
            .find(|line| !line.trim().is_empty());
        match line {
            Some(line) => line.trim().to_string(),
            None => format!("exited with {}", if self.ok { "0" } else { "non-zero" }),
        }
    }
}

/// Runs `program args...` in `dir` with prompts and localization off.
pub fn run(dir: Option<&Path>, program: &str, args: &[&str]) -> io::Result<Output> {
    let mut command = Command::new(program);
    command
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GH_PROMPT_DISABLED", "1")
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(dir) = dir {
        command.current_dir(dir);
    }
    let output = command.output()?;
    Ok(Output {
        ok: output.status.success(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}

/// Whether `program` can be spawned at all.
pub fn available(program: &str) -> bool {
    Command::new(program)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok()
}

/// A finding for when a required tool is missing.
pub fn missing_tool(name: &str, hint: &str) -> Finding {
    Finding::error(
        Code::ToolUnavailable,
        Subject::Catalog,
        format!("`{name}` is not on PATH"),
    )
    .with_hint(hint.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_carries_streams_and_a_problem_line() {
        let out = run(None, "printf", &["hello from stdout\n"]).expect("printf");
        assert!(out.ok);
        assert_eq!(out.stdout, "hello from stdout\n");

        let out = run(None, "sh", &["-c", "echo boom >&2; exit 3"]).expect("sh");
        assert!(!out.ok);
        assert_eq!(out.problem(), "boom");

        let out = run(None, "sh", &["-c", "echo first >&2; echo cause; exit 1"]).expect("sh");
        assert_eq!(out.details(), "first\ncause");
    }

    #[test]
    fn locale_and_prompts_are_disabled_for_the_child() {
        let out = run(None, "sh", &["-c", "echo \"$LC_ALL-$GH_PROMPT_DISABLED\""]).expect("sh");
        assert_eq!(out.stdout.trim(), "C-1");
    }
}
