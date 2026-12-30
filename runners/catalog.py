"""Consolidate hook definitions spread under ``pre_commit_hooks/`` into the root
``.pre-commit-hooks.yaml`` and keep mirrored upstream copies in sync.

Layout conventions (see ``config/catalog.yaml``):

* ``<source_root>/<category>/originals/.pre-commit-hooks.yaml`` holds hooks
  authored in this repository. They are exported verbatim.
* ``<source_root>/<category>/<org>/<repo>/`` mirrors one upstream hook
  repository. ``.pre-commit-hooks.yaml`` and the license files are verbatim
  copies; ``sync.yaml`` records where they came from (upstream, ref, checksums)
  and which internal adaptations the build applies on top of them:

  ``pins``       replace ``additional_dependencies`` of a hook with packages
                 pinned to versions available in the internal mirrors
  ``drop``       hook ids that are not exported (each with a reason)
  ``overrides``  explicit replacement of any other hook key

Commands:

* ``build [--check]``  offline. Writes the root manifest, the generated hook
  catalog and the catalog snapshot used by the skill. ``--check`` fails when
  any of them is out of date.
* ``sync``             network. Re-downloads the mirrored files from ``ref``.
* ``add``              network. Creates a mirror directory and syncs it.
* ``list``             prints every source and its hooks.

``ruamel.yaml`` provides the comment-preserving round-trip. When ``pre_commit``
is importable the result is validated with the exact schema pre-commit enforces.
"""

from __future__ import annotations

import argparse
import hashlib
import io
import json
import os
import re
import shutil
import sys
import tempfile
import urllib.parse
import urllib.request
import zipfile
from dataclasses import dataclass, field
from datetime import date
from pathlib import Path

try:
    from ruamel.yaml import YAML
    from ruamel.yaml.comments import CommentedMap, CommentedSeq
    from ruamel.yaml.error import YAMLError
except ImportError:  # pragma: no cover - reported by main()
    YAML = None

REPO_ROOT = Path(__file__).resolve().parent.parent

HOOKS_FILE = ".pre-commit-hooks.yaml"
SYNC_FILE = "sync.yaml"
ORIGINALS = "originals"

# Top-level files that `sync` copies from an upstream archive.
WHITELIST = re.compile(
    rf"^(?:{re.escape(HOOKS_FILE)}|(?:LICENSE|LICENCE|NOTICE|COPYING|COPYRIGHT)[^/]*)$",
    re.IGNORECASE,
)
LICENSE_FILE = re.compile(r"^(?:LICENSE|LICENCE|COPYING|COPYRIGHT)[^/]*$", re.IGNORECASE)

STRONG_COPYLEFT = re.compile(r"(?<![A-Za-z])(?:AGPL|LGPL|GPL|SSPL|EUPL)", re.IGNORECASE)
WEAK_COPYLEFT = re.compile(r"(?<![A-Za-z])(?:MPL|EPL|CDDL)(?![A-Za-z])", re.IGNORECASE)

# Languages that run a file shipped inside the hook repository itself (a
# Dockerfile, a script). Such hooks cannot work when the manifest is mirrored
# without the rest of the upstream repository.
REPO_DEPENDENT_LANGUAGES = frozenset({"docker", "script", "unsupported_script"})

# What counts as a pinned dependency: `pkg==1.2.3`, `pkg@1.2.3`, `mod@v1.2.3`
# or the rust form `cli:crate:1.2.3`.
PINNED = re.compile(r"==|@v?\d|:\d")

# Fallback for when pre-commit is not importable; mirrors pre_commit.lang_base
# (a language whose ENVIRONMENT_DIR is None installs no environment).
ENVLESS_LANGUAGES = frozenset(
    {
        "docker_image",
        "fail",
        "pygrep",
        "script",
        "system",
        "unsupported",
        "unsupported_script",
    }
)

RUNTIMES = {
    "python": "Python",
    "node": "Node",
    "golang": "Go",
    "rust": "Rust",
    "coursier": "JVM (coursier)",
    "dotnet": ".NET",
    "system": "system binary",
    "script": "system binary",
    "unsupported": "system binary",
    "unsupported_script": "system binary",
    "docker_image": "Docker",
    "pygrep": "none",
    "fail": "none",
}

HEADER = """\
# =============================================================================
# AUTO-GENERATED FILE — DO NOT EDIT DIRECTLY
# =============================================================================
# Consolidated pre-commit hooks catalog exported from `{source_root}/`.
#
# Proprietary hooks are owned by {owner}.
# Mirrored/adapted hooks remain subject to their respective upstream open-source
# licenses. See `THIRD_PARTY_NOTICES.md` and each hook directory for details.
# =============================================================================
"""

SYNC_TEMPLATE = """\
# Managed by `harness-catalog`. Edit `license`, `pins`, `drop` and `overrides`
# by hand; `files`, `synced` and `commit` are rewritten by `harness-catalog sync`.
upstream: {upstream}
ref: {ref}
commit: {commit}
synced: null
license: {license}
files: {{}}
pins: {{}}
drop: []
overrides: {{}}
"""


class CatalogError(Exception):
    """A user-facing failure: bad layout, invalid manifest, failed download."""


@dataclass(frozen=True)
class Source:
    """A directory holding one ``.pre-commit-hooks.yaml``."""

    directory: Path
    category: str
    is_original: bool
    rel: str

    @property
    def hooks_file(self) -> Path:
        return self.directory / HOOKS_FILE

    @property
    def sync_file(self) -> Path:
        return self.directory / SYNC_FILE

    @property
    def slug(self) -> str:
        return self.directory.parent.name + "/" + self.directory.name


@dataclass
class HookInfo:
    """Plain view of one exported hook, used to render the catalog docs."""

    category: str
    source: Source
    id: str
    name: str
    description: str
    language: str
    entry: str
    args: list[str]
    stages: list[str]
    pass_filenames: bool
    always_run: bool
    upstream: str
    ref: str
    commit: str
    license: str


@dataclass
class BuildResult:
    manifest: str
    docs: str
    infos: list[HookInfo] = field(default_factory=list)
    mirrors: list[tuple[Source, dict]] = field(default_factory=list)
    errors: list[str] = field(default_factory=list)
    warnings: list[str] = field(default_factory=list)


# --- YAML helpers -----------------------------------------------------------


def _yaml() -> YAML:
    yaml = YAML()  # round-trip mode keeps comments, quotes and styles
    yaml.preserve_quotes = True
    yaml.width = 1_000_000  # never wrap long entries
    yaml.indent(mapping=2, sequence=2, offset=0)
    return yaml


def _dump(data) -> str:
    buf = io.StringIO()
    _yaml().dump(data, buf)
    return buf.getvalue()


def _load_yaml(path: Path):
    try:
        with path.open(encoding="utf-8") as fh:
            return _yaml().load(fh)
    except YAMLError as exc:
        raise CatalogError(f"{path}: invalid YAML: {exc}") from exc


# --- layout -----------------------------------------------------------------


def find_root(explicit: str | None = None) -> Path:
    """Locate the repository root (the directory holding ``config/catalog.yaml``)."""
    if explicit:
        candidate = Path(explicit).resolve()
        if not (candidate / "config/catalog.yaml").is_file():
            raise CatalogError(f"{candidate} is not the repository root (no config/catalog.yaml)")
        return candidate
    for candidate in (Path.cwd(), REPO_ROOT):
        if (candidate / "config/catalog.yaml").is_file():
            return candidate
    raise CatalogError(
        "could not find the repository root (no config/catalog.yaml). Run from the "
        "repository or pass --root."
    )


def load_config(root: Path) -> dict:
    cfg = _load_yaml(root / "config/catalog.yaml")
    if not isinstance(cfg, dict):  # pragma: no cover - malformed config
        raise CatalogError("config/catalog.yaml must be a mapping")
    data = {key: cfg.get(key) for key in cfg}
    missing = [
        key
        for key in ("owner", "source_root", "output", "github_mirror", "archive_url")
        if not data.get(key)
    ]
    if missing:
        raise CatalogError(f"config/catalog.yaml is missing: {', '.join(missing)}")
    return data


def discover(root: Path, source_root: str) -> list[Source]:
    """Every ``.pre-commit-hooks.yaml`` under ``source_root``, in stable order."""
    base = root / source_root
    sources = []
    for hooks_file in sorted(base.rglob(HOOKS_FILE), key=lambda p: p.as_posix()):
        directory = hooks_file.parent
        parts = directory.relative_to(base).parts
        if len(parts) < 2:
            raise CatalogError(
                f"{hooks_file}: expected under <category>/originals/ or <category>/<org>/<repo>/"
            )
        sources.append(
            Source(
                directory=directory,
                category=parts[0],
                is_original=parts[-1] == ORIGINALS,
                rel=directory.relative_to(root).as_posix(),
            )
        )
    return sources


def envless_languages() -> frozenset[str]:
    """Languages for which a pin is meaningless because no environment is built."""
    try:
        from pre_commit.all_languages import languages
    except ImportError:
        return ENVLESS_LANGUAGES
    without_env = {name for name, language in languages.items() if language.ENVIRONMENT_DIR is None}
    # `system` hooks run whatever is on PATH; additional_dependencies do nothing.
    return frozenset(without_env | {"system"})


# --- build ------------------------------------------------------------------


def _load_hooks(src: Source) -> list:
    data = _load_yaml(src.hooks_file)
    if not isinstance(data, list):
        raise CatalogError(f"{src.hooks_file}: expected a list of hooks")
    for hook in data:
        if not isinstance(hook, dict) or not isinstance(hook.get("id"), str):
            raise CatalogError(f"{src.hooks_file}: every hook needs a string `id`")
    return data


def _load_sync(src: Source) -> CommentedMap:
    if not src.sync_file.is_file():
        raise CatalogError(f"{src.rel}: mirror directory is missing {SYNC_FILE}")
    meta = _load_yaml(src.sync_file)
    if not isinstance(meta, dict):
        raise CatalogError(f"{src.sync_file}: expected a mapping")
    for key in ("upstream", "ref", "license"):
        if not meta.get(key):
            raise CatalogError(f"{src.sync_file}: `{key}` is required")
    for key in ("pins", "overrides"):
        if meta.get(key) is None:
            meta[key] = CommentedMap()
        elif not isinstance(meta[key], dict):
            raise CatalogError(f"{src.sync_file}: `{key}` must be a mapping of hook id")
    if meta.get("drop") is None:
        meta["drop"] = CommentedSeq()
    elif not isinstance(meta["drop"], list):
        raise CatalogError(f"{src.sync_file}: `drop` must be a list")
    files = meta.get("files")
    if files is None:
        meta["files"] = CommentedMap()
    elif not isinstance(files, dict):
        raise CatalogError(f"{src.sync_file}: `files` must be a mapping of sha256")
    return meta


def _sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def _check_mirror(
    src: Source, meta: dict, envless: frozenset[str], errors: list[str], warnings: list[str]
) -> None:
    for name, digest in sorted((meta.get("files") or {}).items()):
        path = src.directory / name
        if not path.is_file():
            errors.append(f"{src.rel}: {name} is listed in {SYNC_FILE} but missing")
        elif _sha256(path.read_bytes()) != digest:
            errors.append(
                f"{src.rel}: {name} differs from the upstream copy recorded in "
                f"{SYNC_FILE} (mirrors are verbatim; use `pins`/`overrides`, or "
                f"run `harness-catalog sync`)"
            )
    license_files = [p.name for p in src.directory.iterdir() if LICENSE_FILE.match(p.name)]
    if not license_files:
        errors.append(
            f"{src.rel}: no license file mirrored. Upstream files may only be copied "
            f"under a permissive license; author an equivalent hook in originals/ instead"
        )
    declared = str(meta["license"])
    if declared == "NOASSERTION":
        errors.append(f"{src.rel}: license not identified, fill `license` in {SYNC_FILE}")
    if STRONG_COPYLEFT.search(declared):
        errors.append(
            f"{src.rel}: license `{declared}` is copyleft; mirrored files must be "
            f"permissively licensed (author an equivalent hook in originals/ instead)"
        )
    elif WEAK_COPYLEFT.search(declared):
        warnings.append(f"{src.rel}: license `{declared}` is weak copyleft, review it")


def _as_list(value) -> list[str]:
    if value is None:
        return []
    if isinstance(value, (list, tuple)):
        return [str(item) for item in value]
    return [str(value)]


def _apply_sync(
    src: Source,
    meta: dict,
    hooks: list,
    envless: frozenset[str],
    errors: list[str],
    warnings: list[str],
) -> None:
    drop = {entry["id"]: entry.get("reason", "") for entry in meta["drop"]}
    pins = meta["pins"]
    overrides = meta["overrides"]
    present = [hook["id"] for hook in hooks]
    for hid in drop:
        if hid not in present:
            errors.append(f"{src.rel}: `drop` target `{hid}` is not in the upstream manifest")
        if hid in pins or hid in overrides:
            errors.append(f"{src.rel}: `{hid}` is dropped and also pinned/overridden")
    for key in pins:
        if key not in present:
            errors.append(f"{src.rel}: `pins` target `{key}` is not in the upstream manifest")
    for key in overrides:
        if key not in present:
            errors.append(f"{src.rel}: `overrides` target `{key}` is not in the manifest")
    for index in reversed(range(len(hooks))):
        hook = hooks[index]
        hid = hook["id"]
        if hid in drop:
            del hooks[index]
            continue
        if hid in pins:
            language = hook.get("language", "system")
            if language in envless:
                errors.append(
                    f"{src.rel}: pin for `{hid}` but language `{language}` installs no environment"
                )
            else:
                deps = _as_list(pins[hid])
                seq = CommentedSeq(deps)
                seq.fa.set_flow_style()
                hook["additional_dependencies"] = seq
        for key, value in (overrides.get(hid) or {}).items():
            hook[key] = value


def _check_pins(src: Source, hooks: list, envless: frozenset[str], errors: list[str]) -> None:
    """Every hook that gets an environment must install exactly pinned packages.

    Upstream hook repositories usually install their own tool through their own
    package (``pip install .``, ``npm install .``, ``go install ./...``), which
    does not happen here: the tool has to come from a pinned dependency.
    """
    for hook in hooks:
        hid = hook["id"]
        language = hook.get("language", "system")
        if src.is_original is False and language in REPO_DEPENDENT_LANGUAGES:
            errors.append(
                f"{src.rel}: `{hid}` uses language `{language}`, which runs a file from "
                f"the upstream repository and cannot be mirrored; add it to `drop`"
            )
        if language in envless:
            continue
        deps = _as_list(hook.get("additional_dependencies"))
        if not deps:
            errors.append(f"{src.rel}: `{hid}` has no pinned dependency to install its tool")
        for dep in deps:
            if not PINNED.search(dep):
                errors.append(f"{src.rel}: `{hid}` dependency `{dep}` is not pinned")


def _banner(src: Source, meta: dict | None) -> str:
    lines = ["# " + "-" * 77]
    if meta is None:
        lines.append(f"# Source:    {src.rel} (original, proprietary)")
    else:
        commit = meta.get("commit")
        commit = f" ({str(commit)[:12]})" if commit else ""
        lines += [
            f"# Source:    {src.rel}",
            f"# Upstream:  {meta.get('upstream', '')}",
            f"# Ref:       {meta.get('ref', '')}{commit}",
            f"# License:   {meta.get('license', '')}",
        ]
    lines.append("# " + "-" * 77)
    return "\n".join(lines) + "\n"


def _hook_info(src: Source, meta: dict | None, hook: dict) -> HookInfo:
    return HookInfo(
        category=src.category,
        source=src,
        id=hook["id"],
        name=str(hook.get("name", hook["id"])),
        description=str(hook.get("description", "")),
        language=str(hook.get("language", "system")),
        entry=str(hook.get("entry", "")),
        args=_as_list(hook.get("args")),
        stages=_as_list(hook.get("stages")),
        pass_filenames=bool(hook.get("pass_filenames", True)),
        always_run=bool(hook.get("always_run", False)),
        upstream=str(meta.get("upstream", "")) if meta else "",
        ref=str(meta.get("ref", "")) if meta else "",
        commit=str(meta.get("commit") or "") if meta else "",
        license=str(meta.get("license", "")) if meta else "proprietary",
    )


def _validate_with_pre_commit(text: str, errors: list[str]) -> None:
    try:
        from pre_commit.clientlib import InvalidManifestError, load_manifest
    except ImportError:  # pragma: no cover - pre-commit is a dev dependency
        return
    fd, name = tempfile.mkstemp(suffix=".yaml")
    try:
        with os.fdopen(fd, "w", encoding="utf-8", newline="\n") as fh:
            fh.write(text)
        try:
            load_manifest(name)
        except InvalidManifestError as exc:
            message = str(exc).replace(name, "<catalog>")
            errors.append(f"pre-commit rejected the manifest: {message[:800]}")
    finally:
        os.unlink(name)


def build(root: Path, cfg: dict) -> BuildResult:
    """Consolidate every source into the manifest text and the catalog docs."""
    if YAML is None:
        raise CatalogError("ruamel.yaml is required (install the `dev` extra)")
    envless = envless_languages()
    errors: list[str] = []
    warnings: list[str] = []
    infos: list[HookInfo] = []
    mirrors: list[tuple[Source, dict]] = []
    seen: dict[str, str] = {}
    chunks = [
        HEADER.format(source_root=cfg["source_root"], owner=cfg["owner"]),
    ]
    sources = discover(root, cfg["source_root"])
    if not sources:
        errors.append(
            f"no .pre-commit-hooks.yaml found under {cfg['source_root']}/ "
            f"(expected <category>/originals/ or <category>/<org>/<repo>/)"
        )
    for src in sources:
        try:
            hooks = _load_hooks(src)
        except CatalogError as exc:
            errors.append(str(exc))
            continue
        meta = None
        if not src.is_original:
            try:
                meta = _load_sync(src)
            except CatalogError as exc:
                errors.append(str(exc))
                meta = None
            if meta is not None:
                _check_mirror(src, meta, envless, errors, warnings)
        if meta is not None:
            mirrors.append((src, meta))
            _apply_sync(src, meta, hooks, envless, errors, warnings)
            _check_pins(src, hooks, envless, errors)
        for hook in hooks:
            hid = hook["id"]
            if hid in seen:
                errors.append(
                    f"duplicate hook id `{hid}`: {seen[hid]} and {src.rel} "
                    f"(pre-commit keeps only the last one; drop one of them)"
                )
            else:
                seen[hid] = src.rel
                infos.append(_hook_info(src, meta, hook))
        if not hooks:
            warnings.append(f"{src.rel}: exports no hooks")
            continue
        chunks.append(_banner(src, meta))
        chunks.append(_dump(hooks))
    manifest = "".join(chunks)
    _validate_with_pre_commit(manifest, errors)
    docs = render_catalog(infos, cfg)
    return BuildResult(
        manifest=manifest, docs=docs, infos=infos, mirrors=mirrors, errors=errors, warnings=warnings
    )


# --- generated catalog ------------------------------------------------------


def _cell(value: str) -> str:
    value = str(value).replace("\n", " ").strip()
    if not value:
        return ""
    return value.replace("|", "\\|")


def _code(value: str) -> str:
    value = _cell(str(value))
    if "`" in value:
        return f"``{value}``"
    return f"`{value}`"


def _entry(info: HookInfo) -> str:
    parts = [info.entry, *info.args] if info.entry else info.args
    return " ".join(parts)


def render_catalog(infos: list[HookInfo], cfg: dict) -> str:
    """The generated hook catalog, shared by docs/ and the skill snapshot."""
    by_source: dict[Source, list[HookInfo]] = {}
    for info in infos:
        by_source.setdefault(info.source, []).append(info)
    out = [
        "<!-- AUTO-GENERATED by `harness-catalog build` — do not edit by hand. -->",
        "<!-- Sources: pre_commit_hooks/ (mirrors and originals) and config/catalog.yaml. -->",
        "",
        "# Hook catalog",
        "",
        "Every hook exported by this repository's `.pre-commit-hooks.yaml`.",
        "",
        "## Using a hook",
        "",
        "```yaml",
        "repos:",
        f"  - repo: {cfg.get('repository_url', '<this repository>')}",
        "    rev: vX.Y.Z            # a tag of this repository",
        "    hooks:",
        "      - id: trailing-whitespace",
        "      - id: ruff-check",
        "        args: [--fix, --exit-non-zero-on-fix]",
        "      - id: task-run        # same hook twice: give each an alias",
        "        alias: tests-api",
        "```",
        "",
        "Any hook property (`args`, `stages`, `files`, `exclude`, `alias`, "
        "`additional_dependencies`, ...) can be overridden by the consumer, and an "
        "override **replaces** the default shown below: when changing `args`, repeat "
        "the defaults you want to keep.",
        "",
        "## Columns",
        "",
        "| Column | Meaning |",
        "| :--- | :--- |",
        "| `id` | Value for `hooks:` → `id:` in the consumer `.pre-commit-config.yaml`. |",
        "| `description` | Upstream description of the hook. |",
        "| `language` | Environment prek provisions for the hook. Every machine "
        "that enables the hook needs that runtime (or the download prek "
        "performs for it). |",
        "| `stages` | Git hooks it runs on unless the consumer overrides `stages`. "
        "`all` means every stage. |",
        "| `entry` | Command plus default `args`. |",
        "",
        "Runtime per `language`: "
        + ", ".join(f"`{key}` → {value}" for key, value in sorted(RUNTIMES.items()))
        + ".",
        "",
    ]
    for category in sorted({info.category for info in infos}):
        out += [f"## {category}", ""]
        sources = [src for src in by_source if src.category == category]
        for src in sources:
            group = by_source[src]
            if src.is_original:
                out += ["### Original (proprietary)", "", f"Directory `{src.rel}/`.", ""]
            else:
                first = group[0]
                commit = f" · commit `{first.commit[:12]}`" if first.commit else ""
                out += [
                    f"### {src.slug} (mirror)",
                    "",
                    f"Upstream {first.upstream} · ref `{first.ref}`{commit} · license "
                    f"`{first.license}` · directory `{src.rel}/`.",
                    "",
                ]
            out += [
                "| id | description | language | stages | entry |",
                "| :--- | :--- | :--- | :--- | :--- |",
            ]
            for info in group:
                stages = ", ".join(info.stages) if info.stages else "all"
                out.append(
                    f"| {_code(info.id)} | {_cell(info.description)} | "
                    f"{_code(info.language)} | {stages} | {_code(_entry(info))} |"
                )
            out.append("")
    return "\n".join(out).rstrip("\n") + "\n"


# --- outputs ----------------------------------------------------------------


def render_readme(src: Source, meta: dict) -> str:
    """The sync README of one mirror directory, from the user template."""
    slug = src.slug
    upstream = str(meta["upstream"])
    ref = str(meta["ref"])
    commit = str(meta.get("commit") or "")
    synced = str(meta.get("synced") or "")
    license_ = str(meta["license"])
    branch = str(meta.get("branch") or "")
    pinned = {k: v for k, v in (meta.get("pins") or {}).items()}
    dropped = list(meta.get("drop") or [])
    overridden = {k: v for k, v in (meta.get("overrides") or {}).items()}
    mirrored = [name for name in sorted(meta.get("files") or {}) if name != HOOKS_FILE]

    out = [
        f"# {slug} (internal mirror)",
        "",
        f"Upstream pre-commit hook definitions mirrored from [`{upstream}`]({upstream}).",
        "",
        "## Upstream Sync Metadata",
        "",
        "| Field | Value |",
        "| :--- | :--- |",
        f"| **Upstream Repository** | {upstream} |",
        f"| **Synced Version / Tag** | `{ref}` |",
        f"| **Synced Commit SHA** | `{commit[:12] if commit else 'unknown'}` |",
        f"| **Last Synced Date** | {synced or 'unknown'} |",
        f"| **License** | `{license_}` (mirrored `LICENSE*` files below) |",
        "",
        "## Quick Update Links",
        "",
        f"- **Releases / Tags:** {upstream}/tags",
    ]
    if branch:
        out.append(f"- **Diff since last sync:** {upstream}/compare/{ref}...{branch}")
    out += [
        f"- **Upstream `{HOOKS_FILE}` history:** {upstream}/commits?path={HOOKS_FILE}",
        "",
        "## Synced Files & Local Modifications",
        "",
        f"- `{HOOKS_FILE}` — verbatim copy from upstream `{ref}` "
        "(checksum recorded in `sync.yaml`).",
    ]
    for name in mirrored:
        out.append(f"- `{name}` — verbatim copy from upstream `{ref}`.")
    out += [
        "- `sync.yaml` — sync metadata and the adaptations the build applies "
        "(pins, drops, overrides).",
        "- `README.md` — generated from `sync.yaml` by `harness-catalog build`; "
        "do not edit by hand.",
        "",
    ]
    if pinned:
        out += ["### Pins", ""]
        for hid, deps in pinned.items():
            deps = _as_list(deps)
            out.append(f"- `{hid}`: {'`' + '`, `'.join(deps) + '`' if deps else '(none)'}")
        out += [
            "",
            "Injected as `additional_dependencies` when consolidating the root "
            "manifest, because the upstream repository installs its own tool "
            "through its own package, which is not mirrored here.",
            "",
        ]
    if dropped:
        out += ["### Dropped hooks", ""]
        for entry in dropped:
            reason = str(entry.get("reason") or "no reason given")
            out.append(f"- `{entry['id']}` — {reason}")
        out.append("")
    if overridden:
        out += ["### Overrides", ""]
        for hid, values in overridden.items():
            keys = ", ".join(f"`{key}`" for key in values)
            out.append(f"- `{hid}`: {keys}")
        out.append("")
    if not (pinned or dropped or overridden):
        out += [
            "None: the exported manifest is the verbatim upstream definition.",
            "",
        ]
    out += [
        "## How to Update",
        "",
        "1. Open the **Diff since last sync** link above and inspect changes to "
        f"`{HOOKS_FILE}` (and license files).",
        f"2. Run `harness-catalog sync --only {slug}` to refresh the mirrored files "
        f"and the checksums in `sync.yaml`.",
        "3. Review the **Pins** below against the upstream change (tool versions may need a bump).",
        "4. Update the **Upstream Version / Tag** entry in the root "
        "`THIRD_PARTY_NOTICES.md` if the license changed, and run "
        "`harness-catalog build`.",
        "",
    ]
    return "\n".join(out).rstrip("\n") + "\n"


def render_notices(root: Path, cfg: dict, mirrors: list[tuple[Source, dict]]) -> str:
    """`THIRD_PARTY_NOTICES.md`: component summary plus full license texts."""
    owner = cfg["owner"]
    out = [
        "<!-- AUTO-GENERATED by `harness-catalog build` — do not edit by hand. -->",
        "<!-- License texts are embedded verbatim from the mirrored LICENSE files, -->",
        "<!-- so automated whitespace fixers must not touch this file. -->",
        "",
        "# Third-Party Notices",
        "",
        f"This repository is proprietary to **{owner}**, except for third-party "
        "open-source components mirrored or adapted under `pre_commit_hooks/`, "
        "which remain subject to their respective original licenses listed below.",
        "",
        "## Summary of Third-Party Components",
        "",
        "| Component | Local Path | Upstream Version / Commit | License |",
        "| :--- | :--- | :--- | :--- |",
    ]
    for src, meta in sorted(mirrors, key=lambda item: item[0].rel):
        commit = str(meta.get("commit") or "")
        version = f"`{meta['ref']}`" + (f" (`{commit[:12]}`)" if commit else "")
        out.append(
            f"| [{src.slug}]({meta['upstream']}) | `{src.rel}/` | {version} | `{meta['license']}` |"
        )
    out += [
        "",
        "---",
        "",
        "## License Notices",
        "",
        "Each notice covers one unique license text; mirrors that share the same "
        "text share the same notice.",
        "",
    ]
    unique: dict[str, dict] = {}
    for src, _meta in sorted(mirrors, key=lambda item: item[0].rel):
        for path in sorted(src.directory.iterdir()):
            if not path.is_file() or not LICENSE_FILE.match(path.name):
                continue
            text = path.read_text(encoding="utf-8", errors="replace")
            digest = _sha256(text.encode("utf-8"))
            entry = unique.setdefault(
                digest,
                {
                    "license": guess_license(src.directory),
                    "files": [path.name],
                    "text": text,
                    "used_by": [],
                },
            )
            if path.name not in entry["files"]:
                entry["files"].append(path.name)
            entry["used_by"].append(f"`{src.rel}/{path.name}`")
    for entry in sorted(unique.values(), key=lambda item: (item["license"], item["files"])):
        files = ", ".join(f"`{name}`" for name in entry["files"])
        out += [
            f"### {entry['license']} ({files})",
            "",
            "Used by: " + ", ".join(sorted(entry["used_by"])),
            "",
            "```text",
            entry["text"].rstrip("\n"),
            "```",
            "",
        ]
    return "\n".join(out).rstrip("\n") + "\n"


def outputs(root: Path, cfg: dict, result: BuildResult) -> dict[Path, str]:
    mapping = {root / cfg["output"]: result.manifest, root / cfg["docs_output"]: result.docs}
    skill = cfg.get("skill_catalog_output")
    if skill:
        mapping[root / skill] = result.docs
    notices = cfg.get("notices_output")
    if notices and result.mirrors:
        mapping[root / notices] = render_notices(root, cfg, result.mirrors)
    for src, meta in result.mirrors:
        mapping[src.directory / "README.md"] = render_readme(src, meta)
    return mapping


def _write(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(text.encode("utf-8"))


def _is_current(path: Path, text: str) -> bool:
    return path.is_file() and path.read_bytes() == text.encode("utf-8")


# --- sync -------------------------------------------------------------------


def _download(url: str, timeout: int = 180) -> bytes:
    request = urllib.request.Request(url, headers={"User-Agent": "harness-catalog"})
    try:
        with urllib.request.urlopen(request, timeout=timeout) as response:  # noqa: S310
            data = response.read()
    except OSError as exc:
        raise CatalogError(f"download failed: {url}: {exc}") from exc
    if not data.startswith(b"PK"):
        raise CatalogError(f"{url}: response is not a zip archive")
    return data


def extract_whitelisted(blob: bytes, extra: list[str] | None = None) -> dict[str, bytes]:
    """Return only the whitelisted top-level files of an upstream archive.

    The archive is untrusted input: entries are read by name, never extracted to
    disk, and anything outside the whitelist is ignored.
    """
    allowed = set(extra or [])
    files: dict[str, bytes] = {}
    try:
        with zipfile.ZipFile(io.BytesIO(blob)) as archive:
            for info in archive.infolist():
                if info.is_dir():
                    continue
                parts = info.filename.split("/")
                if len(parts) < 2:  # GitHub archives always wrap files in a root dir
                    continue
                name = "/".join(parts[1:])
                if not name or ".." in parts or name.startswith("/"):
                    continue
                if not (WHITELIST.match(name) or name in allowed):
                    continue
                if ((info.external_attr >> 16) & 0o170000) == 0o120000:  # symlink
                    continue
                files[name] = archive.read(info)
    except zipfile.BadZipFile as exc:
        raise CatalogError(f"not a zip archive: {exc}") from exc
    return files


def _split_upstream(meta: dict) -> tuple[str, str, str]:
    match = re.fullmatch(
        r"(https?://[^/]+)/([^/]+)/([^/]+?)(?:\.git)?/?", str(meta["upstream"]).rstrip("/")
    )
    if not match:
        raise CatalogError(f"{meta['upstream']!r}: expected https://<host>/<org>/<repo>")
    return match.group(2), match.group(3), match.group(1)


def _api_base(cfg: dict) -> str | None:
    api = cfg.get("github_api")
    if api:
        return str(api).rstrip("/")
    if str(cfg["github_mirror"]).rstrip("/") == "https://github.com":
        return "https://api.github.com"
    return None


def _api_json(cfg: dict, path: str):
    api = _api_base(cfg)
    if not api:
        return None
    url = f"{api}{path}"
    request = urllib.request.Request(
        url, headers={"User-Agent": "harness-catalog", "Accept": "application/vnd.github+json"}
    )
    try:
        with urllib.request.urlopen(request, timeout=30) as response:  # noqa: S310
            return json.loads(response.read().decode("utf-8"))
    except (OSError, ValueError):
        return None


def resolve_commit(cfg: dict, owner: str, repo: str, ref: str) -> str | None:
    data = _api_json(cfg, f"/repos/{owner}/{repo}/commits/{urllib.parse.quote(ref, safe='')}")
    if isinstance(data, dict) and data.get("sha"):
        return str(data["sha"])
    return None


def latest_tag(cfg: dict, owner: str, repo: str) -> str | None:
    for path in (
        f"/repos/{owner}/{repo}/releases/latest",
        f"/repos/{owner}/{repo}/tags?per_page=1",
    ):
        data = _api_json(cfg, path)
        if isinstance(data, dict) and data.get("tag_name"):
            return str(data["tag_name"])
        if isinstance(data, list) and data and data[0].get("name"):
            return str(data[0]["name"])
    return None


def sync_mirror(root: Path, cfg: dict, src: Source, *, resolve: bool = True) -> list[str]:
    """Refresh the verbatim files of one mirror from its recorded ``ref``."""
    meta = _load_sync(src)
    owner, repo, _ = _split_upstream(meta)
    ref = str(meta["ref"])
    url = str(cfg["archive_url"]).format(
        github_mirror=str(cfg["github_mirror"]).rstrip("/"),
        owner=owner,
        repo=repo,
        ref=urllib.parse.quote(ref, safe=""),
    )
    files = extract_whitelisted(_download(url), _as_list(meta.get("extra_files")))
    if HOOKS_FILE not in files:
        raise CatalogError(f"{src.rel}: {url} has no {HOOKS_FILE} at its root")
    digests = {}
    for name in sorted(files):
        (src.directory / name).write_bytes(files[name])
        digests[name] = _sha256(files[name])
    notes = [f"synced {src.rel} from {ref}: {', '.join(sorted(files))}"]
    checksums = CommentedMap()
    for name, digest in sorted(digests.items()):
        checksums[name] = digest
    meta["files"] = checksums
    meta["synced"] = date.today()
    if resolve:
        commit = resolve_commit(cfg, owner, repo, ref)
        if commit:
            meta["commit"] = commit
        repo_data = _api_json(cfg, f"/repos/{owner}/{repo}")
        if isinstance(repo_data, dict) and repo_data.get("default_branch"):
            meta["branch"] = repo_data["default_branch"]
    _write(src.sync_file, _dump(meta))
    return notes


# (regex, SPDX prefix, versioned). A license text often quotes other licenses by
# name, so the title that appears first in the file wins.
LICENSE_TITLES = (
    (r"GNU\s+AFFERO\s+GENERAL\s+PUBLIC\s+LICENSE", "AGPL", True),
    (r"GNU\s+LESSER\s+GENERAL\s+PUBLIC\s+LICENSE", "LGPL", True),
    (r"GNU\s+(?:GENERAL|LIBRARY)\s+PUBLIC\s+LICENSE", "GPL", True),
    (r"Apache\s+License\s*,?\s*(?:Version\s+)?2\.0", "Apache-2.0", False),
    (r"MIT\s+License", "MIT", False),
    (r"Mozilla\s+Public\s+License", "MPL-2.0", False),
    (r"(?:BSD\s+\d-Clause|\d-Clause\s+BSD)", "BSD", False),
    (r"ISC\s+License", "ISC", False),
    (r"\bUnlicense\b", "Unlicense", False),
)
LICENSE_NOTICES = (
    (
        r"Permission\s+is\s+hereby\s+granted,\s+free\s+of\s+charge,\s+to\s+any\s+person"
        r"\s+obtaining\s+a\s+copy\s+of\s+this\s+software\s+and\s+associated"
        r"\s+documentation",
        "MIT",
    ),
    (
        r"Permission\s+to\s+use,\s+copy,\s+modify,\s+and(?:/or)?\s+distribute\s+this"
        r"\s+software",
        "ISC",
    ),
)


def _detect_license(text: str) -> str | None:
    """Best-effort SPDX guess from a license file, to be confirmed by a human."""
    first = None
    for pattern, spdx, versioned in LICENSE_TITLES:
        match = re.search(pattern, text, re.IGNORECASE)
        if match and (first is None or match.start() < first[0].start()):
            first = (match, spdx, versioned)
    if first is not None:
        match, spdx, versioned = first
        if spdx == "BSD":
            clauses = re.search(r"\d", match.group(0))
            return f"BSD-{clauses.group(0)}-Clause"
        version = re.search(r"Version\s+(\d+(?:\.\d+)?)", text[match.start() :][:400], re.I)
        if versioned and version:
            return f"{spdx}-{version.group(1)}"
        return spdx
    for pattern, spdx in LICENSE_NOTICES:
        if re.search(pattern, text, re.IGNORECASE):
            return spdx
    if re.search(r"Redistribution\s+and\s+use\s+in\s+source\s+and\s+binary\s+forms", text, re.I):
        clause = r"Neither\s+the\s+name"
        return "BSD-3-Clause" if re.search(clause, text, re.I) else "BSD-2-Clause"
    if "www.apache.org/licenses/LICENSE-2.0" in text:
        return "Apache-2.0"
    if re.search(r"CC0|Creative\s+Commons\s+Zero", text, re.I):
        return "CC0-1.0"
    return None


def guess_license(directory: Path) -> str:
    detected = []
    for path in sorted(directory.iterdir()):
        if path.is_file() and LICENSE_FILE.match(path.name):
            found = _detect_license(path.read_text(encoding="utf-8", errors="replace"))
            if found and found not in detected:
                detected.append(found)
    return " OR ".join(detected) if detected else "NOASSERTION"


def add_mirror(
    root: Path, cfg: dict, slug: str, category: str, ref: str, commit: str | None = None
) -> Source:
    """Create a mirror directory and perform its first sync."""
    owner, _, repo = slug.partition("/")
    if not owner or not repo:
        raise CatalogError(f"{slug!r}: expected <org>/<repo>")
    directory = root / cfg["source_root"] / category / owner / repo
    if directory.exists():
        raise CatalogError(f"{directory} already exists")
    if ref == "latest":
        api_ref = latest_tag(cfg, owner, repo)
        if not api_ref:
            raise CatalogError("could not resolve the latest tag; pass --ref explicitly")
        ref = api_ref
    directory.mkdir(parents=True)
    _write(
        directory / SYNC_FILE,
        SYNC_TEMPLATE.format(
            upstream=f"https://github.com/{owner}/{repo}",
            ref=ref,
            commit="null",
            license="NOASSERTION",
        ),
    )
    src = Source(
        directory=directory,
        category=category,
        is_original=False,
        rel=directory.relative_to(root).as_posix(),
    )
    try:
        sync_mirror(root, cfg, src, resolve=not commit)
        meta = _load_sync(src)
        meta["license"] = guess_license(directory)
        if commit:
            meta["commit"] = commit
        _write(src.sync_file, _dump(meta))
    except BaseException:
        shutil.rmtree(directory, ignore_errors=True)
        raise
    return src


# --- commands ---------------------------------------------------------------


def _report(result: BuildResult) -> None:
    for warning in result.warnings:
        print(f"warning: {warning}", file=sys.stderr)
    for error in result.errors:
        print(f"error: {error}", file=sys.stderr)


def cmd_build(args: argparse.Namespace) -> int:
    root = find_root(args.root)
    cfg = load_config(root)
    result = build(root, cfg)
    _report(result)
    if result.errors:
        return 1
    mapping = outputs(root, cfg, result)
    if args.check:
        stale = [path for path, text in mapping.items() if not _is_current(path, text)]
        for path in stale:
            print(f"out of date: {path.relative_to(root).as_posix()}", file=sys.stderr)
        if stale:
            print("run `harness-catalog build` and commit the result", file=sys.stderr)
            return 1
        print(f"catalog is up to date: {len(result.infos)} hooks")
        return 0
    for path, text in mapping.items():
        _write(path, text)
    sources = {info.source for info in result.infos}
    print(f"wrote {len(result.infos)} hooks from {len(sources)} sources")
    for path in mapping:
        print(f"  {path.relative_to(root).as_posix()}")
    return 0


def cmd_sync(args: argparse.Namespace) -> int:
    root = find_root(args.root)
    cfg = load_config(root)
    mirrors = [src for src in discover(root, cfg["source_root"]) if not src.is_original]
    if args.only:
        wanted = {item.rstrip("/") for item in args.only}

        def matches(src: Source) -> bool:
            return any(
                src.slug == item or src.rel == item or src.rel.endswith("/" + item)
                for item in wanted
            )

        mirrors = [src for src in mirrors if matches(src)]
    if not mirrors:
        print("no mirror matches", file=sys.stderr)
        return 1
    failed = 0
    for src in mirrors:
        try:
            for note in sync_mirror(root, cfg, src, resolve=not args.no_resolve_commit):
                print(note)
        except CatalogError as exc:
            failed += 1
            print(f"error: {exc}", file=sys.stderr)
    print(f"synced {len(mirrors) - failed}/{len(mirrors)} mirrors; run `harness-catalog build`")
    return 1 if failed else 0


def cmd_add(args: argparse.Namespace) -> int:
    root = find_root(args.root)
    cfg = load_config(root)
    src = add_mirror(root, cfg, args.slug, args.category, args.ref, args.commit)
    meta = _load_sync(src)
    print(f"created {src.rel}")
    print(f"  ref:     {meta['ref']}")
    print(f"  commit:  {meta.get('commit') or 'unknown (no API configured)'}")
    print(f"  license: {meta['license']}")
    print("next steps:")
    print(f"  1. confirm `license` in {src.sync_file.relative_to(root).as_posix()}")
    print("  2. add `pins` (pinned packages) and `drop` entries if needed")
    print(f"  3. write {src.directory.relative_to(root).as_posix()}/README.md")
    print("  4. update THIRD_PARTY_NOTICES.md")
    print("  5. run `harness-catalog build`")
    return 0


def cmd_list(args: argparse.Namespace) -> int:
    root = find_root(args.root)
    cfg = load_config(root)
    envless = envless_languages()
    for src in discover(root, cfg["source_root"]):
        hooks = _load_hooks(src)
        errors: list[str] = []
        warnings: list[str] = []
        if src.is_original:
            _check_pins(src, hooks, envless, errors)
            print(
                f"{src.category:<11} original  {len(hooks):>2} hooks  "
                f"{'ERROR' if errors else 'ok':<5} {src.rel}"
            )
        else:
            meta = _load_sync(src)
            _check_mirror(src, meta, envless, errors, warnings)
            _apply_sync(src, meta, hooks, envless, errors, warnings)
            _check_pins(src, hooks, envless, errors)
            status = "ERROR" if errors else "ok"
            print(
                f"{src.category:<11} mirror    {len(hooks):>2} hooks  {status:<5} "
                f"{meta['license']:<22} {src.rel}"
            )
            for error in errors:
                print(f"  error: {error}")
            for warning in warnings:
                print(f"  warning: {warning}")
        if args.hooks:
            for hook in hooks:
                print(f"    - {hook['id']}")
    return 0


def main(argv: list[str] | None = None) -> int:
    if YAML is None:
        print("error: ruamel.yaml is required (install the `dev` extra)", file=sys.stderr)
        return 2
    parser = argparse.ArgumentParser(
        prog="harness-catalog", description="Maintain the consolidated pre-commit hooks catalog."
    )
    common = argparse.ArgumentParser(add_help=False)
    common.add_argument("--root", help="repository root (default: auto-detected)")
    commands = parser.add_subparsers(dest="command", required=True)

    build_parser = commands.add_parser(
        "build",
        parents=[common],
        help="consolidate sources into the root manifest",
    )
    build_parser.add_argument("--check", action="store_true", help="fail when outputs are stale")
    build_parser.set_defaults(func=cmd_build)

    sync_parser = commands.add_parser(
        "sync", parents=[common], help="refresh mirrored files from upstream"
    )
    sync_parser.add_argument(
        "--only", action="append", metavar="ORG/REPO", help="limit to the given mirrors"
    )
    sync_parser.add_argument(
        "--no-resolve-commit", action="store_true", help="do not query the API for the commit SHA"
    )
    sync_parser.set_defaults(func=cmd_sync)

    add_parser = commands.add_parser("add", parents=[common], help="create and sync a new mirror")
    add_parser.add_argument("slug", metavar="ORG/REPO")
    add_parser.add_argument("--category", required=True, help="category directory")
    add_parser.add_argument("--ref", required=True, help="tag, branch, commit or `latest`")
    add_parser.add_argument("--commit", help="commit SHA when the API is not reachable")
    add_parser.set_defaults(func=cmd_add)

    list_parser = commands.add_parser("list", parents=[common], help="list sources and hooks")
    list_parser.add_argument("--hooks", action="store_true", help="also print hook ids")
    list_parser.set_defaults(func=cmd_list)

    args = parser.parse_args(argv)
    try:
        return args.func(args)
    except CatalogError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
