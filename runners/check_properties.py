"""Validate Java ``.properties`` files.

The properties counterpart of pre-commit's `check-yaml` and `check-json`: the
hooks of general hygiene already cover whitespace and encoding, this one finds
what only a parser sees. A file follows the rules of ``java.util.Properties``
(whitespace, comments, ``=``/``:``/whitespace separators, backslash escapes,
continuation lines) when:

* every ``\\uXXXX`` escape has four hexadecimal digits, and
* no key is declared twice.
"""

from __future__ import annotations

import sys
from pathlib import Path

WHITESPACE = " \t\f"
SEPARATORS = "=:"
COMMENT_MARKERS = "#!"
ESCAPES = {"t": "\t", "n": "\n", "r": "\r", "f": "\f"}
HEX_DIGITS = frozenset("0123456789abcdefABCDEF")


class PropertiesError(ValueError):
    """Why a logical line is not valid for ``java.util.Properties``."""


def trailing_backslashes(text: str) -> int:
    count = 0
    for char in reversed(text):
        if char != "\\":
            break
        count += 1
    return count


def logical_lines(text: str) -> list[tuple[int, str]]:
    """``(first line number, logical line)`` of every property declaration."""
    lines: list[tuple[int, str]] = []
    pending: str | None = None  # a declaration waiting for its continuation lines
    start = 0
    for lineno, raw in enumerate(text.splitlines(), start=1):
        if pending is None:
            stripped = raw.lstrip(WHITESPACE)
            if not stripped or stripped[0] in COMMENT_MARKERS:
                continue  # blank or comment lines are never continued
            start, pending = lineno, stripped
        else:
            pending += raw.lstrip(WHITESPACE)  # the continuation drops the indent
        if trailing_backslashes(pending) % 2 == 1:
            pending = pending[:-1]  # an odd trailing backslash joins the next line
        else:
            lines.append((start, pending))
            pending = None
    if pending is not None:  # the file ends in the middle of a continuation
        lines.append((start, pending))
    return lines


def unescape(text: str) -> str:
    out = []
    index = 0
    while index < len(text):
        char = text[index]
        if char != "\\":
            out.append(char)
            index += 1
            continue
        if index + 1 >= len(text):
            raise PropertiesError("line ends with a lone backslash")
        following = text[index + 1]
        if following == "u":
            digits = text[index + 2 : index + 6]
            if len(digits) != 4 or not set(digits) <= HEX_DIGITS:
                raise PropertiesError("malformed \\uxxxx escape")
            out.append(chr(int(digits, 16)))
            index += 6
        else:
            out.append(ESCAPES.get(following, following))
            index += 2
    return "".join(out)


def split_property(line: str) -> tuple[str, str]:
    """``(key, value)`` of one logical line, both unescaped."""
    index = 0
    while index < len(line) and line[index] in WHITESPACE:
        index += 1
    key_end = value_start = len(line)
    scan = index
    while scan < len(line):
        char = line[scan]
        if char == "\\":  # an escaped character never ends the key
            scan += 2
            continue
        if char in SEPARATORS:
            key_end, value_start = scan, scan + 1
            break
        if char in WHITESPACE:
            after = scan
            while after < len(line) and line[after] in WHITESPACE:
                after += 1
            key_end = scan
            value_start = after  # `key value`: the value follows the whitespace
            if after < len(line) and line[after] in SEPARATORS:
                value_start = after + 1
            break
        scan += 1
    key = unescape(line[index:key_end])
    value = unescape(line[value_start:].lstrip(WHITESPACE))
    return key, value


def check(text: str) -> list[tuple[int, str]]:
    """``(line number, problem)`` for every problem found in a file."""
    problems: list[tuple[int, str]] = []
    declared: dict[str, int] = {}
    for lineno, line in logical_lines(text):
        try:
            key, _ = split_property(line)
        except PropertiesError as exc:
            problems.append((lineno, str(exc)))
            continue
        if key in declared:
            problems.append(
                (lineno, f"duplicate key `{key}` (first declared on line {declared[key]})")
            )
        else:
            declared[key] = lineno
    return problems


def main(argv: list[str] | None = None) -> int:
    filenames = sys.argv[1:] if argv is None else argv
    status = 0
    for filename in filenames:
        # java.util.Properties reads streams as ISO-8859-1: every byte is a
        # character, so decoding can never fail whatever the real encoding.
        text = Path(filename).read_bytes().decode("latin-1")
        for lineno, problem in check(text):
            print(f"{filename}:{lineno}: {problem}")
            status = 1
    return status


if __name__ == "__main__":
    sys.exit(main())
