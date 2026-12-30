"""Shared fixtures: a minimal repository layout for the catalog tooling."""

from __future__ import annotations

import hashlib
import json
import sys
import textwrap
from pathlib import Path

import pytest

# Importable `runners` even when the package is not installed in the current
# interpreter (e.g. the pre-commit hook environment, which only installs pytest).
sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

CATALOG_CONFIG = """\
owner: "ACME"
repository_url: https://git.example.com/acme/git-hooks
source_root: pre_commit_hooks
output: .pre-commit-hooks.yaml
docs_output: docs/HOOKS.md
notices_output: THIRD_PARTY_NOTICES.md
skill_catalog_output: skill/references/catalog.md
github_mirror: https://mirror.example.com
archive_url: "{github_mirror}/{owner}/{repo}/archive/{ref}.zip"
github_api: ""
"""


def write(path: Path, text: str) -> Path:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(textwrap.dedent(text), encoding="utf-8")
    return path


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


@pytest.fixture
def root(tmp_path: Path) -> Path:
    write(tmp_path / "config/catalog.yaml", CATALOG_CONFIG)
    return tmp_path


def make_original(root: Path, category: str, text: str) -> Path:
    return write(
        root / "pre_commit_hooks" / category / "originals" / ".pre-commit-hooks.yaml", text
    )


def _flow(value) -> str:
    if isinstance(value, (list, tuple)):
        return "[" + ", ".join(json.dumps(str(item)) for item in value) + "]"
    return str(value)


def make_mirror(
    root: Path,
    category: str,
    org: str,
    repo: str,
    text: str,
    *,
    license: str = "MIT",
    ref: str = "v1.0.0",
    pins: dict | None = None,
    drop: list[dict] | None = None,
    overrides: dict | None = None,
) -> Path:
    directory = root / "pre_commit_hooks" / category / org / repo
    hooks = write(directory / ".pre-commit-hooks.yaml", text)
    licence = write(directory / "LICENSE", "MIT License\n")
    lines = [
        f"upstream: https://github.com/{org}/{repo}",
        f"ref: {ref}",
        "commit: null",
        "synced: 2026-01-01",
        f"license: {license}",
        "files:",
        f"  .pre-commit-hooks.yaml: {sha256(hooks)}",
        f"  LICENSE: {sha256(licence)}",
        "pins: {}" if not pins else "pins:",
        *[f"  {hook_id}: {_flow(value)}" for hook_id, value in (pins or {}).items()],
        "drop: []" if not drop else "drop:",
        *[
            line
            for entry in drop or []
            for line in (
                f"  - id: {entry['id']}",
                *([f"    reason: {entry['reason']}"] if entry.get("reason") else []),
            )
        ],
        "overrides: {}" if not overrides else "overrides:",
        *[
            line
            for hook_id, values in (overrides or {}).items()
            for line in (f"  {hook_id}:", *[f"    {key}: {value}" for key, value in values.items()])
        ],
    ]
    write(directory / "sync.yaml", "\n".join(lines) + "\n")
    return hooks
