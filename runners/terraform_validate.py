"""Validate the Terraform/OpenTofu modules whose files changed.

Usage:
    harness-terraform-validate [--tool BINARY] [FILE...]

pre-commit passes the changed files; for every directory that owns one of them
this runs ``<tool> validate``. When that fails only because providers or
modules are not installed yet, it runs ``<tool> init -backend=false`` and
validates again, so the first run after a clone works. It is a portable
counterpart of the ``terraform_validate`` hook of
antonbabenko/pre-commit-terraform, whose logic lives in bash.
"""

from __future__ import annotations

import argparse
import os
import shutil
import subprocess
import sys
from pathlib import Path


def module_directories(filenames: list[str]) -> list[Path]:
    directories = []
    for filename in sorted(filenames):
        path = Path(filename)
        if path.is_file() and path.parent not in directories:
            directories.append(path.parent)
    return directories


def run(tool: str, arguments: list[str], directory: Path, env: dict[str, str]):
    return subprocess.run(
        [tool, *arguments],
        cwd=directory,
        env=env,
        capture_output=True,
        text=True,
        stdin=subprocess.DEVNULL,
        check=False,
    )


def validate(tool: str, directory: Path, env: dict[str, str]) -> int:
    quiet = run(tool, ["validate", "-no-color"], directory, env)
    if quiet.returncode == 0:
        return 0
    # Providers and modules missing: install them without touching the backend.
    run(
        tool,
        ["init", "-backend=false", "-input=false", "-no-color", "-upgrade=false"],
        directory,
        env,
    )
    result = run(tool, ["validate", "-no-color"], directory, env)
    if result.returncode != 0:
        print(f"terraform-validate: {directory}: validation failed", file=sys.stderr)
        output = (result.stdout + result.stderr).strip()
        if output:
            print(output, file=sys.stderr)
    return result.returncode


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        prog="harness-terraform-validate",
        description="Validate the Terraform/OpenTofu modules whose files changed.",
    )
    parser.add_argument(
        "--tool",
        default="terraform",
        help="binary to run (default: terraform; use tofu for OpenTofu)",
    )
    parser.add_argument("filenames", nargs="*")
    args = parser.parse_args(argv)

    directories = module_directories(args.filenames)
    if not directories:
        return 0
    if shutil.which(args.tool) is None:
        print(f"terraform-validate: `{args.tool}` is not installed", file=sys.stderr)
        return 1
    env = dict(os.environ)
    # Providers used to refuse `validate` without a default region.
    env.setdefault("AWS_DEFAULT_REGION", "us-east-1")
    status = 0
    for directory in directories:
        print(f"[terraform-validate] {directory}", file=sys.stderr, flush=True)
        status = validate(args.tool, directory, env) or status
    return status


if __name__ == "__main__":
    sys.exit(main())
