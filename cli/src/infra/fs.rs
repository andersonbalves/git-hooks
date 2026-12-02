//! Files: reading, atomic writing, digests and walking the catalog tree.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::domain::catalog::HOOKS_FILE;

/// Directories never descended into while looking for hooks files.
const SKIPPED: [&str; 4] = [".git", "target", "node_modules", ".venv"];
/// Guards against symlink loops in the catalog tree.
const MAX_DEPTH: usize = 8;

/// Reads a UTF-8 text file.
pub fn read(path: &Path) -> io::Result<String> {
    fs::read_to_string(path)
}

/// sha256 of `bytes`, lowercase hex.
pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// sha256 of a file, or why it could not be read.
pub fn sha256_file(path: &Path) -> io::Result<String> {
    fs::read(path).map(|bytes| sha256_hex(&bytes))
}

/// Writes a text file so that readers never see a half-written version: the
/// content lands in a temporary file next to the target, then replaces it.
pub fn write_atomic(path: &Path, content: &str) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let name = path.file_name().map_or_else(
        || "file".to_string(),
        |name| name.to_string_lossy().into_owned(),
    );
    let temp = path.with_file_name(format!(".{name}.harness-tui-{parts}.tmp", parts = unique()));
    fs::write(&temp, content)?;
    match fs::rename(&temp, path) {
        Ok(()) => Ok(()),
        Err(error) => {
            let _ = fs::remove_file(&temp);
            Err(error)
        }
    }
}

/// A per-process suffix that keeps temporary names from colliding.
fn unique() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos() as u64);
    nanos
        ^ COUNTER
            .fetch_add(1, Ordering::Relaxed)
            .wrapping_mul(0x9E37_79B9_7F4A_7C15)
}

/// Directories under `<root>/<source_root>` that hold a hooks file, as
/// `/`-separated paths relative to the root, sorted.
pub fn hooks_dirs(root: &Path, source_root: &str) -> io::Result<Vec<String>> {
    let base = root.join(source_root);
    let mut found = Vec::new();
    walk(&base, 0, &mut |dir| {
        if dir.join(HOOKS_FILE).is_file() {
            found.push(crate::domain::catalog::posix(
                dir.strip_prefix(root).unwrap_or(dir),
            ));
        }
    })?;
    found.sort();
    Ok(found)
}

/// Empty directories under `<root>/<source_root>`: leftovers of mirrors
/// that were removed by hand. Sorted, `/`-separated, relative to the root.
pub fn empty_dirs(root: &Path, source_root: &str) -> io::Result<Vec<String>> {
    let base = root.join(source_root);
    let mut found = Vec::new();
    walk(&base, 0, &mut |dir| {
        let empty = fs::read_dir(dir)
            .map(|entries| entries.peekable().next().is_none())
            .unwrap_or(true);
        if empty {
            found.push(crate::domain::catalog::posix(
                dir.strip_prefix(root).unwrap_or(dir),
            ));
        }
    })?;
    found.sort();
    Ok(found)
}

/// Lists a directory's entries as paths, sorted by name.
pub fn sorted_entries(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<Result<_, _>>()?;
    entries.sort();
    Ok(entries)
}

fn walk(dir: &Path, depth: usize, visit: &mut dyn FnMut(&Path)) -> io::Result<()> {
    visit(dir);
    if depth >= MAX_DEPTH {
        return Ok(());
    }
    for entry in sorted_entries(dir)? {
        let is_dir = fs::symlink_metadata(&entry).is_ok_and(|meta| meta.is_dir());
        let skipped = entry
            .file_name()
            .is_some_and(|name| SKIPPED.contains(&name.to_string_lossy().as_ref()));
        if is_dir && !skipped {
            walk(&entry, depth + 1, visit)?;
        }
    }
    Ok(())
}

/// Removes a directory and, when its parent is left empty, the parent too.
/// Succeeds if `dir` is already absent.
pub fn remove_dir_and_empty_parent(dir: &Path) -> io::Result<()> {
    match fs::remove_dir_all(dir) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    }
    if let Some(parent) = dir.parent() {
        let _ = fs::remove_dir(parent);
    }
    Ok(())
}

/// The text and parsed hooks of every hooks file under `source_root`.
pub fn load_hooks(root: &Path, source_root: &str) -> Vec<crate::domain::catalog::LoadedSource> {
    let Ok(dirs) = hooks_dirs(root, source_root) else {
        return Vec::new();
    };
    dirs.into_iter()
        .map(|rel| {
            let content = read(&root.join(&rel).join(HOOKS_FILE))
                .map_err(|error| format!("{rel}/{HOOKS_FILE}: {error}"))
                .and_then(|text| crate::infra::yaml::parse_hooks(&text).map(|hooks| (text, hooks)));
            crate::domain::catalog::LoadedSource { rel, content }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_writes_replace_the_target_and_leave_no_temp_files() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("nested").join("file.txt");
        write_atomic(&path, "one")?;
        write_atomic(&path, "two")?;
        assert_eq!(fs::read_to_string(&path)?, "two");
        assert_eq!(sorted_entries(&dir.path().join("nested"))?.len(), 1);
        Ok(())
    }

    #[test]
    fn hooks_files_are_found_recursively_and_sorted() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        for rel in [
            "pre_commit_hooks/python/originals",
            "pre_commit_hooks/commons/Yelp/detect-secrets",
            "pre_commit_hooks/python/org/tool",
            "pre_commit_hooks/.hidden/deep/thing",
        ] {
            fs::create_dir_all(root.join(rel))?;
            fs::write(root.join(rel).join(HOOKS_FILE), "- id: a\n")?;
        }
        fs::create_dir_all(root.join("pre_commit_hooks/golang/org/leftover"))?;
        let hooks = hooks_dirs(root, "pre_commit_hooks")?;
        assert_eq!(
            hooks,
            [
                "pre_commit_hooks/.hidden/deep/thing",
                "pre_commit_hooks/commons/Yelp/detect-secrets",
                "pre_commit_hooks/python/org/tool",
                "pre_commit_hooks/python/originals",
            ]
        );
        assert_eq!(
            empty_dirs(root, "pre_commit_hooks")?,
            ["pre_commit_hooks/golang/org/leftover"]
        );
        Ok(())
    }

    #[test]
    fn digests_are_lowercase_hex() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn removing_a_mirror_takes_its_empty_parent_along() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let org = dir.path().join("python").join("org");
        fs::create_dir_all(org.join("tool"))?;
        fs::create_dir_all(org.join("other"))?;
        remove_dir_and_empty_parent(&org.join("tool"))?;
        assert!(org.join("other").is_dir(), "a sibling keeps the parent");
        remove_dir_and_empty_parent(&org.join("other"))?;
        assert!(!org.exists(), "an empty parent goes too");
        Ok(())
    }
}
