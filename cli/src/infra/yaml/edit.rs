//! Editing YAML text one block at a time.
//!
//! `mirrors.yaml` is hand-maintained, so it carries comments and an order
//! people chose. A parse-and-re-emit cycle would lose the comments, the way
//! most YAML libraries do; this editor instead locates mapping keys by
//! indentation and replaces only the lines that belong to them. Everything it
//! does not touch stays byte for byte.
//!
//! It knows just enough YAML for that and nothing more. Callers always
//! parse the result back and compare it with what they meant to write
//! (see `app::edit`), so a mis-edit is caught before anything reaches disk.

/// A failed edit. The document is left exactly as it was.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct EditError(String);

/// An in-memory YAML document being edited line by line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Editor {
    lines: Vec<String>,
    trailing_newline: bool,
}

/// A line that opens a mapping key.
#[derive(Debug, Clone, PartialEq, Eq)]
struct KeyLine {
    index: usize,
    indent: usize,
    key: String,
    /// Text after the colon, trimmed. Empty for a block or null value.
    value: String,
}

/// The lines belonging to a key: the key line and everything indented under
/// it, up to (not including) the blank and comment lines that trail them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Block {
    start: usize,
    end: usize,
    value_end: usize,
}

/// Where a missing key goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Placement {
    insert_at: usize,
    indent: usize,
    /// A parent whose inline empty value (`{}`, `null`) must become a bare
    /// key before children can follow it.
    bare: Option<usize>,
}

enum Found {
    Key {
        line: KeyLine,
        block: Block,
        child_indent: Option<usize>,
    },
    Missing(Placement),
}

impl Editor {
    pub fn new(text: &str) -> Self {
        let normalized = text.replace("\r\n", "\n");
        let trailing_newline = normalized.ends_with('\n');
        let lines = normalized
            .trim_end_matches('\n')
            .split('\n')
            .map(str::to_string)
            .collect();
        Self {
            lines,
            trailing_newline,
        }
    }

    pub fn finish(self) -> String {
        self.clone().into_text()
    }

    fn into_text(self) -> String {
        let mut text = self.lines.join("\n");
        if self.trailing_newline && !text.is_empty() {
            text.push('\n');
        }
        text
    }

    /// Whether every key of `path` exists.
    pub fn has(&self, path: &[&str]) -> bool {
        self.find(path)
            .is_ok_and(|found| matches!(found, Found::Key { .. }))
    }

    /// Sets `path` to a single-line value, creating the key if needed.
    pub fn set_scalar(&mut self, path: &[&str], scalar: &str) -> Result<(), EditError> {
        let key = key_text(path)?;
        match self.find(path)? {
            Found::Key { line, block, .. } => {
                let replacement = [format!("{}{}: {scalar}", pad(line.indent), line.key)];
                self.replace(block.start, block.value_end, replacement);
            }
            Found::Missing(placement) => {
                let line = format!("{}{key}: {scalar}", pad(placement.indent));
                self.insert(placement, [line]);
            }
        }
        Ok(())
    }

    /// Sets `path` to a mapping with the given children (relative lines),
    /// creating the key if needed. Empty children give `key: {}`.
    pub fn set_mapping(&mut self, path: &[&str], children: &[String]) -> Result<(), EditError> {
        let key = key_text(path)?;
        match self.find(path)? {
            Found::Key {
                line,
                block,
                child_indent,
            } => {
                let indent = child_indent.unwrap_or(line.indent + 2);
                let replacement = mapping(&line.key, line.indent, indent, children);
                self.replace(block.start, block.value_end, replacement);
            }
            Found::Missing(placement) => {
                let replacement = mapping(key, placement.indent, placement.indent + 2, children);
                self.insert(placement, replacement);
            }
        }
        Ok(())
    }

    /// Removes `path` and everything under it. Trailing blank and comment
    /// lines stay: they introduce whatever comes next. A comment right above
    /// that only repeats the key goes with it.
    pub fn remove(&mut self, path: &[&str]) -> Result<(), EditError> {
        match self.find(path)? {
            Found::Key { block, .. } => {
                let mut start = block.start;
                if let (Some(above), Some(key)) = (start.checked_sub(1), path.last())
                    && self.lines[above]
                        .trim()
                        .strip_prefix('#')
                        .is_some_and(|comment| comment.trim() == *key)
                {
                    start = above;
                }
                self.lines.drain(start..block.value_end);
                Ok(())
            }
            Found::Missing(_) => Err(EditError::not_found(path)),
        }
    }

    fn find(&self, path: &[&str]) -> Result<Found, EditError> {
        if path.is_empty() {
            return Err(EditError::new("cannot look up an empty path"));
        }
        let mut parent: Option<KeyLine> = None;
        let mut block = Block {
            start: 0,
            end: self.lines.len(),
            value_end: self.doc_end(),
        };
        let mut indent = 0;
        for (depth, key) in path.iter().enumerate() {
            let last = depth + 1 == path.len();
            let search_from = parent.as_ref().map_or(0, |parent| parent.index + 1);
            let line = (search_from..block.end)
                .filter_map(|index| key_line(&self.lines[index], index))
                .find(|line| line.indent == indent && line.key == *key);
            let Some(line) = line else {
                if !last {
                    return Err(EditError::not_found(&path[..=depth]));
                }
                let placement = match &parent {
                    None => Placement {
                        insert_at: block.value_end,
                        indent: 0,
                        bare: None,
                    },
                    Some(parent) => self.placement_under(parent, block, key)?,
                };
                return Ok(Found::Missing(placement));
            };
            block = self.block_of(&line);
            indent = self.child_indent(block).unwrap_or(line.indent + 2);
            parent = Some(line);
        }
        let line = parent.ok_or_else(|| EditError::not_found(path))?;
        Ok(Found::Key {
            line,
            block,
            child_indent: self.child_indent(block),
        })
    }

    /// Where a missing key goes inside the mapping opened by `parent`.
    fn placement_under(
        &self,
        parent: &KeyLine,
        block: Block,
        key: &str,
    ) -> Result<Placement, EditError> {
        if let Some(child_indent) = self.child_indent(block) {
            return Ok(Placement {
                insert_at: block.value_end,
                indent: child_indent,
                bare: None,
            });
        }
        if matches!(parent.value.as_str(), "" | "{}" | "null" | "~") {
            return Ok(Placement {
                insert_at: parent.index + 1,
                indent: parent.indent + 2,
                bare: Some(parent.index),
            });
        }
        Err(EditError(format!(
            "`{}` holds `{}` rather than a mapping, so `{key}` cannot go under it",
            parent.key, parent.value
        )))
    }

    /// The block of the key at `line`.
    fn block_of(&self, line: &KeyLine) -> Block {
        let end = (line.index + 1..self.lines.len())
            .find(|&index| {
                let candidate = &self.lines[index];
                if is_ignorable(candidate) {
                    return false;
                }
                let cand_indent = indent_of(candidate);
                // In YAML, block sequence items (`- item`) under a bare key may
                // share the key's own column; sibling mapping keys never start with `-`.
                let aligned_seq_item = cand_indent == line.indent
                    && line.value.is_empty()
                    && (candidate[cand_indent..] == *"-"
                        || candidate[cand_indent..].starts_with("- "));
                cand_indent <= line.indent && !aligned_seq_item
            })
            .unwrap_or(self.lines.len());
        let mut value_end = end;
        while value_end > line.index + 1 && is_ignorable(&self.lines[value_end - 1]) {
            value_end -= 1;
        }
        Block {
            start: line.index,
            end,
            value_end,
        }
    }

    /// Indentation of the mapping children inside `block`, when the first
    /// thing under the key is itself a key.
    fn child_indent(&self, block: Block) -> Option<usize> {
        let index =
            (block.start + 1..block.end).find(|&index| !is_ignorable(&self.lines[index]))?;
        key_line(&self.lines[index], index).map(|line| line.indent)
    }

    /// Index just past the last line that is neither blank nor a comment.
    fn doc_end(&self) -> usize {
        (0..self.lines.len())
            .rev()
            .find(|&index| !is_ignorable(&self.lines[index]))
            .map_or(0, |index| index + 1)
    }

    fn replace<I: IntoIterator<Item = String>>(&mut self, start: usize, end: usize, lines: I) {
        self.lines.splice(start..end, lines);
    }

    fn insert<I: IntoIterator<Item = String>>(&mut self, placement: Placement, lines: I) {
        if let Some(index) = placement.bare
            && let Some(parent) = key_line(&self.lines[index], index)
        {
            self.lines[index] = format!("{}{}:", pad(parent.indent), parent.key);
        }
        self.lines
            .splice(placement.insert_at..placement.insert_at, lines);
    }
}

/// Renders `key:` with its children, as relative lines under the key.
fn mapping(key: &str, indent: usize, child_indent: usize, children: &[String]) -> Vec<String> {
    if children.is_empty() {
        return vec![format!("{}{key}: {{}}", pad(indent))];
    }
    std::iter::once(format!("{}{key}:", pad(indent)))
        .chain(children.iter().map(|child| {
            if child.is_empty() {
                String::new()
            } else {
                format!("{}{child}", pad(child_indent))
            }
        }))
        .collect()
}

fn key_text<'a>(path: &'a [&'a str]) -> Result<&'a str, EditError> {
    path.last()
        .copied()
        .ok_or_else(|| EditError::new("cannot edit an empty path"))
}

fn pad(indent: usize) -> String {
    " ".repeat(indent)
}

fn indent_of(line: &str) -> usize {
    line.chars()
        .take_while(|character| *character == ' ')
        .count()
}

fn is_blank(line: &str) -> bool {
    line.trim().is_empty()
}

fn is_ignorable(line: &str) -> bool {
    is_blank(line) || line.trim_start().starts_with('#')
}

/// Recognizes `key:`, `key: value`, `"key":` and `'key':` at the line's own
/// indentation. List items and nested content are not keys.
fn key_line(line: &str, index: usize) -> Option<KeyLine> {
    if is_ignorable(line) {
        return None;
    }
    let indent = indent_of(line);
    let content = &line[indent..];
    let (key, rest) = split_key(content)?;
    Some(KeyLine {
        index,
        indent,
        key,
        value: rest.trim().to_string(),
    })
}

fn split_key(content: &str) -> Option<(String, &str)> {
    let (key, rest) = match content.chars().next()? {
        quote @ ('"' | '\'') => {
            let close = content[1..].find(quote)? + 1;
            let rest = &content[close + 1..];
            if !rest.starts_with(':') {
                return None;
            }
            (content[1..close].to_string(), &rest[1..])
        }
        _ => {
            let colon = content.char_indices().find(|(index, character)| {
                *character == ':'
                    && (content[*index + 1..].starts_with(' ') || *index + 1 == content.len())
            })?;
            (
                content[..colon.0].trim_end().to_string(),
                &content[colon.0 + 1..],
            )
        }
    };
    let is_name = !key.is_empty()
        && !key.starts_with([
            '-', '?', '#', '[', ']', '{', '}', ',', '&', '*', '!', '|', '>', '%', '@', '`',
        ]);
    is_name.then_some((key, rest))
}

impl EditError {
    fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }

    fn not_found(path: &[&str]) -> Self {
        Self(format!("`{}` was not found", path.join(".")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::ids::{HookId, RefName, Slug};
    use crate::domain::manifest::{DropEntry, MirrorsFile, PinValue};
    use indexmap::IndexMap;

    const MANIFEST: &str = "\
# Mirror catalog.
github_mirror_url: https://artifactory.example.com # corp mirror
mirrors:
  # Ruff ships its hook in its own repository.
  astral-sh/ruff-pre-commit:
    category: python
    ref: v0.17.6
    pins:
      ruff-check: ruff==0.17.6
      ruff-format: ruff==0.17.6
  crate-ci/typos:
    category: commons
    pins: {}
    drop:
      - id: typos-docker
        reason: needs docker
";

    const SLUG: &[&str] = &["mirrors", "astral-sh/ruff-pre-commit"];

    fn edited(text: &str, edit: impl FnOnce(&mut Editor)) -> String {
        let mut editor = Editor::new(text);
        edit(&mut editor);
        editor.finish()
    }

    fn children(lines: &[&str]) -> Vec<String> {
        lines.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn setting_a_scalar_leaves_every_other_byte_alone() {
        let out = edited(MANIFEST, |e| {
            e.set_scalar(&["mirrors", "astral-sh/ruff-pre-commit", "ref"], "v0.18.0")
                .unwrap();
        });
        assert!(out.contains("github_mirror_url: https://artifactory.example.com # corp mirror"));
        assert!(out.contains("# Ruff ships its hook in its own repository."));
        assert!(out.contains("ref: v0.18.0"));
        assert!(out.contains("ref: v0.18.0") && !out.contains("ref: v0.17.6"));
        assert_eq!(
            out.matches("0.17.6").count(),
            2,
            "only the pins still mention it"
        );
    }

    #[test]
    fn a_missing_scalar_is_added_after_the_last_child() {
        let out = edited(MANIFEST, |e| {
            e.set_scalar(&["mirrors", "crate-ci/typos", "license"], "MIT")
                .unwrap();
            e.set_scalar(&["default_ref"], "develop").unwrap();
        });
        let parsed = crate::infra::yaml::parse_manifest(&out).expect("parses back");
        let typos = Slug::parse("crate-ci/typos").unwrap();
        assert_eq!(parsed.mirrors[&typos].license.as_deref(), Some("MIT"));
        assert_eq!(
            parsed.effective_ref(&Slug::parse("astral-sh/ruff-pre-commit").unwrap()),
            "v0.17.6"
        );
        assert!(out.contains("    license: MIT\ndefault_ref: develop\n"));
    }

    #[test]
    fn an_empty_flow_mapping_makes_room_for_children() {
        let out = edited(MANIFEST, |e| {
            e.set_mapping(
                &["mirrors", "crate-ci/typos", "pins"],
                &children(&["typos: typos==1.52.2"]),
            )
            .unwrap();
        });
        assert!(out.contains("    pins:\n      typos: typos==1.52.2\n"));
        assert!(!out.contains("pins: {}"));
    }

    #[test]
    fn replacing_a_mapping_drops_the_old_children_only() {
        let out = edited(MANIFEST, |e| {
            e.set_mapping(
                &["mirrors", "astral-sh/ruff-pre-commit", "pins"],
                &children(&["ruff-check: ruff==0.18.0", "ruff-format: ruff==0.18.0"]),
            )
            .unwrap();
        });
        let parsed = crate::infra::yaml::parse_manifest(&out).expect("parses back");
        let ruff = &parsed.mirrors[&Slug::parse("astral-sh/ruff-pre-commit").unwrap()];
        assert_eq!(
            ruff.pins[&HookId::parse("ruff-check").unwrap()],
            PinValue::One("ruff==0.18.0".into())
        );
        assert_eq!(ruff.pins.len(), 2);
        assert!(out.contains("# Ruff ships its hook in its own repository."));
    }

    #[test]
    fn a_new_mirror_goes_at_the_end_of_its_mapping() {
        let out = edited(MANIFEST, |e| {
            e.set_mapping(
                &["mirrors", "acme/tool"],
                &children(&[
                    "category: rust",
                    "ref: v1.0.0",
                    "pins:",
                    "  check: x==1.0.0",
                ]),
            )
            .unwrap();
        });
        let parsed = crate::infra::yaml::parse_manifest(&out).expect("parses back");
        let tool = &parsed.mirrors[&Slug::parse("acme/tool").unwrap()];
        assert_eq!(tool.category.as_str(), "rust");
        assert_eq!(tool.reference.as_ref().map(RefName::as_str), Some("v1.0.0"));
        assert_eq!(tool.pins.len(), 1);
        assert_eq!(parsed.mirrors.len(), 3);
    }

    #[test]
    fn the_first_mirror_replaces_an_empty_mirrors_mapping() {
        let out = edited("mirrors: {}\n", |e| {
            e.set_mapping(&["mirrors", "acme/tool"], &children(&["category: rust"]))
                .unwrap();
        });
        assert_eq!(out, "mirrors:\n  acme/tool:\n    category: rust\n");
    }

    #[test]
    fn removing_a_block_keeps_the_comment_that_introduces_the_next_one() {
        let out = edited(MANIFEST, |e| e.remove(SLUG).unwrap());
        assert!(out.contains("# Ruff ships its hook in its own repository.\n  crate-ci/typos:"));
        assert!(!out.contains("astral-sh"));
        assert!(out.contains("reason: needs docker\n"));
        assert!(e_has_nothing_left(&out));
    }

    #[test]
    fn removing_a_block_takes_the_comment_that_only_repeats_its_name() {
        let text = "mirrors:\n  # a/one\n  a/one:\n    ref: v1\n  # why b\n  b/two:\n    ref: v2\n";
        let named = edited(text, |e| e.remove(&["mirrors", "a/one"]).unwrap());
        assert_eq!(named, "mirrors:\n  # why b\n  b/two:\n    ref: v2\n");
        let explained = edited(text, |e| e.remove(&["mirrors", "b/two"]).unwrap());
        assert_eq!(
            explained,
            "mirrors:\n  # a/one\n  a/one:\n    ref: v1\n  # why b\n"
        );
    }

    fn e_has_nothing_left(text: &str) -> bool {
        let parsed = crate::infra::yaml::parse_manifest(text).expect("parses back");
        parsed.mirrors.len() == 1
    }

    #[test]
    fn errors_name_the_missing_key_and_change_nothing() {
        let mut editor = Editor::new(MANIFEST);
        let error = editor
            .set_scalar(&["mirrors", "acme/tool", "ref"], "v1")
            .unwrap_err();
        assert!(error.to_string().contains("mirrors.acme/tool"), "{error}");
        let not_a_mapping = editor
            .set_scalar(&["mirrors", "astral-sh/ruff-pre-commit", "ref", "x"], "1")
            .unwrap_err();
        assert!(
            not_a_mapping.to_string().contains("rather than a mapping"),
            "{not_a_mapping}"
        );
        assert_eq!(editor, Editor::new(MANIFEST));
        assert!(Editor::new("").set_scalar(&["a"], "1").is_ok());
    }

    #[test]
    fn values_keep_quoted_keys_and_trailing_newline_style() {
        let out = edited("\"mirrors\":\n  'acme/tool':\n    category: rust", |e| {
            e.set_scalar(&["mirrors", "acme/tool", "category"], "golang")
                .unwrap();
        });
        assert_eq!(out, "\"mirrors\":\n  'acme/tool':\n    category: golang");
    }

    #[test]
    fn has_reports_whether_a_key_exists() {
        let editor = Editor::new(MANIFEST);
        assert!(editor.has(SLUG));
        assert!(!editor.has(&["mirrors", "acme/tool"]));
        assert!(!editor.has(&["nope"]));
    }

    #[test]
    fn full_entries_round_trip_through_the_editor() {
        let entry = crate::domain::manifest::MirrorEntry {
            category: crate::domain::ids::Category::parse("commons").unwrap(),
            enabled: true,
            upstream: None,
            github_mirror_url: None,
            reference: Some(RefName::parse("v1.52.2").unwrap()),
            license: Some("Apache-2.0 OR MIT".into()),
            pins: IndexMap::new(),
            disabled_hooks: Vec::new(),
            drop: vec![DropEntry {
                id: HookId::parse("typos-docker").unwrap(),
                reason: Some("needs docker".into()),
            }],
            overrides: IndexMap::new(),
            extra_files: vec!["setup.py".into()],
        };
        let out = edited("mirrors:\n  other/tool:\n    category: python\n", |e| {
            e.set_mapping(
                &["mirrors", "crate-ci/typos"],
                &children(&[
                    "category: commons",
                    "ref: v1.52.2",
                    "license: Apache-2.0 OR MIT",
                    "drop:",
                    "  - id: typos-docker",
                    "    reason: needs docker",
                    "extra_files: [setup.py]",
                ]),
            )
            .unwrap();
        });
        let parsed: MirrorsFile = crate::infra::yaml::parse_manifest(&out).unwrap();
        assert_eq!(
            parsed.mirrors[&Slug::parse("crate-ci/typos").unwrap()],
            entry
        );
    }
}
