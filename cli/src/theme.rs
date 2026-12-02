//! Colors.
//!
//! Every color the tool uses is one of the [`ColorKey`] roles, resolved
//! through a [`Theme`]. No screen picks a color on its own, so a theme
//! changes everything at once and `harness-tui theme list` can name every
//! color with what it is for.

use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;
use std::sync::LazyLock;

use ratatui::style::Color;
use regex::Regex;
use strum::{EnumIter, IntoStaticStr};

use crate::infra::user_config::UserConfig;

/// The 25 color roles. Order is the order they are documented in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, EnumIter, IntoStaticStr)]
#[strum(serialize_all = "snake_case")]
pub enum ColorKey {
    // text
    Base,
    Muted,
    Title,
    Header,
    // chrome
    Border,
    BorderFocus,
    Bg,
    BgTitle,
    Accent,
    AccentFg,
    // tabs and lists
    Tab,
    TabActive,
    TabActiveFg,
    Match,
    ScrollbarThumb,
    // status
    Success,
    Warning,
    Error,
    Info,
    Pending,
    // diff
    DiffAdd,
    DiffRemove,
    DiffMeta,
    // help
    Key,
    HelpGroup,
}

impl ColorKey {
    /// Every role, in documentation order.
    pub const ALL: [ColorKey; 25] = [
        Self::Base,
        Self::Muted,
        Self::Title,
        Self::Header,
        Self::Border,
        Self::BorderFocus,
        Self::Bg,
        Self::BgTitle,
        Self::Accent,
        Self::AccentFg,
        Self::Tab,
        Self::TabActive,
        Self::TabActiveFg,
        Self::Match,
        Self::ScrollbarThumb,
        Self::Success,
        Self::Warning,
        Self::Error,
        Self::Info,
        Self::Pending,
        Self::DiffAdd,
        Self::DiffRemove,
        Self::DiffMeta,
        Self::Key,
        Self::HelpGroup,
    ];

    /// The name used in theme files and in `theme list`.
    pub fn name(self) -> &'static str {
        self.into()
    }

    pub fn group(self) -> &'static str {
        match self {
            Self::Base | Self::Muted | Self::Title | Self::Header => "text",
            Self::Border
            | Self::BorderFocus
            | Self::Bg
            | Self::BgTitle
            | Self::Accent
            | Self::AccentFg => "chrome",
            Self::Tab
            | Self::TabActive
            | Self::TabActiveFg
            | Self::Match
            | Self::ScrollbarThumb => "tabs and lists",
            Self::Success | Self::Warning | Self::Error | Self::Info | Self::Pending => "status",
            Self::DiffAdd | Self::DiffRemove | Self::DiffMeta => "diff",
            Self::Key | Self::HelpGroup => "help",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Base => "default text",
            Self::Muted => "labels, secondary text, inactive hints",
            Self::Title => "pane and dialog titles",
            Self::Header => "table headers and the title bar",
            Self::Border => "pane and dialog borders",
            Self::BorderFocus => "border of the pane that has the focus",
            Self::Bg => "background of every pane (none keeps the terminal's)",
            Self::BgTitle => "background of titles and of the tab bar",
            Self::Accent => "background of the selected row and of highlights",
            Self::AccentFg => "text drawn on top of `accent`",
            Self::Tab => "inactive tabs",
            Self::TabActive => "active tab and its underline",
            Self::TabActiveFg => "text of the active tab",
            Self::Match => "search matches inside rows",
            Self::ScrollbarThumb => "scrollbar handles",
            Self::Success => "up to date, passed, written",
            Self::Warning => "update available, warning",
            Self::Error => "failure, error",
            Self::Info => "progress and informational messages",
            Self::Pending => "not checked yet, disabled",
            Self::DiffAdd => "added lines",
            Self::DiffRemove => "removed lines",
            Self::DiffMeta => "diff file headers and line numbers",
            Self::Key => "key names in footers and in the help",
            Self::HelpGroup => "group headings in the help",
        }
    }
}

/// A color, or `None` to leave whatever the terminal shows.
pub type ColorValue = Option<Color>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Theme {
    pub name: String,
    colors: BTreeMap<ColorKey, ColorValue>,
}

#[derive(Debug, thiserror::Error)]
pub enum ThemeError {
    #[error("unknown theme `{0}`: built-in themes are `dark` and `light`, or pass a theme file")]
    Unknown(String),
    #[error("{path}: {message}")]
    File { path: String, message: String },
    #[error("`{value}` is not a color for `{key}`: use \"#rrggbb\", a color name or \"none\"")]
    Color { key: String, value: String },
}

static HEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^#[0-9a-fA-F]{6}$").expect("valid regex"));

/// A theme with every role set to the given value.
impl Theme {
    fn filled(name: &str, value: ColorValue) -> Self {
        Self {
            name: name.to_string(),
            colors: ColorKey::ALL.iter().map(|key| (*key, value)).collect(),
        }
    }

    /// The built-in theme called `name`.
    pub fn builtin(name: &str) -> Option<Self> {
        match name {
            "dark" => Some(Self::from_pairs(
                "dark",
                &[
                    (ColorKey::Base, Some("#cdd6f4")),
                    (ColorKey::Muted, Some("#6c7086")),
                    (ColorKey::Title, Some("#cdd6f4")),
                    (ColorKey::Header, Some("#89b4fa")),
                    (ColorKey::Border, Some("#45475a")),
                    (ColorKey::BorderFocus, Some("#89b4fa")),
                    (ColorKey::Bg, None),
                    (ColorKey::BgTitle, Some("#313244")),
                    (ColorKey::Accent, Some("#3b4261")),
                    (ColorKey::AccentFg, Some("#cdd6f4")),
                    (ColorKey::Tab, Some("#6c7086")),
                    (ColorKey::TabActive, Some("#89b4fa")),
                    (ColorKey::TabActiveFg, Some("#1e1e2e")),
                    (ColorKey::Match, Some("#f9e2af")),
                    (ColorKey::ScrollbarThumb, Some("#585b70")),
                    (ColorKey::Success, Some("#a6e3a1")),
                    (ColorKey::Warning, Some("#f9e2af")),
                    (ColorKey::Error, Some("#f38ba8")),
                    (ColorKey::Info, Some("#94e2d5")),
                    (ColorKey::Pending, Some("#6c7086")),
                    (ColorKey::DiffAdd, Some("#a6e3a1")),
                    (ColorKey::DiffRemove, Some("#f38ba8")),
                    (ColorKey::DiffMeta, Some("#89b4fa")),
                    (ColorKey::Key, Some("#a6e3a1")),
                    (ColorKey::HelpGroup, Some("#94e2d5")),
                ],
            )),
            "light" => Some(Self::from_pairs(
                "light",
                &[
                    (ColorKey::Base, Some("#4c4f69")),
                    (ColorKey::Muted, Some("#9ca0b0")),
                    (ColorKey::Title, Some("#4c4f69")),
                    (ColorKey::Header, Some("#1e66f5")),
                    (ColorKey::Border, Some("#bcc0cc")),
                    (ColorKey::BorderFocus, Some("#1e66f5")),
                    (ColorKey::Bg, None),
                    (ColorKey::BgTitle, Some("#ccd0da")),
                    (ColorKey::Accent, Some("#bcc0cc")),
                    (ColorKey::AccentFg, Some("#4c4f69")),
                    (ColorKey::Tab, Some("#9ca0b0")),
                    (ColorKey::TabActive, Some("#1e66f5")),
                    (ColorKey::TabActiveFg, Some("#eff1f5")),
                    (ColorKey::Match, Some("#df8e1d")),
                    (ColorKey::ScrollbarThumb, Some("#9ca0b0")),
                    (ColorKey::Success, Some("#40a02b")),
                    (ColorKey::Warning, Some("#df8e1d")),
                    (ColorKey::Error, Some("#d20f39")),
                    (ColorKey::Info, Some("#179299")),
                    (ColorKey::Pending, Some("#9ca0b0")),
                    (ColorKey::DiffAdd, Some("#40a02b")),
                    (ColorKey::DiffRemove, Some("#d20f39")),
                    (ColorKey::DiffMeta, Some("#1e66f5")),
                    (ColorKey::Key, Some("#40a02b")),
                    (ColorKey::HelpGroup, Some("#179299")),
                ],
            )),
            _ => None,
        }
    }

    fn from_pairs(name: &str, pairs: &[(ColorKey, Option<&str>)]) -> Self {
        let colors = pairs
            .iter()
            .map(|(key, value)| {
                let parsed = value.and_then(|value| parse_color(value).ok().flatten());
                (*key, parsed)
            })
            .collect();
        Self {
            name: name.to_string(),
            colors,
        }
    }

    /// A theme without any color, for `--no-color` and `NO_COLOR`.
    pub fn plain() -> Self {
        Self::filled("plain", None)
    }

    pub fn get(&self, key: ColorKey) -> ColorValue {
        self.colors.get(&key).copied().flatten()
    }

    /// Overrides one role with a color written as in theme files.
    pub fn set(&mut self, key: ColorKey, value: &str) -> Result<(), ThemeError> {
        let parsed = match parse_color(value) {
            Ok(parsed) => parsed,
            Err(()) => {
                return Err(ThemeError::Color {
                    key: key.name().to_string(),
                    value: value.to_string(),
                });
            }
        };
        self.colors.insert(key, parsed);
        Ok(())
    }

    /// The theme in force: the one named on the command line, else the one in
    /// the user's configuration, else `dark`. `[colors]` overrides apply on top.
    pub fn resolve(
        choice: Option<&str>,
        config: &UserConfig,
        themes_dir: Option<&Path>,
    ) -> Result<Self, ThemeError> {
        let named = choice.or(config.theme.as_deref()).unwrap_or("dark");
        let mut theme = Self::load_named(named, themes_dir)?;
        for (key, value) in &config.colors {
            let role = ColorKey::ALL
                .into_iter()
                .find(|candidate| candidate.name() == key)
                .ok_or_else(|| ThemeError::Color {
                    key: key.clone(),
                    value: value.clone(),
                })?;
            theme.set(role, value)?;
        }
        Ok(theme)
    }

    fn load_named(name: &str, themes_dir: Option<&Path>) -> Result<Self, ThemeError> {
        if let Some(theme) = Self::builtin(name) {
            return Ok(theme);
        }
        let candidates: Vec<std::path::PathBuf> = match themes_dir {
            Some(dir) => vec![
                Path::new(name).to_path_buf(),
                dir.join(name),
                dir.join(format!("{name}.toml")),
            ],
            None => vec![Path::new(name).to_path_buf()],
        };
        let Some(path) = candidates.into_iter().find(|path| path.is_file()) else {
            return Err(ThemeError::Unknown(name.to_string()));
        };
        Self::from_file(&path)
    }

    /// A theme file: one `key = "color"` line per role, optionally starting
    /// from a built-in with `based_on`. Roles the file leaves out are
    /// inherited.
    pub fn from_file(path: &Path) -> Result<Self, ThemeError> {
        let read = |message: String| ThemeError::File {
            path: path.display().to_string(),
            message,
        };
        let text = std::fs::read_to_string(path).map_err(|error| read(error.to_string()))?;
        let file: ThemeFile = toml::from_str(&text).map_err(|error| read(error.to_string()))?;
        let mut theme =
            Self::builtin(file.based_on.as_deref().unwrap_or("dark")).ok_or_else(|| {
                read(format!(
                    "unknown `based_on` theme `{}`",
                    file.based_on.unwrap_or_default()
                ))
            })?;
        let overrides: BTreeMap<String, String> = toml::from_str::<toml::Table>(&text)
            .map_err(|error| read(error.to_string()))?
            .into_iter()
            .filter_map(|(key, value)| value.as_str().map(|value| (key, value.to_string())))
            .collect();
        for (key, value) in overrides {
            if key == "based_on" {
                continue;
            }
            let role = ColorKey::ALL
                .into_iter()
                .find(|candidate| candidate.name() == key)
                .ok_or_else(|| read(format!("`{key}` is not a color role")))?;
            theme
                .set(role, &value)
                .map_err(|error| read(error.to_string()))?;
        }
        theme.name = path.file_stem().map_or_else(
            || path.display().to_string(),
            |stem| stem.to_string_lossy().into_owned(),
        );
        Ok(theme)
    }

    /// The whole theme as a commented TOML file, every role included.
    pub fn to_toml(&self) -> String {
        let mut out = format!(
            "# harness-tui theme \"{}\".\n\
             # Values: \"#rrggbb\", a color name (black, red, green, yellow, blue, magenta,\n\
             # cyan, gray, light-red ... light-cyan, white) or \"none\".\n\
             # Roles you leave out are inherited from `based_on`.\n\
             based_on = \"dark\"\n",
            self.name
        );
        let mut group = "";
        for key in ColorKey::ALL {
            if key.group() != group {
                group = key.group();
                out.push_str(&format!("\n# {}\n", group.to_uppercase()));
            }
            let value = self
                .get(key)
                .map_or_else(|| "\"none\"".to_string(), color_text);
            out.push_str(&format!(
                "# {}\n{} = {}\n",
                key.description(),
                key.name(),
                value
            ));
        }
        out
    }

    /// Every role with its value, for `theme list`.
    pub fn entries(&self) -> Vec<(ColorKey, ColorValue)> {
        ColorKey::ALL
            .into_iter()
            .map(|key| (key, self.get(key)))
            .collect()
    }
}

#[derive(serde::Deserialize)]
struct ThemeFile {
    based_on: Option<String>,
}

/// `#rrggbb`, a color name, or `none`. The outer `Result` tells an unreadable
/// value apart from the readable value `none`.
fn parse_color(text: &str) -> Result<ColorValue, ()> {
    let text = text.trim();
    if text.is_empty() || text.eq_ignore_ascii_case("none") {
        return Ok(None);
    }
    if HEX.is_match(text) {
        let byte = |range: std::ops::Range<usize>| u8::from_str_radix(&text[range], 16).ok();
        return match (byte(1..3), byte(3..5), byte(5..7)) {
            (Some(red), Some(green), Some(blue)) => Ok(Some(Color::Rgb(red, green, blue))),
            _ => Err(()),
        };
    }
    named_color(text).map(Some).ok_or(())
}

/// ratatui's named colors, as written in theme files.
fn named_color(name: &str) -> Option<Color> {
    use Color::*;
    Some(match name.to_ascii_lowercase().replace('_', "-").as_str() {
        "reset" => Reset,
        "black" => Black,
        "red" => Red,
        "green" => Green,
        "yellow" => Yellow,
        "blue" => Blue,
        "magenta" => Magenta,
        "cyan" => Cyan,
        "gray" | "grey" => Gray,
        "dark-gray" | "dark-grey" => DarkGray,
        "light-red" => LightRed,
        "light-green" => LightGreen,
        "light-yellow" => LightYellow,
        "light-blue" => LightBlue,
        "light-magenta" => LightMagenta,
        "light-cyan" => LightCyan,
        "white" => White,
        _ => return None,
    })
}

/// The name of a color, without quotes.
fn color_name(color: Color) -> String {
    use Color::*;
    match color {
        Reset => "reset".to_string(),
        Rgb(red, green, blue) => format!("#{red:02x}{green:02x}{blue:02x}"),
        Black => "black".to_string(),
        Red => "red".to_string(),
        Green => "green".to_string(),
        Yellow => "yellow".to_string(),
        Blue => "blue".to_string(),
        Magenta => "magenta".to_string(),
        Cyan => "cyan".to_string(),
        Gray => "gray".to_string(),
        DarkGray => "dark-gray".to_string(),
        LightRed => "light-red".to_string(),
        LightGreen => "light-green".to_string(),
        LightYellow => "light-yellow".to_string(),
        LightBlue => "light-blue".to_string(),
        LightMagenta => "light-magenta".to_string(),
        LightCyan => "light-cyan".to_string(),
        White => "white".to_string(),
        Indexed(index) => format!("indexed-{index}"),
    }
}

/// A color as written back into a theme file.
fn color_text(color: Color) -> String {
    format!("\"{}\"", color_name(color))
}

/// A color as an ANSI escape sequence, for output outside the interface.
/// `None` resets to the terminal default.
pub fn ansi(color: ColorValue) -> String {
    use Color::*;
    let code: String = match color {
        None | Some(Reset) => "0".to_string(),
        Some(Rgb(red, green, blue)) => format!("38;2;{red};{green};{blue}"),
        Some(named) => match named {
            Black => "30",
            Red => "31",
            Green => "32",
            Yellow => "33",
            Blue => "34",
            Magenta => "35",
            Cyan => "36",
            Gray => "37",
            DarkGray => "90",
            LightRed => "91",
            LightGreen => "92",
            LightYellow => "93",
            LightBlue => "94",
            LightMagenta => "95",
            LightCyan => "96",
            White => "97",
            _ => "0",
        }
        .to_string(),
    };
    format!("\x1b[{code}m")
}

impl fmt::Display for Theme {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (key, color) in self.entries() {
            writeln!(
                f,
                "{:<16} {}",
                key.name(),
                color.map_or("none".to_string(), color_name)
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use strum::IntoEnumIterator;

    fn plain_config() -> UserConfig {
        UserConfig::default()
    }

    #[test]
    fn there_are_exactly_the_documented_roles_in_documented_order() {
        let names: Vec<&str> = ColorKey::ALL.iter().map(|key| key.name()).collect();
        assert_eq!(names.len(), 25);
        assert_eq!(
            names,
            [
                "base",
                "muted",
                "title",
                "header",
                "border",
                "border_focus",
                "bg",
                "bg_title",
                "accent",
                "accent_fg",
                "tab",
                "tab_active",
                "tab_active_fg",
                "match",
                "scrollbar_thumb",
                "success",
                "warning",
                "error",
                "info",
                "pending",
                "diff_add",
                "diff_remove",
                "diff_meta",
                "key",
                "help_group",
            ]
        );
        assert_eq!(ColorKey::ALL.to_vec(), ColorKey::iter().collect::<Vec<_>>());
        for key in ColorKey::ALL {
            assert!(!key.description().is_empty());
        }
    }

    #[test]
    fn built_in_themes_set_every_role() {
        for name in ["dark", "light"] {
            let theme = Theme::builtin(name).expect("built-in");
            assert_eq!(theme.entries().len(), 25);
            assert_eq!(
                theme.get(ColorKey::Bg),
                None,
                "the terminal background shows through"
            );
            assert!(theme.get(ColorKey::Base).is_some());
        }
        assert!(Theme::builtin("nord").is_none());
    }

    #[test]
    fn colors_parse_from_hex_names_and_none() {
        assert_eq!(
            parse_color("#89B4FA"),
            Ok(Some(Color::Rgb(0x89, 0xb4, 0xfa)))
        );
        assert_eq!(parse_color(" light-cyan "), Ok(Some(Color::LightCyan)));
        assert_eq!(parse_color("none"), Ok(None));
        assert_eq!(parse_color("#fff"), Err(()));
        assert_eq!(parse_color("nope"), Err(()));
    }

    #[test]
    fn a_theme_dumps_and_reads_back_identically() -> Result<(), Box<dyn std::error::Error>> {
        let dark = Theme::builtin("dark").expect("dark");
        let path =
            std::env::temp_dir().join(format!("harness-tui-theme-{}.toml", std::process::id()));
        std::fs::write(&path, dark.to_toml())?;
        let back = Theme::from_file(&path)?;
        std::fs::remove_file(&path)?;
        assert_eq!(back.entries(), dark.entries());
        assert_eq!(
            back.name,
            path.file_stem().unwrap().to_string_lossy(),
            "the file names the theme"
        );
        Ok(())
    }

    #[test]
    fn a_theme_file_inherits_what_it_leaves_out() -> Result<(), Box<dyn std::error::Error>> {
        let path =
            std::env::temp_dir().join(format!("harness-tui-partial-{}.toml", std::process::id()));
        std::fs::write(
            &path,
            "based_on = \"light\"\nerror = \"#ff0000\"\nbg = \"none\"\n",
        )?;
        let theme = Theme::from_file(&path)?;
        std::fs::remove_file(&path)?;
        assert_eq!(
            theme.name,
            format!("harness-tui-partial-{}", std::process::id())
        );
        assert_eq!(theme.get(ColorKey::Error), Some(Color::Rgb(0xff, 0, 0)));
        assert_eq!(
            theme.get(ColorKey::Success),
            Theme::builtin("light").unwrap().get(ColorKey::Success)
        );
        Ok(())
    }

    #[test]
    fn a_bad_theme_file_names_the_problem() {
        let path =
            std::env::temp_dir().join(format!("harness-tui-bad-{}.toml", std::process::id()));
        std::fs::write(&path, "error = \"octarine\"\n").expect("write");
        let error = Theme::from_file(&path).expect_err("invalid color");
        std::fs::remove_file(&path).expect("remove");
        assert!(error.to_string().contains("octarine"), "{error}");
    }

    #[test]
    fn resolution_prefers_the_command_line_then_the_config() {
        assert_eq!(
            Theme::resolve(Some("light"), &plain_config(), None)
                .expect("light")
                .name,
            "light"
        );
        assert_eq!(
            Theme::resolve(None, &plain_config(), None)
                .expect("default")
                .name,
            "dark"
        );
        let mut config = plain_config();
        config.theme = Some("light".into());
        config.colors.insert("error".into(), "#ff0000".into());
        let theme = Theme::resolve(None, &config, None).expect("configured");
        assert_eq!(theme.get(ColorKey::Error), Some(Color::Rgb(0xff, 0, 0)));
        assert!(matches!(
            Theme::resolve(Some("nord"), &plain_config(), None),
            Err(ThemeError::Unknown(_))
        ));
    }

    #[test]
    fn ansi_escapes_distinguish_reset_truecolor_and_named() {
        assert_eq!(ansi(None), "\x1b[0m");
        assert_eq!(ansi(Some(Color::Rgb(1, 2, 3))), "\x1b[38;2;1;2;3m");
        assert_eq!(ansi(Some(Color::LightCyan)), "\x1b[96m");
    }
}
