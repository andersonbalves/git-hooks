//! The user's configuration: `~/.config/harness-tui/config.toml`.
//!
//! ```toml
//! theme = "dark"          # a built-in name or a theme file
//! symbols = "unicode"     # or "ascii", for terminals without them
//!
//! [colors]                # overrides on top of the chosen theme
//! error = "red"
//! ```

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::Deserialize;

use crate::infra::paths;

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct UserConfig {
    /// A built-in theme name or a theme file.
    pub theme: Option<String>,
    pub symbols: Symbols,
    /// Color role overrides, as written in a theme file.
    pub colors: BTreeMap<String, String>,
}

/// How status is drawn in lists.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Symbols {
    #[default]
    Unicode,
    Ascii,
}

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct ConfigError(pub String);

impl UserConfig {
    /// The configuration, or the defaults when there is no file.
    pub fn load() -> Result<Self, ConfigError> {
        let Some(path) = paths::user_config_path() else {
            return Ok(Self::default());
        };
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default());
            }
            Err(error) => return Err(ConfigError(format!("{}: {error}", path.display()))),
        };
        toml::from_str(&text).map_err(|error| ConfigError(format!("{}: {error}", path.display())))
    }

    /// The directory user theme files are looked up in.
    pub fn themes_dir() -> Option<PathBuf> {
        paths::themes_dir()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_config_file_is_optional_and_strict() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("config.toml");
        assert_eq!(
            toml::from_str::<UserConfig>("").expect("empty file"),
            UserConfig::default()
        );
        std::fs::write(
            &path,
            "theme = \"light\"\nsymbols = \"ascii\"\n[colors]\nerror = \"red\"\n",
        )
        .expect("write");
        let text = std::fs::read_to_string(&path).expect("read");
        let config: UserConfig = toml::from_str(&text).expect("valid config");
        assert_eq!(config.theme.as_deref(), Some("light"));
        assert_eq!(config.symbols, Symbols::Ascii);
        assert_eq!(config.colors.get("error").map(String::as_str), Some("red"));
        assert!(
            toml::from_str::<UserConfig>("colour = \"red\"\n").is_err(),
            "typos are rejected"
        );
    }
}
