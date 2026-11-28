"""Enforce a minimum coverage on changed lines, for the commits being pushed.

Usage:
    harness-diff-coverage [--compare-branch REF] [diff-cover arguments...]

Everything except ``--compare-branch`` is passed to `diff-cover
<https://github.com/Bachmann1234/diff-cover>`_ unchanged, for example::

    diff-coverage:
      args: [coverage.xml, --fail-under=80]

Inside a push, pre-commit exports the range being pushed and this wrapper
hands diff-cover the exact diff of that range through a temporary ``--diff
file``, so that uncommitted local edits never influence the result. Anywhere
else (a commit, a manual run) diff-cover keeps its own behaviour and compares
against ``--compare-branch`` (default ``origin/main``), which also covers staged
and unstaged changes.

diff-cover reads Cobertura, JaCoCo, Clover and LCOV reports; Go cover profiles
are not supported (use `go-test-coverage` instead).
"""

from __future__ import annotations

import argparse
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ZERO_SHA = "0" * 40


def pushed_range(environ: dict[str, str]) -> tuple[str, str] | None:
    """``(from, to)`` of the commits a push sends, when pre-commit exported it.

    A push whose history contains the repository's root commit (the first
    push ever) carries no range: pre-commit switches to checking all files
    and exports no refs.
    """
    from_ref = environ.get("PRE_COMMIT_FROM_REF", "")
    to_ref = environ.get("PRE_COMMIT_TO_REF", "")
    if not from_ref or not to_ref:
        return None
    if ZERO_SHA in (from_ref, to_ref):  # branch creation or deletion
        return None
    for ref in (from_ref, to_ref):
        exists = subprocess.run(
            ("git", "cat-file", "-e", f"{ref}^{{commit}}"),
            capture_output=True,
            stdin=subprocess.DEVNULL,
        )
        if exists.returncode != 0:
            return None
    return from_ref, to_ref


def write_diff(from_ref: str, to_ref: str, path: Path) -> None:
    """The exact ``git diff`` diff-cover would run for ``from_ref...to_ref``."""
    with path.open("wb") as output:
        result = subprocess.run(
            (
                "git",
                "-c",
                "diff.mnemonicprefix=no",
                "-c",
                "diff.noprefix=no",
                "diff",
                "--no-color",
                "--no-ext-diff",
                "-U0",
                f"{from_ref}..{to_ref}",
            ),
            stdout=output,
            stdin=subprocess.DEVNULL,
            check=False,
        )
    if result.returncode != 0:
        raise RuntimeError(f"git diff {from_ref}..{to_ref} failed")


def diff_cover_command() -> list[str]:
    executable = shutil.which("diff-cover")
    if executable:
        return [executable]
    # Same environment, different platform: call the entry point directly.
    return [
        sys.executable,
        "-c",
        "from diff_cover.diff_cover_tool import main; raise SystemExit(main())",
    ]


def compare_branch_exists(branch: str) -> bool:
    """Whether the local repository knows the compare branch."""
    result = subprocess.run(
        ("git", "rev-parse", "--verify", "--quiet", f"{branch}^{{commit}}"),
        capture_output=True,
        stdin=subprocess.DEVNULL,
        check=False,
    )
    return result.returncode == 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        prog="harness-diff-coverage",
        description="diff-cover for the commits being pushed, or against a branch.",
    )
    parser.add_argument(
        "--compare-branch",
        metavar="REF",
        help="branch to compare with when not inside a push (default: origin/main)",
    )
    args, forwarded = parser.parse_known_args(argv)
    forwarded = [item for item in forwarded if item != "--"]

    diff_file: Path | None = None
    pushed = pushed_range(dict(os.environ))
    if pushed:
        handle, name = tempfile.mkstemp(prefix="harness-diff-", suffix=".patch")
        os.close(handle)
        diff_file = Path(name)
        try:
            write_diff(*pushed, diff_file)
        except RuntimeError as exc:
            diff_file.unlink(missing_ok=True)
            print(f"diff-coverage: {exc}", file=sys.stderr)
            return 1
        print(
            f"[diff-coverage] checking lines changed by {pushed[0][:12]}..{pushed[1][:12]}",
            file=sys.stderr,
        )
        extra = [f"--diff-file={diff_file}"]
    else:
        compare = args.compare_branch or "origin/main"
        if not compare_branch_exists(compare):
            # The first push of a repository (or an unpushed clone): there is no
            # upstream branch to compare with yet. diff-cover would abort with a
            # traceback; a missing baseline is not a coverage failure.
            print(
                f"diff-coverage: `{compare}` does not exist locally; skipping "
                "(nothing to compare with yet)",
                file=sys.stderr,
            )
            return 0
        extra = [f"--compare-branch={compare}"]

    command = [*diff_cover_command(), *forwarded, *extra]
    print(f"[diff-coverage] {' '.join(command)}", file=sys.stderr, flush=True)
    try:
        return subprocess.run(command, stdin=subprocess.DEVNULL, check=False).returncode
    finally:
        if diff_file is not None:
            diff_file.unlink(missing_ok=True)


if __name__ == "__main__":
    sys.exit(main())
