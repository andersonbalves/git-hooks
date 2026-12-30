"""Independent commit guard for catalog units, generated outputs and releases.

Runs in two pre-commit stages without ever invoking ``harness-tui``:

* ``--stage pre-commit`` validates staged file boundaries:
  - at most one catalog source unit (``mirror:<org>/<repo>`` or
    ``originals:<category>``) may change in a single commit;
  - catalog source commits cannot mix unrelated repository tooling files;
  - generated catalog outputs cannot be edited directly unless accompanied by
    either a single catalog source unit or generator/config changes
    (``cli-node/``, or ``catalog.yaml``, ``recommendations.yaml`` or the global
    settings of ``mirrors.yaml`` in ``config/``);
  - ``CHANGELOG.md`` must be committed on its own.
* ``--stage commit-msg`` validates both the staged boundaries and the commit
  subject line against the canonical catalog and release templates.
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
import tomllib
from dataclasses import dataclass
from pathlib import Path
from typing import Literal

UnitKind = Literal["mirror", "originals"]
Unit = tuple[UnitKind, str]

DEFAULT_DERIVED_PATHS = frozenset(
    {
        ".pre-commit-hooks.yaml",
        "docs/HOOKS.md",
        "THIRD_PARTY_NOTICES.md",
    }
)

GENERATED_DIR = "config/generated/"
CATALOG_CONFIG = "config/catalog.yaml"
MANIFEST = "config/mirrors.yaml"
# Where the manifest was before `config/` existed: a move is compared across both.
MANIFEST_PATHS = (MANIFEST, "mirrors.yaml")

RELEASE_COMMIT_RE = re.compile(r"^chore\(release\): v\d{4}\.\d{2}\.\d{2}\.[1-9]\d*$")
CATALOG_SCOPE_SPOOF_RE = re.compile(
    r"^(?:feat|fix|chore|docs|refactor|perf|test|build|ci|style|revert)"
    r"\((?:mirror|originals)\)!?:"
)


@dataclass(frozen=True)
class MirrorsParsed:
    """Subset of ``config/mirrors.yaml`` relevant to unit boundary classification."""

    global_config: dict[str, str]
    disabled_hooks: frozenset[str]
    mirrors: dict[str, tuple[str, ...]]


@dataclass(frozen=True)
class Classification:
    """Staged paths grouped by repository role."""

    units: frozenset[Unit]
    derived: frozenset[str]
    generator: frozenset[str]
    changelog: bool
    tests: frozenset[str]
    other: frozenset[str]
    has_originals_runner: bool


def _git_bytes(repo: Path, *args: str) -> bytes | None:
    result = subprocess.run(
        ("git", "-C", str(repo), *args),
        capture_output=True,
        check=False,
        env={"LC_ALL": "C", "GIT_TERMINAL_PROMPT": "0", "PATH": _system_path()},
    )
    if result.returncode != 0:
        return None
    return result.stdout


def _system_path() -> str:
    import os

    return os.environ.get("PATH", "/usr/bin:/bin")


def _git_text(repo: Path, *args: str) -> str | None:
    raw = _git_bytes(repo, *args)
    if raw is None:
        return None
    return raw.decode("utf-8", errors="replace")


def staged_paths(repo: Path) -> list[str]:
    """Paths currently staged in the Git index relative to ``repo``."""
    # A detected rename would list only its destination and hide the unit it left.
    raw = _git_bytes(repo, "diff", "--cached", "--name-only", "--no-renames", "-z")
    if not raw:
        return []
    return [entry.decode("utf-8", errors="replace") for entry in raw.split(b"\x00") if entry]


def _blob_at(repo: Path, rev_prefix: str, rel_path: str) -> str | None:
    """Reads ``HEAD:<path>`` (``rev_prefix='HEAD:'``) or index ``:<path>`` (``rev_prefix=':'``)."""
    return _git_text(repo, "show", f"{rev_prefix}{rel_path}")


def _effective_text(repo: Path, rel_path: str) -> str | None:
    """Reads staged index content when present, falling back to working tree or HEAD."""
    indexed = _blob_at(repo, ":", rel_path)
    if indexed is not None:
        return indexed
    disk = repo / rel_path
    if disk.is_file():
        return disk.read_text(encoding="utf-8", errors="replace")
    return _blob_at(repo, "HEAD:", rel_path)


def _unquote_yaml_scalar(value: str) -> str:
    trimmed = value.strip()
    if len(trimmed) >= 2 and trimmed[0] == trimmed[-1] and trimmed[0] in ("'", '"'):
        return trimmed[1:-1]
    return trimmed


def _parse_inline_list(text: str) -> list[str]:
    inner = text.strip()[1:-1].strip()
    if not inner:
        return []
    return [_unquote_yaml_scalar(part) for part in inner.split(",") if part.strip()]


def parse_mirrors_yaml(text: str | None) -> MirrorsParsed:
    """Indentation-aware parser for ``config/mirrors.yaml`` using pure stdlib."""
    if not text:
        return MirrorsParsed(global_config={}, disabled_hooks=frozenset(), mirrors={})

    global_config: dict[str, str] = {}
    disabled: set[str] = set()
    mirrors: dict[str, list[str]] = {}

    section: str | None = None
    current_slug: str | None = None

    for raw_line in text.splitlines():
        stripped = raw_line.strip()
        if not stripped or stripped.startswith("#"):
            continue
        indent = len(raw_line) - len(raw_line.lstrip(" "))

        if indent == 0:
            current_slug = None
            key, sep, rest = stripped.partition(":")
            if not sep:
                continue
            key = key.strip()
            value = rest.strip()
            if key == "mirrors":
                section = "mirrors"
            elif key == "disabled_hooks":
                section = "disabled_hooks"
                if value.startswith("[") and value.endswith("]"):
                    disabled.update(_parse_inline_list(value))
            else:
                section = f"global:{key}"
                global_config[key] = value
            continue

        if section == "disabled_hooks":
            if stripped.startswith("- "):
                disabled.add(_unquote_yaml_scalar(stripped[2:]))
        elif section == "mirrors":
            if indent == 2 and stripped.endswith(":"):
                current_slug = _unquote_yaml_scalar(stripped[:-1])
                mirrors.setdefault(current_slug, [])
            elif indent == 2 and ":" in stripped:
                key_part, _, rest_part = stripped.partition(":")
                current_slug = _unquote_yaml_scalar(key_part)
                mirrors[current_slug] = [rest_part.strip()] if rest_part.strip() else []
            elif current_slug is not None and indent >= 4:
                # Normalize indentation inside the mirror block while preserving structure.
                mirrors[current_slug].append(raw_line[4:])
        elif section and section.startswith("global:"):
            gkey = section.removeprefix("global:")
            global_config[gkey] = f"{global_config.get(gkey, '')}\n{stripped}".strip()

    return MirrorsParsed(
        global_config=global_config,
        disabled_hooks=frozenset(disabled),
        mirrors={slug: tuple(lines) for slug, lines in mirrors.items()},
    )


def _manifest_at(repo: Path, rev_prefix: str) -> MirrorsParsed:
    """The mirror manifest of a revision, wherever that revision keeps it."""
    blobs = (_blob_at(repo, rev_prefix, path) for path in MANIFEST_PATHS)
    return parse_mirrors_yaml(next((blob for blob in blobs if blob is not None), None))


def _derived_root_paths(repo: Path) -> set[str]:
    paths = set(DEFAULT_DERIVED_PATHS)
    catalog_text = _effective_text(repo, CATALOG_CONFIG)
    if not catalog_text:
        return paths
    for raw_line in catalog_text.splitlines():
        stripped = raw_line.strip()
        if not stripped or stripped.startswith("#") or raw_line.startswith(" "):
            continue
        key, sep, rest = stripped.partition(":")
        if sep and key.strip() in {
            "output",
            "docs_output",
            "notices_output",
            "skill_catalog_output",
        }:
            val = _unquote_yaml_scalar(rest.split("#", 1)[0])
            if val and val != "null":
                paths.add(val)
    return paths


def _originals_hooks_and_entries(repo: Path) -> tuple[dict[str, str], dict[str, set[str]]]:
    """Maps ``hook_id -> category`` and ``entry_executable -> {category}`` across originals."""
    hook_to_cat: dict[str, str] = {}
    entry_to_cats: dict[str, set[str]] = {}

    candidates: set[str] = set()
    hooks_root = repo / "pre_commit_hooks"
    if hooks_root.is_dir():
        for child in hooks_root.iterdir():
            if child.is_dir():
                rel = f"pre_commit_hooks/{child.name}/originals/.pre-commit-hooks.yaml"
                if (repo / rel).is_file():
                    candidates.add(rel)

    for rev in ("HEAD", ""):
        args = ("ls-tree", "-r", "--name-only", "HEAD", "pre_commit_hooks") if rev else None
        out = _git_text(repo, *args) if args else _git_text(repo, "ls-files", "pre_commit_hooks")
        if out:
            for line in out.splitlines():
                if line.endswith("/originals/.pre-commit-hooks.yaml"):
                    candidates.add(line.strip())

    for rel in sorted(candidates):
        parts = rel.split("/")
        if len(parts) != 4 or parts[2] != "originals":
            continue
        category = parts[1]
        for text in (_blob_at(repo, "HEAD:", rel), _effective_text(repo, rel)):
            if not text:
                continue
            for raw_line in text.splitlines():
                stripped = raw_line.strip()
                if stripped.startswith("- id:") or stripped.startswith("id:"):
                    hook_id = _unquote_yaml_scalar(stripped.split(":", 1)[1])
                    if hook_id:
                        hook_to_cat[hook_id] = category
                elif stripped.startswith("- entry:") or stripped.startswith("entry:"):
                    entry_val = _unquote_yaml_scalar(stripped.split(":", 1)[1])
                    executable = entry_val.split()[0] if entry_val.split() else ""
                    if executable:
                        entry_to_cats.setdefault(executable, set()).add(category)

    return hook_to_cat, entry_to_cats


def _runner_path_to_categories(
    repo: Path, entry_to_cats: dict[str, set[str]]
) -> dict[str, set[str]]:
    """Maps ``runners/<script>`` paths to the originals categories that invoke them."""
    runner_cats: dict[str, set[str]] = {}

    for text in (
        _blob_at(repo, "HEAD:", "pyproject.toml"),
        _effective_text(repo, "pyproject.toml"),
    ):
        if not text:
            continue
        try:
            data = tomllib.loads(text)
        except tomllib.TOMLDecodeError:
            continue
        scripts = data.get("project", {}).get("scripts", {})
        if isinstance(scripts, dict):
            for exe, target in scripts.items():
                if not isinstance(target, str) or exe not in entry_to_cats:
                    continue
                mod_path = target.split(":", 1)[0]
                if mod_path.startswith("runners."):
                    rel = f"runners/{mod_path.removeprefix('runners.').replace('.', '/')}.py"
                    runner_cats.setdefault(rel, set()).update(entry_to_cats[exe])

    for text in (_blob_at(repo, "HEAD:", "package.json"), _effective_text(repo, "package.json")):
        if not text:
            continue
        try:
            pkg = json.loads(text)
        except json.JSONDecodeError:
            continue
        bins = pkg.get("bin", {})
        if isinstance(bins, dict):
            for exe, rel in bins.items():
                if isinstance(rel, str) and exe in entry_to_cats:
                    norm = rel.removeprefix("./")
                    runner_cats.setdefault(norm, set()).update(entry_to_cats[exe])

    return runner_cats


def _pyproject_originals_categories(
    repo: Path, entry_to_cats: dict[str, set[str]]
) -> set[str] | None:
    """Returns originals categories if ``pyproject.toml`` only changed runner scripts."""
    before_text = _blob_at(repo, "HEAD:", "pyproject.toml")
    after_text = _blob_at(repo, ":", "pyproject.toml")
    if before_text is None or after_text is None:
        return None
    try:
        before = tomllib.loads(before_text)
        after = tomllib.loads(after_text)
    except tomllib.TOMLDecodeError:
        return None

    before_scripts = dict(before.get("project", {}).get("scripts", {}))
    after_scripts = dict(after.get("project", {}).get("scripts", {}))

    before_rest = json.loads(json.dumps(before))
    after_rest = json.loads(json.dumps(after))
    before_rest.get("project", {}).pop("scripts", None)
    after_rest.get("project", {}).pop("scripts", None)
    if before_rest != after_rest:
        return None

    changed_exes = {
        exe
        for exe in (before_scripts.keys() | after_scripts.keys())
        if before_scripts.get(exe) != after_scripts.get(exe)
    }
    if not changed_exes:
        return None
    cats: set[str] = set()
    for exe in changed_exes:
        if exe not in entry_to_cats:
            return None
        cats.update(entry_to_cats[exe])
    return cats


def classify_staged(repo: Path, paths: list[str] | None = None) -> Classification:
    """Classifies staged paths into catalog units, derived outputs, generator, etc."""
    staged = staged_paths(repo) if paths is None else paths
    derived_roots = _derived_root_paths(repo)
    hook_to_cat, entry_to_cats = _originals_hooks_and_entries(repo)
    runner_to_cats = _runner_path_to_categories(repo, entry_to_cats)

    units: set[Unit] = set()
    derived: set[str] = set()
    generator: set[str] = set()
    changelog = False
    tests_files: set[str] = set()
    other: set[str] = set()
    has_originals_runner = False

    for path in staged:
        if path == "CHANGELOG.md":
            changelog = True
            continue

        if path in derived_roots or path.startswith(GENERATED_DIR):
            derived.add(path)
            continue

        if path in (CATALOG_CONFIG, "config/recommendations.yaml") or path.startswith("cli-node/"):
            generator.add(path)
            continue

        if path in MANIFEST_PATHS:
            before = _manifest_at(repo, "HEAD:")
            after = _manifest_at(repo, ":")

            if before.global_config != after.global_config:
                generator.add(f"{MANIFEST}#global")

            changed_slugs = {
                slug
                for slug in (before.mirrors.keys() | after.mirrors.keys())
                if before.mirrors.get(slug) != after.mirrors.get(slug)
            }
            for slug in changed_slugs:
                units.add(("mirror", slug))

            toggled_originals = before.disabled_hooks ^ after.disabled_hooks
            for hook_id in toggled_originals:
                cat = hook_to_cat.get(hook_id)
                if cat:
                    units.add(("originals", cat))
                else:
                    other.add(f"{MANIFEST}#disabled_hooks:{hook_id}")

            if (
                before.global_config == after.global_config
                and not changed_slugs
                and not toggled_originals
            ):
                # Comment-only or formatting-only change, or a move without changes.
                other.add(path)
            continue

        if path.startswith("pre_commit_hooks/"):
            parts = path.split("/")
            if len(parts) >= 3 and parts[2] == "originals":
                units.add(("originals", parts[1]))
                continue
            if len(parts) == 5 and parts[4] == "README.md":
                derived.add(path)
                continue
            if len(parts) >= 5:
                slug = f"{parts[2]}/{parts[3]}"
                units.add(("mirror", slug))
                continue
            other.add(path)
            continue

        if path.startswith("runners/"):
            cats = runner_to_cats.get(path)
            if cats:
                has_originals_runner = True
                for cat in cats:
                    units.add(("originals", cat))
            else:
                other.add(path)
            continue

        if path == "pyproject.toml":
            cats = _pyproject_originals_categories(repo, entry_to_cats)
            if cats:
                has_originals_runner = True
                for cat in cats:
                    units.add(("originals", cat))
            else:
                other.add(path)
            continue

        if path.startswith("tests/"):
            tests_files.add(path)
            continue

        other.add(path)

    return Classification(
        units=frozenset(units),
        derived=frozenset(derived),
        generator=frozenset(generator),
        changelog=changelog,
        tests=frozenset(tests_files),
        other=frozenset(other),
        has_originals_runner=has_originals_runner,
    )


def _format_unit(unit: Unit) -> str:
    return f"{unit[0]}:{unit[1]}"


def validate_boundaries(cls: Classification) -> list[str]:
    """Returns human-readable violation messages for staged file boundaries."""
    errors: list[str] = []

    if cls.changelog:
        extra = (
            [_format_unit(u) for u in sorted(cls.units)]
            + sorted(cls.derived)
            + sorted(cls.generator)
            + sorted(cls.tests)
            + sorted(cls.other)
        )
        if extra:
            errors.append(
                "CHANGELOG.md must be committed on its own (`chore(release): vYYYY.MM.DD.N`), "
                f"but found additional staged changes: {', '.join(extra)}"
            )
        return errors

    if len(cls.units) > 1:
        names = ", ".join(_format_unit(u) for u in sorted(cls.units))
        errors.append(
            f"at most one catalog unit may be modified per commit, but {len(cls.units)} "
            f"units are staged: {names}. Commit each mirror or originals category separately."
        )
        return errors

    if len(cls.units) == 1:
        unit = next(iter(cls.units))
        disallowed = sorted(cls.generator) + sorted(cls.other)
        if unit[0] == "mirror" or not cls.has_originals_runner:
            disallowed.extend(sorted(cls.tests))
        if disallowed:
            errors.append(
                f"catalog commit for `{_format_unit(unit)}` cannot include unrelated files: "
                f"{', '.join(disallowed)}"
            )
        return errors

    # len(cls.units) == 0
    if cls.derived and not cls.generator:
        sample = ", ".join(sorted(cls.derived)[:5])
        errors.append(
            f"generated catalog outputs ({sample}) cannot be modified directly without "
            "a catalog source change or a generator/config (`cli-node/`, `config/catalog.yaml`, "
            "`config/recommendations.yaml` or `config/mirrors.yaml` global settings) change."
        )

    return errors


def _mirror_subject_patterns(slug: str) -> tuple[re.Pattern[str], ...]:
    esc = re.escape(slug)
    return (
        re.compile(rf"^feat\(mirror\): add {esc}@\S+$"),
        re.compile(rf"^feat\(mirror\): bump {esc} from \S+ to \S+$"),
        re.compile(rf"^feat\(mirror\): remove {esc}$"),
        re.compile(rf"^feat\(mirror\): enable {esc}@\S+$"),
        re.compile(rf"^feat\(mirror\): disable {esc}$"),
        re.compile(rf"^fix\(mirror\): configure {esc} \([^()]+\)$"),
    )


def _originals_subject_patterns(category: str) -> tuple[re.Pattern[str], ...]:
    esc = re.escape(category)
    return (
        re.compile(rf"^feat\(originals\): add [A-Za-z0-9_.-]+ in {esc}$"),
        re.compile(rf"^feat\(originals\): update {esc}/\S+$"),
        re.compile(rf"^feat\(originals\): remove [A-Za-z0-9_.-]+ from {esc}$"),
        re.compile(rf"^fix\(originals\): {esc} - \S.*$"),
    )


def extract_subject(raw_message: str) -> str:
    """Extracts the first non-comment line of a Git commit message, or empty if aborted."""
    for line in raw_message.splitlines():
        if line.startswith("#"):
            continue
        stripped = line.strip()
        if stripped:
            return stripped
        # Empty first line before body means blank subject.
        return ""
    return ""


def validate_commit_message(cls: Classification, raw_message: str) -> list[str]:
    """Validates ``raw_message`` against the staged ``Classification``."""
    errors = validate_boundaries(cls)
    if errors:
        return errors

    non_comments = [line for line in raw_message.splitlines() if not line.startswith("#")]
    if not any(line.strip() for line in non_comments):
        # Allow git to abort an empty commit message cleanly (`--allow-abort`).
        return []

    subject = extract_subject(raw_message)

    if cls.changelog:
        if not RELEASE_COMMIT_RE.match(subject):
            return [
                f"invalid release commit message `{subject}`: expected "
                "`chore(release): vYYYY.MM.DD.N` (with N >= 1)"
            ]
        return []

    if len(cls.units) == 1:
        kind, target = next(iter(cls.units))
        if kind == "mirror":
            if any(p.match(subject) for p in _mirror_subject_patterns(target)):
                return []
            return [
                f"invalid commit message `{subject}` for mirror `{target}`.\n"
                "Expected one of:\n"
                f"  - feat(mirror): add {target}@<ref>\n"
                f"  - feat(mirror): bump {target} from <old_ref> to <new_ref>\n"
                f"  - feat(mirror): remove {target}\n"
                f"  - feat(mirror): enable {target}@<ref>\n"
                f"  - feat(mirror): disable {target}\n"
                f"  - fix(mirror): configure {target} (<detail>)"
            ]

        if any(p.match(subject) for p in _originals_subject_patterns(target)):
            return []
        return [
            f"invalid commit message `{subject}` for originals category `{target}`.\n"
            "Expected one of:\n"
            f"  - feat(originals): add <hook_id> in {target}\n"
            f"  - feat(originals): update {target}/<target>\n"
            f"  - feat(originals): remove <hook_id> from {target}\n"
            f"  - fix(originals): {target} - <summary>"
        ]

    # Non-catalog commit: disallow spoofing catalog/release commit subjects.
    if RELEASE_COMMIT_RE.match(subject):
        return [
            "commit message uses `chore(release): vYYYY.MM.DD.N` without staging `CHANGELOG.md`"
        ]
    if CATALOG_SCOPE_SPOOF_RE.match(subject):
        return [
            f"commit message `{subject}` uses `(mirror)` or `(originals)` scope "
            "when no catalog source unit is staged"
        ]
    return []


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        prog="harness-catalog-commit-guard",
        description="Validate single-unit catalog commit boundaries and standardized messages.",
    )
    parser.add_argument(
        "--stage",
        choices=("pre-commit", "commit-msg"),
        required=True,
        help="Git hook stage being validated",
    )
    parser.add_argument(
        "--repo",
        default=".",
        help="Repository root directory (defaults to current working directory)",
    )
    parser.add_argument(
        "commit_msg_file",
        nargs="?",
        help="Path to the commit message file (required for --stage commit-msg)",
    )
    args = parser.parse_args(argv)

    repo = Path(args.repo).resolve()
    staged = staged_paths(repo)
    if not staged:
        return 0

    cls = classify_staged(repo, staged)

    if args.stage == "pre-commit":
        errors = validate_boundaries(cls)
    else:
        if not args.commit_msg_file:
            print(
                "catalog-commit-guard: --stage commit-msg requires a commit message file path",
                file=sys.stderr,
            )
            return 1
        msg_path = Path(args.commit_msg_file)
        if not msg_path.is_file():
            print(
                f"catalog-commit-guard: commit message file not found: {msg_path}",
                file=sys.stderr,
            )
            return 1
        raw_message = msg_path.read_text(encoding="utf-8", errors="replace")
        errors = validate_commit_message(cls, raw_message)

    if errors:
        for error in errors:
            print(f"catalog-commit-guard: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
