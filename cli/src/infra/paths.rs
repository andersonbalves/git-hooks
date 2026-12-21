//! Where the repository and the user's configuration live.

use std::path::{Path, PathBuf};

use crate::domain::catalog::{CONFIG_FILE, MANIFEST_FILE};

/// The directory holding `catalog.yaml`, starting from `start` and going up.
pub fn find_root(start: &Path) -> Option<PathBuf> {
    start
        .ancestors()
        .find(|candidate| candidate.join(CONFIG_FILE).is_file())
        .map(Path::to_path_buf)
}

/// The root to work on: the explicit one when given, else discovered.
pub fn root(explicit: Option<&Path>) -> Result<PathBuf, String> {
    match explicit {
        Some(path) => {
            let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
            if path.join(CONFIG_FILE).is_file() {
                Ok(path)
            } else {
                Err(format!(
                    "{} is not the repository root (no {CONFIG_FILE})",
                    path.display()
                ))
            }
        }
        None => find_root(&std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
            .ok_or_else(|| {
                format!(
                    "could not find the repository root (no {CONFIG_FILE} above the current directory)"
                )
            }),
    }
}

/// `mirrors.yaml` inside the root.
pub fn manifest_path(root: &Path) -> PathBuf {
    root.join(MANIFEST_FILE)
}

/// The directory user themes are read from.
pub fn themes_dir() -> Option<PathBuf> {
    directories::ProjectDirs::from("", "", "harness-tui")
        .map(|dirs| dirs.config_dir().join("themes"))
}

/// The user's configuration file, if its directory can be resolved.
pub fn user_config_path() -> Option<PathBuf> {
    directories::ProjectDirs::from("", "", "harness-tui")
        .map(|dirs| dirs.config_dir().join("config.toml"))
}

/// Where the last upstream checks of the repository at `root` are remembered.
pub fn check_cache_path(root: &Path) -> Option<PathBuf> {
    let id = super::fs::sha256_hex(root.to_string_lossy().as_bytes());
    directories::ProjectDirs::from("", "", "harness-tui")
        .map(|dirs| dirs.cache_dir().join(format!("checks-{}.json", &id[..16])))
}

/// A path shown relative to `root` when it is inside it, else as given.
pub fn display(path: &Path, root: &Path) -> String {
    path.strip_prefix(root)
        .map(crate::domain::catalog::posix)
        .unwrap_or_else(|_| path.display().to_string())
}
