//! Zip archives from the mirror, treated as untrusted input.
//!
//! Only the whitelisted top-level files are read, by name, never extracted to
//! disk by the archive library; symlinks and path tricks are ignored.

use std::io::Read;
use std::sync::LazyLock;

use regex::Regex;

use crate::domain::catalog::HOOKS_FILE;

/// Same whitelist as the catalog policy: the hooks file, license files and
/// notices from the archive's top level, plus the entry's `extra_files`.
static WHITELIST: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^(?:\.pre-commit-hooks\.yaml|(?:LICENSE|LICENCE|NOTICE|COPYING|COPYRIGHT)[^/]*)$",
    )
    .expect("valid regex")
});

/// The whitelisted files of one archive: name to bytes.
pub fn whitelisted(
    blob: &[u8],
    extra: &[String],
) -> Result<std::collections::BTreeMap<String, Vec<u8>>, String> {
    let reader = std::io::Cursor::new(blob);
    let mut archive =
        zip::ZipArchive::new(reader).map_err(|error| format!("not a zip archive: {error}"))?;
    let mut files = std::collections::BTreeMap::new();
    for index in 0..archive.len() {
        let Ok(mut entry) = archive.by_index(index) else {
            continue;
        };
        let Some(name) = entry.name().ok().and_then(|name| clean_name(&name)) else {
            continue;
        };
        if entry.is_dir() || entry.is_symlink() {
            continue;
        }
        if !(WHITELIST.is_match(&name) || extra.iter().any(|file| file == &name)) {
            continue;
        }
        let mut bytes = Vec::new();
        entry
            .read_to_end(&mut bytes)
            .map_err(|error| format!("{name}: {error}"))?;
        files.insert(name, bytes);
    }
    if !files.contains_key(HOOKS_FILE) {
        return Err(format!(
            "the archive holds no {HOOKS_FILE} at its top level"
        ));
    }
    Ok(files)
}

/// Strips the GitHub archive's wrapper directory and rejects anything that
/// could name a file outside the mirror directory.
fn clean_name(name: &str) -> Option<String> {
    let mut parts = name.split('/');
    let root = parts.next()?;
    let rest: Vec<&str> = parts.collect();
    if rest.is_empty() || root.is_empty() {
        // GitHub archives always wrap files in a `<repo>-<ref>/` directory.
        return None;
    }
    let joined = rest.join("/");
    if joined.starts_with('/') || rest.iter().any(|part| *part == ".." || part.is_empty()) {
        return None;
    }
    Some(joined)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    fn archive(entries: &[(&str, &[u8])], symlink: Option<&str>) -> Vec<u8> {
        let mut buffer = std::io::Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut buffer);
            for (name, bytes) in entries {
                zip.start_file(*name, zip::write::SimpleFileOptions::default())
                    .expect("entry");
                zip.write_all(bytes).expect("bytes");
            }
            if let Some(name) = symlink {
                zip.add_symlink(name, "target", zip::write::SimpleFileOptions::default())
                    .expect("symlink");
            }
            zip.finish().expect("finish");
        }
        buffer.into_inner()
    }

    #[test]
    fn keeps_only_whitelisted_top_level_files_and_unwraps_the_root_dir() {
        let blob = archive(
            &[
                ("upstream-v1.0.0/.pre-commit-hooks.yaml", b"- id: a\n"),
                ("upstream-v1.0.0/LICENSE", b"MIT"),
                ("upstream-v1.0.0/NOTICE", b"notice"),
                ("upstream-v1.0.0/README.md", b"ignored"),
                ("upstream-v1.0.0/docs/LICENSE", b"ignored too"),
                ("LICENSE-at-top-level", b"no root dir, ignored"),
            ],
            Some("upstream-v1.0.0/COPYING"),
        );
        let files = whitelisted(&blob, &["setup.py".to_string()]).expect("files");
        assert_eq!(
            files.keys().cloned().collect::<Vec<_>>(),
            [
                ".pre-commit-hooks.yaml".to_string(),
                "LICENSE".to_string(),
                "NOTICE".to_string()
            ],
            "symlinks are skipped, so COPYING is absent"
        );
    }

    #[test]
    fn extra_files_are_taken_and_traversal_is_rejected() {
        let blob = archive(
            &[
                ("upstream-v1.0.0/.pre-commit-hooks.yaml", b"- id: a\n"),
                ("upstream-v1.0.0/setup.py", b"print('hi')"),
                ("upstream-v1.0.0/../../evil.py", b"pwned"),
                ("upstream-v1.0.0", b"dir entry"),
            ],
            None,
        );
        let files = whitelisted(&blob, &["setup.py".to_string()]).expect("files");
        assert!(files.contains_key("setup.py"));
        assert_eq!(files.len(), 2);
    }

    #[test]
    fn an_archive_without_the_hooks_file_is_an_error() {
        let blob = archive(&[("upstream-v1.0.0/README.md", b"nothing")], None);
        let error = whitelisted(&blob, &[]).expect_err("no hooks file");
        assert!(error.contains("no .pre-commit-hooks.yaml"));
        assert!(whitelisted(b"not a zip", &[]).is_err());
    }

    #[test]
    fn names_escape_their_wrapper() {
        assert_eq!(
            clean_name("repo-v1.0.0/docs/x.md"),
            Some("docs/x.md".to_string())
        );
        assert_eq!(clean_name("top-level-file"), None);
        assert_eq!(clean_name("repo/../../evil"), None);
        assert_eq!(clean_name("repo//x"), None);
    }
}
