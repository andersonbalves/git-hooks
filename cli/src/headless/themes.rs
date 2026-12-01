//! The `theme` subcommand: inspect and export the color themes.

use crate::headless::{stdout_line, stdout_raw};
use crate::infra::paths;
use crate::infra::user_config::UserConfig;
use crate::theme::Theme;

/// `theme list | show [NAME] | dump [NAME] | path`.
pub fn run(command: ThemeCommand, ui: &crate::headless::Ui) -> Result<i32, String> {
    match command {
        ThemeCommand::List => {
            stdout_line(&format!(
                "{:<16} {:<22} {}",
                "role", "value", "what it is for"
            ));
            for (key, color) in ui.theme.entries() {
                let value = color.map_or_else(
                    || "none".to_string(),
                    |color| {
                        // A swatch, so the terminal itself shows the color.
                        format!("{}  {}", crate::theme::ansi(Some(color)), color_name(color))
                    },
                );
                stdout_line(&format!(
                    "{:<16} {:<22} {}",
                    ui.paint(crate::theme::ColorKey::Key, key.name()),
                    value,
                    key.description()
                ));
            }
            stdout_line(&format!("\nactive theme: {}", ui.theme.name));
            Ok(0)
        }
        ThemeCommand::Show { name } => {
            let theme = named_or_active(name.as_deref(), ui)?;
            stdout_line(&format!("theme: {}", theme.name));
            stdout_raw(&format!("{theme}"));
            Ok(0)
        }
        ThemeCommand::Dump { name } => {
            let theme = named_or_active(name.as_deref(), ui)?;
            stdout_raw(&theme.to_toml().to_string());
            Ok(0)
        }
        ThemeCommand::Path => match paths::user_config_path() {
            Some(path) => {
                stdout_line(&format!("{}", path.display()));
                Ok(0)
            }
            None => Err("no user configuration directory could be resolved".to_string()),
        },
    }
}

fn named_or_active(name: Option<&str>, ui: &crate::headless::Ui) -> Result<Theme, String> {
    match name {
        None => Ok(ui.theme.clone()),
        Some(name) => Theme::resolve(
            Some(name),
            &UserConfig::default(),
            paths::themes_dir().as_deref(),
        )
        .map_err(|error| error.to_string()),
    }
}

fn color_name(color: ratatui::style::Color) -> String {
    use ratatui::style::Color::*;
    match color {
        Rgb(red, green, blue) => format!("#{red:02x}{green:02x}{blue:02x}"),
        other => format!("{other:?}").to_lowercase(),
    }
}

/// Which `theme ...` invocation was given.
#[derive(Debug, Clone, PartialEq)]
pub enum ThemeCommand {
    List,
    Show { name: Option<String> },
    Dump { name: Option<String> },
    Path,
}
