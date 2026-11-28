"""Prevent a push from updating a protected branch.

The push counterpart of pre-commit's `no-commit-to-branch
<https://github.com/pre-commit/pre-commit-hooks>`_, with the same options and
defaults, so a repository protects the same branches for commits and pushes.
pre-commit exports the destination of a push as environment variables, so the
hook only has to look at ``PRE_COMMIT_REMOTE_BRANCH``. Outside a push the hook
does nothing.
"""

from __future__ import annotations

import argparse
import os
import re
import sys

REMOTE_BRANCH = "PRE_COMMIT_REMOTE_BRANCH"


def pushed_branch(environ: dict[str, str]) -> str | None:
    """The branch a push updates, or ``None`` when not running inside a push."""
    ref = environ.get(REMOTE_BRANCH, "")
    if ref.startswith("refs/heads/"):
        return ref.removeprefix("refs/heads/")
    return None


def is_protected(branch: str, protected: frozenset[str], patterns: frozenset[str]) -> bool:
    return branch in protected or any(re.match(pattern, branch) for pattern in patterns)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        prog="harness-no-push-to-branch",
        description="Prevent a push from updating a protected branch.",
    )
    parser.add_argument(
        "-b",
        "--branch",
        action="append",
        help="branch to protect from pushes, may be specified multiple times",
    )
    parser.add_argument(
        "-p",
        "--pattern",
        action="append",
        help="regex pattern of branch names to protect, may be specified multiple times",
    )
    args = parser.parse_args(argv)

    branch = pushed_branch(dict(os.environ))
    if branch is None:
        print("no-push-to-branch: not running inside a push, nothing to check")
        return 0
    protected = frozenset(args.branch or ("master", "main"))
    patterns = frozenset(args.pattern or ())
    if is_protected(branch, protected, patterns):
        print(
            f"no-push-to-branch: you are pushing to `{branch}`, which this repository protects",
            file=sys.stderr,
        )
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
