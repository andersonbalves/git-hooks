#!/usr/bin/env python3
"""Detect the stacks, project roots and runtimes of the current repository.

Usage: python3 detect_stack.py [--json]

Run from the repository root. Pure stdlib; no network. The output feeds the
hook-selection step of the pre-commit-harness skill.
"""

from __future__ import annotations

import argparse
import json
import shutil
import subprocess
import sys
from pathlib import Path

STACKS = [
    ("python", "pyproject.toml", ("pyproject.toml",)),
    ("python", "setup.py / setup.cfg", ("setup.py", "setup.cfg")),
    ("python", "requirements files", ("requirements.txt", "requirements-dev.txt")),
    ("node", "package.json", ("package.json",)),
    ("node", "tsconfig.json", ("tsconfig.json",)),
    ("go", "go.mod", ("go.mod",)),
    ("rust", "Cargo.toml", ("Cargo.toml",)),
    ("jvm", "pom.xml", ("pom.xml",)),
    ("jvm", "build.gradle(.kts)", ("build.gradle", "build.gradle.kts")),
    ("dotnet", "*.sln / *.csproj", ("*.sln",)),
    ("terraform", "*.tf files", ()),
    ("notebooks", "*.ipynb files", ()),
    ("sql", "*.sql files", ()),
]

RUNTIMES = [
    ("pre-commit", "pre-commit", ("--version",), "the tool itself"),
    ("python", "python3", ("--version",), ">= 3.11 for pre-commit 4.x"),
    ("node", "node", ("--version",), "needed by node hooks"),
    ("npm", "npm", ("--version",), "needed by node hooks"),
    ("go", "go", ("version",), "needed by golang hooks; else nodejs.org download"),
    ("cargo", "cargo", ("--version",), "needed by rust hooks; else rustup bootstrap"),
    ("docker", "docker", ("--version",), "needed by docker_image hooks"),
    ("coursier", "cs", ("--version",), "needed by coursier hooks"),
    ("terraform", "terraform", ("version",), "needed by terraform hooks"),
    ("tofu", "tofu", ("version",), "OpenTofu alternative"),
]


def markers(root: Path, patterns: tuple[str, ...]) -> list[str]:
    if not patterns:
        return []
    found = []
    for pattern in patterns:
        found.extend(str(p) for p in sorted(root.rglob(pattern))[:5])
    return found


def glob_counts(root: Path) -> dict[str, list[str]]:
    counts = {}
    for name, pattern in (
        ("terraform", "*.tf"),
        ("notebooks", "*.ipynb"),
        ("sql", "*.sql"),
        ("ci", ".github/workflows/*.yml"),
        ("dockerfile", "Dockerfile*"),
    ):
        found = [str(p) for p in sorted(root.rglob(pattern))[:5]]
        if found:
            counts[name] = found
    return counts


def runtime_version(command: tuple[str, ...]) -> str | None:
    try:
        result = subprocess.run(command, capture_output=True, text=True, timeout=15, check=False)
    except (OSError, subprocess.TimeoutExpired):
        return None
    if result.returncode == 0:
        return result.stdout.strip().splitlines()[0]
    return None


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--json", action="store_true", help="machine-readable output")
    args = parser.parse_args(argv)

    root = Path.cwd()
    stacks: dict[str, list[str]] = {}
    for stack, _, patterns in STACKS:
        found = markers(root, patterns)
        if found:
            stacks.setdefault(stack, []).extend(found)
    stacks.update(glob_counts(root))

    runtimes = {}
    for name, binary, probe, note in RUNTIMES:
        if shutil.which(binary):
            runtimes[name] = {"version": runtime_version(probe), "note": note}
        else:
            runtimes[name] = {"version": None, "note": note}

    missing = [name for name, info in runtimes.items() if info["version"] is None]

    if args.json:
        print(
            json.dumps(
                {"root": str(root), "stacks": stacks, "runtimes": runtimes},
                indent=2,
            )
        )
        return 0

    print(f"# Stack detection: {root}\n")
    print("## Stacks detected\n")
    if stacks:
        for stack, found in sorted(stacks.items()):
            extra = f" ({len(found)} first matches)" if len(found) > 1 else ""
            print(f"- **{stack}**: {', '.join(f'`{f}`' for f in found[:2])}{extra}")
    else:
        print("- none — configuration-only repository?")
    print("\n## Runtimes\n")
    for name, info in runtimes.items():
        status = f"`{info['version']}`" if info["version"] else "MISSING"
        print(f"- **{name}**: {status} — {info['note']}")
    if missing:
        print(
            "\n⚠ Enable only hooks whose runtimes exist here; a missing runtime "
            "makes pre-commit download a toolchain from the internet (see "
            "references/runtimes.md)."
        )
    jvm_dotnet = [s for s in ("jvm", "dotnet") if s in stacks]
    if jvm_dotnet:
        print(
            f"\n⚠ {', '.join(jvm_dotnet)} detected: the catalog has no hooks for "
            "them in this wave — see docs/BACKLOG.md of the hooks repository."
        )
    return 0


if __name__ == "__main__":
    sys.exit(main())
