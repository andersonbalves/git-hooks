//! The root `.pre-commit-hooks.yaml`: every source's hooks, in path order.
//!
//! Upstream hook files are spliced in as text rather than re-emitted from a
//! parsed tree, so comments, quoting and line styles survive exactly as
//! upstream wrote them. The manifest's adaptations are then applied to the
//! text: `drop` removes a hook's block, `pins` rewrites its
//! `additional_dependencies` line, `overrides` rewrites any other key.
//!
//! Text surgery could in principle produce something other than what the
//! rules intend, so the finished manifest is always parsed back and compared
//! with the hooks the rules say it must hold.

use serde_json::Value;

use crate::domain::catalog::{Catalog, Source, SourceKind};
use crate::domain::config::CatalogConfig;
use crate::domain::hook::HookMap;
use crate::domain::ids::HookId;
use crate::domain::manifest::MirrorEntry;
use crate::domain::policy::Export;
use crate::infra::yaml::emit;

/// The file header: what the file is and who owns what.
pub fn header(config: &CatalogConfig) -> String {
    format!(
        "# =============================================================================\n\
         # AUTO-GENERATED FILE — DO NOT EDIT DIRECTLY\n\
         # =============================================================================\n\
         # Consolidated pre-commit hooks catalog exported from `{}/`.\n\
         #\n\
         # Proprietary hooks are owned by {}.\n\
         # Mirrored/adapted hooks remain subject to their respective upstream open-source\n\
         # licenses. See `THIRD_PARTY_NOTICES.md` and each hook directory for details.\n\
         # =============================================================================\n",
        config.source_root, config.owner
    )
}

/// The provenance comment that precedes each source.
pub fn banner(catalog: &Catalog, source: &Source) -> String {
    let rule = format!("# {}\n", "-".repeat(77));
    let mirror = source
        .slug()
        .filter(|_| matches!(source.kind, SourceKind::Mirror(_)))
        .and_then(|slug| catalog.mirror(slug));
    match mirror {
        Some(mirror) => {
            let commit = mirror
                .lock
                .as_ref()
                .and_then(|lock| lock.commit.as_ref())
                .map(|sha| format!(" ({})", sha.short()))
                .unwrap_or_default();
            format!(
                "{rule}# Source:    {}\n# Upstream:  {}\n# Ref:       {}{}\n# License:   {}\n{rule}",
                source.rel,
                mirror.entry.upstream_url(&mirror.slug),
                mirror.reference,
                commit,
                mirror.effective_license().unwrap_or_default(),
            )
        }
        None => format!(
            "{rule}# Source:    {} (original, proprietary)\n{rule}",
            source.rel
        ),
    }
}

/// The whole manifest. `Err` when a source cannot be spliced or the result
/// does not parse back to the hooks the rules demand.
pub fn render(catalog: &Catalog, export: &Export) -> Result<String, String> {
    let mut chunks = vec![header(&catalog.config)];
    let mut expected: Vec<HookMap> = Vec::new();
    let disabled_originals = &catalog.manifest.disabled_hooks;
    for (source, hooks) in catalog.sources.iter().zip(&export.hooks) {
        if hooks.is_empty() {
            continue;
        }
        let entry = source
            .slug()
            .and_then(|slug| catalog.mirror(slug))
            .map(|mirror| &mirror.entry);
        chunks.push(banner(catalog, source));
        chunks.push(splice_with_disabled(
            &source.text,
            entry,
            disabled_originals,
        )?);
        expected.extend(hooks.iter().map(|hook| hook.fields.clone()));
    }
    if expected.is_empty() {
        chunks.push("[]\n".to_string());
    }
    let manifest = chunks.concat();

    let parsed: Vec<HookMap> = crate::infra::yaml::from_str(&manifest)
        .map_err(|error| format!("the generated manifest is not valid YAML: {error}"))?;
    match parsed == expected {
        true => Ok(manifest),
        false => Err(first_difference(&parsed, &expected)),
    }
}

fn first_difference(parsed: &[HookMap], expected: &[HookMap]) -> String {
    let id = |hook: Option<&HookMap>| {
        hook.and_then(|hook| hook.get("id"))
            .and_then(Value::as_str)
            .unwrap_or("<missing>")
            .to_string()
    };
    match parsed
        .iter()
        .zip(expected)
        .position(|(found, wanted)| found != wanted)
    {
        Some(index) => format!(
            "the generated manifest disagrees with the catalog at hook {}: \
             generated `{}` does not match the rules' `{}`",
            index + 1,
            id(parsed.get(index)),
            id(expected.get(index))
        ),
        None => format!(
            "the generated manifest holds {} hooks but the rules define {}",
            parsed.len(),
            expected.len()
        ),
    }
}

/// One source's hooks file as it goes into the manifest.
pub fn splice(text: &str, entry: Option<&MirrorEntry>) -> Result<String, String> {
    splice_with_disabled(text, entry, &[])
}

/// One source's hooks file as it goes into the manifest, honoring disabled
/// original hooks when `entry` is `None`.
pub fn splice_with_disabled(
    text: &str,
    entry: Option<&MirrorEntry>,
    disabled_originals: &[HookId],
) -> Result<String, String> {
    let lines: Vec<&str> = text.split('\n').collect();
    // A leading document marker cannot be repeated inside the concatenated file.
    let start = usize::from(lines.first() == Some(&"---"));
    let item_starts: Vec<usize> = (start..lines.len())
        .filter(|&index| starts_item(lines[index]))
        .collect();
    if item_starts.is_empty() {
        return Err("no hook entries: expected a top-level list of `- id:` mappings".to_string());
    }

    let mut out: Vec<String> = lines[start..item_starts[0]]
        .iter()
        .map(|line| (*line).to_string())
        .collect();
    for (position, &item_start) in item_starts.iter().enumerate() {
        let item_end = item_starts
            .get(position + 1)
            .copied()
            .unwrap_or(lines.len());
        let item = &lines[item_start..item_end];
        let Some(entry) = entry else {
            if !disabled_originals.is_empty() {
                let id = item_id(item)
                    .ok_or_else(|| format!("hook #{} has no readable `id`", position + 1))?;
                if disabled_originals.contains(&id) {
                    continue;
                }
            }
            out.extend(item.iter().map(|line| (*line).to_string()));
            continue;
        };
        let id =
            item_id(item).ok_or_else(|| format!("hook #{} has no readable `id`", position + 1))?;
        if entry.dropped_ids().contains(&id) || entry.disabled_hook_ids().contains(&id) {
            continue;
        }
        let mut edited: Vec<String> = item.iter().map(|line| (*line).to_string()).collect();
        let indent = key_indent(&edited);
        if let Some(pin) = entry.pins.get(&id) {
            let dependencies = pin.to_list();
            set_key(
                &mut edited,
                indent,
                "additional_dependencies",
                &[format!(
                    "additional_dependencies: {}",
                    emit::flow_list(&dependencies)
                )],
            );
        }
        if let Some(Value::Object(overrides)) = entry.overrides.get(&id) {
            for (key, value) in overrides {
                set_key(&mut edited, indent, key, &emit::key_value(key, value));
            }
        }
        out.extend(edited);
    }

    let mut text = out.join("\n");
    while text.ends_with("\n\n") {
        text.pop();
    }
    if !text.ends_with('\n') {
        text.push('\n');
    }
    Ok(text)
}

fn starts_item(line: &str) -> bool {
    line == "-" || line.starts_with("- ")
}

/// The id of one hook block, read by parsing the block: a list holding the
/// one mapping that starts at the block's dash.
fn item_id(item: &[&str]) -> Option<HookId> {
    let parsed: Vec<HookMap> = crate::infra::yaml::from_str(&item.join("\n")).ok()?;
    parsed.first()?.get("id")?.as_str()?.parse().ok()
}

/// Column at which the keys of a hook block start.
fn key_indent(item: &[String]) -> usize {
    if item[0] == "-" {
        return item
            .iter()
            .skip(1)
            .find(|line| !line.trim().is_empty())
            .map_or(2, |line| indent_of(line));
    }
    1 + item[0][1..]
        .chars()
        .take_while(|character| *character == ' ')
        .count()
}

fn indent_of(line: &str) -> usize {
    line.chars()
        .take_while(|character| *character == ' ')
        .count()
}

/// Replaces the block's `key` with `rendered` (lines relative to the key's
/// indentation), or appends it after the block's last setting.
fn set_key(item: &mut Vec<String>, indent: usize, key: &str, rendered: &[String]) {
    match item.iter().position(|line| is_key(line, indent, key)) {
        Some(index) => {
            // The value spans every following line indented deeper than the key.
            let value_end = (index + 1..item.len())
                .find(|&position| {
                    !item[position].trim().is_empty() && indent_of(&item[position]) <= indent
                })
                .unwrap_or(item.len());
            let replacement: Vec<String> = rendered
                .iter()
                .enumerate()
                .map(|(number, line)| match number {
                    0 if index == 0 => {
                        format!("-{}{line}", " ".repeat(indent.saturating_sub(1)))
                    }
                    _ => indent_line(indent, line),
                })
                .collect();
            item.splice(index..value_end, replacement);
        }
        None => {
            let insert_at = (0..item.len())
                .rev()
                .find(|&position| {
                    !item[position].trim().is_empty()
                        && !item[position].trim_start().starts_with('#')
                })
                .map_or(item.len(), |position| position + 1);
            item.splice(
                insert_at..insert_at,
                rendered.iter().map(|line| indent_line(indent, line)),
            );
        }
    }
}

fn indent_line(indent: usize, line: &str) -> String {
    if line.is_empty() {
        return String::new();
    }
    format!("{}{line}", " ".repeat(indent))
}

/// Whether `line` is the block's `key:`, on its own line or on the dash line.
fn is_key(line: &str, indent: usize, key: &str) -> bool {
    let Some(prefix) = line.get(..indent) else {
        return false;
    };
    let aligned = prefix.chars().all(|character| character == ' ')
        || prefix == format!("-{}", " ".repeat(indent.saturating_sub(1)));
    let Some(rest) = line
        .get(indent..)
        .and_then(|content| content.strip_prefix(key))
    else {
        return false;
    };
    aligned && rest.starts_with(':') && (rest.len() == 1 || rest[1..].starts_with(' '))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::ids::{Category, RefName, Slug};
    use crate::domain::manifest::{DropEntry, PinValue, Pins};
    use indexmap::indexmap;

    fn entry(pins: Pins, drop: Vec<DropEntry>) -> MirrorEntry {
        MirrorEntry {
            category: Category::parse("python").unwrap(),
            enabled: true,
            upstream: None,
            github_mirror_url: None,
            reference: Some(RefName::parse("v1.0.0").unwrap()),
            license: None,
            pins,
            disabled_hooks: Vec::new(),
            drop,
            overrides: Default::default(),
            extra_files: Vec::new(),
        }
    }

    fn hooks_of(text: &str) -> Vec<crate::domain::hook::Hook> {
        crate::infra::yaml::parse_hooks(text).expect("valid hooks")
    }

    #[test]
    fn an_unadapted_file_is_kept_verbatim() {
        let text = "- id: a\n  language: python\n  additional_dependencies: [x==1.0.0]\n";
        assert_eq!(splice(text, None).expect("splice"), text);
    }

    #[test]
    fn a_leading_document_marker_is_dropped() {
        let text = "---\n- id: a\n  language: system\n";
        assert_eq!(
            splice(text, None).expect("splice"),
            "- id: a\n  language: system\n"
        );
    }

    #[test]
    fn pins_rewrite_the_dependencies_line_in_place() {
        let text = "- id: a\n  language: python\n  additional_dependencies: [tool]\n  name: A\n";
        let pins: Pins = [(
            HookId::parse("a").unwrap(),
            PinValue::One("tool==1.0.0".into()),
        )]
        .into_iter()
        .collect();
        let out = splice(text, Some(&entry(pins, Vec::new()))).expect("splice");
        assert_eq!(
            out,
            "- id: a\n  language: python\n  additional_dependencies: [tool==1.0.0]\n  name: A\n"
        );
    }

    #[test]
    fn a_block_list_of_dependencies_is_replaced_by_one_line() {
        let text = "- id: a\n  language: python\n  additional_dependencies:\n    - tool\n    - extra\n  name: A\n";
        let pins: Pins = [(
            HookId::parse("a").unwrap(),
            PinValue::Many(vec!["tool==1.0.0".into(), "extra==2.0.0".into()]),
        )]
        .into_iter()
        .collect();
        let out = splice(text, Some(&entry(pins, Vec::new()))).expect("splice");
        assert_eq!(
            out,
            "- id: a\n  language: python\n  additional_dependencies: [tool==1.0.0, extra==2.0.0]\n  name: A\n"
        );
    }

    #[test]
    fn a_missing_dependencies_line_is_added_after_the_last_setting() {
        let text = "- id: a\n  language: python\n  name: A  # inline note\n";
        let pins: Pins = [(
            HookId::parse("a").unwrap(),
            PinValue::One("tool==1.0.0".into()),
        )]
        .into_iter()
        .collect();
        let out = splice(text, Some(&entry(pins, Vec::new()))).expect("splice");
        assert_eq!(
            out,
            "- id: a\n  language: python\n  name: A  # inline note\n  additional_dependencies: [tool==1.0.0]\n"
        );
    }

    #[test]
    fn upstream_indentation_styles_are_preserved() {
        let text = "-   id: a\n    language: python\n    # backward compatibility\n    files: .*\n";
        let pins: Pins = [(
            HookId::parse("a").unwrap(),
            PinValue::One("tool==1.0.0".into()),
        )]
        .into_iter()
        .collect();
        let out = splice(text, Some(&entry(pins, Vec::new()))).expect("splice");
        assert_eq!(
            out,
            "-   id: a\n    language: python\n    # backward compatibility\n    files: .*\n    additional_dependencies: [tool==1.0.0]\n"
        );
        assert_eq!(hooks_of(&out)[0].fields["files"], ".*");
    }

    #[test]
    fn dropping_removes_the_whole_block_and_keeps_the_others() {
        let text = "- id: a\n  language: docker\n- id: b\n  language: python\n- id: c\n  language: system\n";
        let drop = vec![DropEntry {
            id: HookId::parse("b").unwrap(),
            reason: Some("no".into()),
        }];
        let out = splice(text, Some(&entry(Pins::new(), drop))).expect("splice");
        assert_eq!(
            out,
            "- id: a\n  language: docker\n- id: c\n  language: system\n"
        );
    }

    #[test]
    fn overrides_replace_or_add_keys() {
        let mut entry = entry(Pins::new(), Vec::new());
        entry.overrides = indexmap! {
            HookId::parse("a").unwrap() => serde_json::json!({"args": ["--fix"], "stages": ["pre-push"]}),
        };
        let text = "- id: a\n  language: system\n  args:\n    - --check\n    - --verbose\n";
        let out = splice(text, Some(&entry)).expect("splice");
        assert_eq!(
            out,
            "- id: a\n  language: system\n  args: [--fix]\n  stages: [pre-push]\n"
        );
    }

    #[test]
    fn every_splice_parses_back_to_the_same_hooks() {
        let text = "---\n- id: a\n  language: python\n  additional_dependencies: [tool]\n- id: b\n  language: system\n  description: >\n    folded\n    text\n";
        let mut entry = entry(
            [(
                HookId::parse("a").unwrap(),
                PinValue::Many(vec!["t==1".into(), "u==2".into()]),
            )]
            .into_iter()
            .collect(),
            Vec::new(),
        );
        entry.overrides = indexmap! {
            HookId::parse("b").unwrap() => serde_json::json!({"alias": "bee"}),
        };
        let out = splice(text, Some(&entry)).expect("splice");
        let hooks = hooks_of(&out);
        assert_eq!(hooks.len(), 2);
        assert_eq!(hooks[0].additional_dependencies(), ["t==1", "u==2"]);
        assert_eq!(hooks[1].fields["alias"], "bee");
        assert_eq!(
            hooks[1].description(),
            "folded text\n",
            "a folded scalar keeps its final newline"
        );
    }

    #[test]
    fn a_file_without_hooks_is_an_error() {
        assert!(splice("language: python\n", None).is_err());
    }

    #[test]
    fn banner_states_provenance_and_header_states_ownership()
    -> Result<(), Box<dyn std::error::Error>> {
        let slug = Slug::parse("org/tool")?;
        assert_eq!(slug.repo(), "tool");
        let source = Source {
            rel: "pre_commit_hooks/python/originals".into(),
            category: "python".into(),
            kind: SourceKind::Original,
            text: String::new(),
            hooks: Vec::new(),
            error: None,
        };
        let catalog = crate::domain::catalog::Catalog {
            config: crate::infra::yaml::from_str(
                "owner: ACME\nrepository_url: x\nsource_root: pre_commit_hooks\noutput: o\ndocs_output: d\n",
            )?,
            manifest: crate::infra::yaml::parse_manifest("mirrors: {}\n")?,
            sources: Vec::new(),
            mirrors: Vec::new(),
            findings: Vec::new(),
        };
        let banner = banner(&catalog, &source);
        assert!(banner.starts_with(&format!("# {}\n", "-".repeat(77))));
        assert!(
            banner
                .contains("# Source:    pre_commit_hooks/python/originals (original, proprietary)")
        );
        assert!(header(&catalog.config).contains("exported from `pre_commit_hooks/`."));
        assert!(header(&catalog.config).contains("owned by ACME."));
        Ok(())
    }
}
