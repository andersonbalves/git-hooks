"""Run the repository's own command from a git hook (tests, coverage, build).

Usage:
    harness-run [--cwd DIR] [--require-clean-tree] [--timeout SECONDS]
                [--env KEY=VALUE]... -- <command> [argument...]
    harness-run --files-as=TEMPLATE ... -- <command> [argument...] -- [file...]

pre-commit starts hooks from the repository root without a terminal. This
wrapper only makes the command behave like a build step: it runs in the given
directory (``--cwd``, for sub-projects of a monorepo), never reads stdin, is
killed together with its children on timeout, and its exit code is the hook
result. The command itself, including any coverage threshold, is chosen by the
repository so that the native tool of each stack stays in charge.

Build tools take the changed files in one argument instead of many. With
``--files-as``, the names after the last ``--`` become that argument.
"""

from __future__ import annotations

import argparse
import os
import re
import shutil
import signal
import subprocess
import sys
from pathlib import Path

TIMEOUT_EXIT_CODE = 124


def build_env(overrides: list[str]) -> dict[str, str]:
    """The current environment, minus forced colors, plus the given overrides."""
    env = dict(os.environ)
    # Tools forced to color print ANSI noise inside hook output.
    env.pop("FORCE_COLOR", None)
    for item in overrides:
        key, separator, value = item.partition("=")
        if not separator or not key:
            raise ValueError(f"--env expects KEY=VALUE, got {item!r}")
        if value:
            env[key] = value
        else:  # `KEY=` unsets
            env.pop(key, None)
    return env


def files_argument(template: str, files: list[str]) -> str:
    """The template with the absolute paths, or patterns matching them, in it."""
    paths = [os.path.abspath(file) for file in files]
    if "{regex}" in template:
        # A comma would split the pattern in two.
        patterns = [re.escape(path).replace(",", r"\x2c") for path in paths]
        return template.replace("{regex}", ",".join(patterns))
    if "{}" not in template:
        raise ValueError(f"--files-as expects {{}} or {{regex}} in {template!r}")
    for path in paths:
        if "," in path:
            raise ValueError(f"--files-as cannot pass a name with a comma: {path}")
    return template.replace("{}", ",".join(paths))


def has_unstaged_changes() -> bool:
    """True when tracked files differ between the working tree and the index."""
    result = subprocess.run(
        ("git", "diff", "--quiet", "--no-ext-diff"),
        stdin=subprocess.DEVNULL,
        capture_output=True,
    )
    return result.returncode != 0


def host_command(command: list[str]) -> list[str]:
    """Make batch shims (npm.cmd, mvnw.cmd, gradlew.bat) runnable on Windows."""
    if os.name != "nt":
        return command
    found = shutil.which(command[0])
    if found and found.lower().endswith((".cmd", ".bat")):
        return [os.environ.get("COMSPEC", "cmd.exe"), "/d", "/c", *command]
    return command


def kill_tree(process: subprocess.Popen) -> None:
    """Kill the process and everything it spawned."""
    try:
        if os.name == "nt":
            subprocess.run(
                ("taskkill", "/F", "/T", "/PID", str(process.pid)),
                capture_output=True,
                check=False,
            )
        else:
            os.killpg(process.pid, signal.SIGKILL)  # the child leads its own group
    except OSError:
        process.kill()


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        prog="harness-run",
        description="Run a command of the repository as a git hook and propagate its exit code.",
    )
    parser.add_argument(
        "--cwd",
        default=".",
        help="directory to run the command in, relative to the repository root",
    )
    parser.add_argument(
        "--require-clean-tree",
        action="store_true",
        help=(
            "fail when tracked files have unstaged changes, so that the command "
            "runs against what is being committed or pushed"
        ),
    )
    parser.add_argument(
        "--timeout",
        type=float,
        metavar="SECONDS",
        help="fail when the command takes longer than this",
    )
    parser.add_argument(
        "--env",
        action="append",
        default=[],
        metavar="KEY=VALUE",
        help="environment variable for the command; `KEY=` unsets it",
    )
    parser.add_argument(
        "--files-as",
        metavar="TEMPLATE",
        help=(
            "pass the names after the last `--` as one argument of the command, with "
            "`{}` as their absolute paths or `{regex}` as patterns, separated by commas"
        ),
    )
    parser.add_argument("command", nargs=argparse.REMAINDER, metavar="-- COMMAND")
    args = parser.parse_args(argv)

    command = args.command
    if command[:1] == ["--"]:
        command = command[1:]
    if args.files_as is not None:
        if "--" not in command:
            parser.error("--files-as needs a `--` between the command and the files")
        end = len(command) - 1 - command[::-1].index("--")
        command, files = command[:end], command[end + 1 :]
        if command and not files:
            return 0  # nothing changed: without names the tool would take every file
        try:
            command.append(files_argument(args.files_as, files))
        except ValueError as exc:
            parser.error(str(exc))
    if not command:
        parser.error("pass the command to run after `--`")
    try:
        env = build_env(args.env)
    except ValueError as exc:
        parser.error(str(exc))

    directory = Path(args.cwd)
    if not directory.is_dir():
        print(f"task-run: --cwd {args.cwd}: no such directory", file=sys.stderr)
        return 1
    if args.require_clean_tree and has_unstaged_changes():
        print(
            "task-run: tracked files have unstaged changes; commit or stash them "
            "so that the command runs against the right content",
            file=sys.stderr,
        )
        return 1

    print(f"[task-run] {args.cwd}: {' '.join(command)}", file=sys.stderr, flush=True)
    try:
        process = subprocess.Popen(
            host_command(command),
            cwd=directory,
            env=env,
            stdin=subprocess.DEVNULL,
            start_new_session=os.name != "nt",
        )
    except FileNotFoundError:
        print(f"task-run: command not found: {command[0]}", file=sys.stderr)
        return 1
    try:
        returncode = process.wait(timeout=args.timeout)
    except subprocess.TimeoutExpired:
        kill_tree(process)
        process.wait()
        print(
            f"task-run: timed out after {args.timeout:g}s: {' '.join(command)}",
            file=sys.stderr,
        )
        return TIMEOUT_EXIT_CODE
    if returncode < 0:  # terminated by a signal
        return 128 - returncode
    return returncode


if __name__ == "__main__":
    sys.exit(main())
