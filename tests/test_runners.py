"""Tests for the hook runners: task-run, diff-coverage, check-properties,
no-push-to-branch and terraform-validate."""

from __future__ import annotations

import json
import os
import re
import subprocess
import sys
from pathlib import Path

import pytest

from runners import check_properties, diff_coverage, no_push_to_branch, run, terraform_validate

PYTHON = [sys.executable, "-c"]

# --------------------------------------------------------------------------- task-run


def test_run_propagates_the_exit_code() -> None:
    assert run.main([*PYTHON, "raise SystemExit(3)"]) == 3
    assert run.main([*PYTHON, "pass"]) == 0


def test_run_separates_the_command_with_double_dash() -> None:
    argv = ["--cwd", ".", "--", *PYTHON, "import sys; raise SystemExit(len(sys.argv))"]

    assert run.main(argv) == 1  # python -c <script>: no extra argument reaches it


def test_run_executes_in_the_given_directory(tmp_path: Path, capfd: pytest.CaptureFixture) -> None:
    (tmp_path / "sub").mkdir()

    code = run.main(
        ["--cwd", str(tmp_path / "sub"), "--", *PYTHON, "import os; print(os.getcwd())"]
    )

    assert code == 0
    assert capfd.readouterr().out.strip() == str(tmp_path / "sub")


def test_run_rejects_a_missing_directory() -> None:
    assert run.main(["--cwd", "does-not-exist", "--", "true"]) == 1


def test_run_reports_a_command_that_does_not_exist(capsys: pytest.CaptureFixture) -> None:
    assert run.main(["--", "harness-run-no-such-binary"]) == 1
    assert "command not found: harness-run-no-such-binary" in capsys.readouterr().err


def test_run_never_reads_stdin(tmp_path: Path) -> None:
    marker = tmp_path / "read"
    script = f"import sys; open({str(marker)!r}, 'w').write(repr(sys.stdin.read()))"

    assert run.main([*PYTHON, script]) == 0
    assert marker.read_text() == "''"


def test_run_env_overrides_and_unsets(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setenv("HARNESS_RUN_EXAMPLE", "inherited")
    monkeypatch.setenv("HARNESS_RUN_GONE", "inherited")
    monkeypatch.setenv("FORCE_COLOR", "3")

    env = run.build_env(["HARNESS_RUN_EXAMPLE=changed", "HARNESS_RUN_GONE=", "HARNESS_RUN_NEW=1"])

    assert env["HARNESS_RUN_EXAMPLE"] == "changed"
    assert "HARNESS_RUN_GONE" not in env
    assert env["HARNESS_RUN_NEW"] == "1"
    assert "FORCE_COLOR" not in env


def test_run_env_rejects_malformed_overrides() -> None:
    with pytest.raises(ValueError, match="KEY=VALUE"):
        run.build_env(["NOEQUALS"])


SHOW_ARGUMENTS = "import json, sys; print(json.dumps(sys.argv[1:]))"


def files_as(template: str, *files: str) -> list[str]:
    return [f"--files-as={template}", "--", *PYTHON, SHOW_ARGUMENTS, "apply", "--", *files]


def test_run_passes_the_files_in_one_argument(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capfd: pytest.CaptureFixture
) -> None:
    monkeypatch.chdir(tmp_path)

    assert run.main(files_as("-Pfiles={}", "src/A b.java", "B$C.java")) == 0

    expected = f"-Pfiles={tmp_path}/src/A b.java,{tmp_path}/B$C.java"
    assert json.loads(capfd.readouterr().out) == ["apply", expected.replace("/", os.sep)]


def test_run_passes_the_files_as_patterns(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capfd: pytest.CaptureFixture
) -> None:
    monkeypatch.chdir(tmp_path)

    assert run.main(files_as("-Dfiles={regex}", "A+(b).java", "x,y.java")) == 0

    argument = json.loads(capfd.readouterr().out)[1]
    first, second = argument.removeprefix("-Dfiles=").split(",")
    assert re.fullmatch(first, str(tmp_path / "A+(b).java"))
    assert not re.fullmatch(first, str(tmp_path / "AA(b)xjava"))
    assert re.fullmatch(second, str(tmp_path / "x,y.java"))


def test_run_escapes_windows_paths(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(run.os.path, "abspath", lambda name: "C:\\repo\\" + name)

    assert run.files_argument("{}", ["A.java"]) == "C:\\repo\\A.java"
    assert run.files_argument("{regex}", ["A.java"]) == r"C:\\repo\\A\.java"


def test_run_does_nothing_without_files() -> None:
    assert run.main(["--files-as", "{}", "--", "harness-run-no-such-binary", "--"]) == 0


@pytest.mark.parametrize(
    "argv",
    [
        files_as("no-placeholder", "A.java"),
        files_as("{}", "x,y.java"),
        ["--files-as", "{}", "--", "true"],
    ],
)
def test_run_rejects_files_it_cannot_pass(argv: list[str]) -> None:
    with pytest.raises(SystemExit) as error:
        run.main(argv)
    assert error.value.code == 2


def test_run_kills_a_command_that_times_out(capsys: pytest.CaptureFixture) -> None:
    code = run.main(["--timeout", "0.3", "--", *PYTHON, "import time; time.sleep(30)"])

    assert code == run.TIMEOUT_EXIT_CODE
    assert "timed out after 0.3s" in capsys.readouterr().err


def test_run_require_clean_tree(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    repo = tmp_path / "repo"
    repo.mkdir()
    subprocess.run(("git", "init", "-q", str(repo)), check=True)
    subprocess.run(
        (
            "git",
            "-C",
            str(repo),
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "init",
        ),
        check=True,
    )
    monkeypatch.chdir(repo)
    argv = ["--require-clean-tree", "--cwd", ".", "--", *PYTHON, "pass"]

    assert run.main(argv) == 0  # clean tree

    tracked = repo / "tracked.txt"
    tracked.write_text("changed\n")
    subprocess.run(("git", "-C", str(repo), "add", "tracked.txt"), check=True)
    assert run.main(argv) == 0  # staged changes are what is being committed

    tracked.write_text("changed again\n")
    assert run.main(argv) == 1  # unstaged edit on top of the staged content


def test_run_maps_a_signal_to_a_shell_style_exit_code() -> None:
    code = run.main([*PYTHON, "import os, signal; os.kill(os.getpid(), signal.SIGTERM)"])

    assert code == 143


# --------------------------------------------------------------------------- diff-coverage


def _git(repo: Path, *args: str) -> str:
    result = subprocess.run(
        ("git", "-C", str(repo), "-c", "user.name=t", "-c", "user.email=t@t", *args),
        capture_output=True,
        text=True,
        check=True,
    )
    return result.stdout.strip()


def _repo_with_a_change(tmp_path: Path) -> tuple[str, str]:
    """A repository with two commits; returns the SHAs of base and head."""
    subprocess.run(("git", "init", "-q", str(tmp_path)), check=True)
    (tmp_path / "a.py").write_text("x = 1\n")
    _git(tmp_path, "add", ".")
    _git(tmp_path, "commit", "-q", "-m", "base")
    (tmp_path / "a.py").write_text("x = 2\n")
    _git(tmp_path, "add", ".")
    _git(tmp_path, "commit", "-q", "-m", "change")
    return _git(tmp_path, "rev-parse", "HEAD~1"), _git(tmp_path, "rev-parse", "HEAD")


@pytest.fixture
def fake_diff_cover(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> Path:
    """A stand-in for diff-cover: records its arguments and the diff file, exits 7."""
    record = tmp_path / "diff-cover.json"
    script = (
        "import json, pathlib, sys\n"
        "args = sys.argv[1:]\n"
        "diffs = [pathlib.Path(a.split('=', 1)[1]).read_text()\n"
        "         for a in args if a.startswith('--diff-file=')]\n"
        f"pathlib.Path({str(record)!r}).write_text(json.dumps([args, diffs]))\n"
        "raise SystemExit(7)\n"
    )
    monkeypatch.setattr(diff_coverage, "diff_cover_command", lambda: [sys.executable, "-c", script])
    return record


def _clear_push_env(monkeypatch: pytest.MonkeyPatch) -> None:
    for key in ("PRE_COMMIT_FROM_REF", "PRE_COMMIT_TO_REF"):
        monkeypatch.delenv(key, raising=False)


def test_diff_coverage_skips_when_no_compare_branch_exists(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    fake_diff_cover: Path,
    capsys: pytest.CaptureFixture,
) -> None:
    """First-ever push: no range, no origin/main — not a coverage failure."""
    repo = tmp_path / "repo"
    repo.mkdir()
    subprocess.run(("git", "init", "-q", str(repo)), check=True)
    monkeypatch.chdir(repo)
    _clear_push_env(monkeypatch)

    assert diff_coverage.main(["coverage.xml"]) == 0
    assert not fake_diff_cover.exists()  # diff-cover never ran
    assert "does not exist locally; skipping" in capsys.readouterr().err

    # once a compare branch exists, diff-cover runs again
    (repo / "a.py").write_text("x = 1\n")
    _git(repo, "add", ".")
    _git(repo, "commit", "-q", "-m", "base")
    _git(repo, "branch", "origin/main", "HEAD")  # pretend it was fetched

    assert diff_coverage.main(["coverage.xml"]) == 7
    forwarded, _ = json.loads(fake_diff_cover.read_text())
    assert forwarded == ["coverage.xml", "--compare-branch=origin/main"]


def test_diff_coverage_checks_exactly_the_range_being_pushed(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, fake_diff_cover: Path
) -> None:
    repo = tmp_path / "repo"
    repo.mkdir()
    base, head = _repo_with_a_change(repo)
    monkeypatch.chdir(repo)
    monkeypatch.setenv("PRE_COMMIT_FROM_REF", base)
    monkeypatch.setenv("PRE_COMMIT_TO_REF", head)
    (repo / "a.py").write_text("x = 3\n")  # a local edit that is not part of the push

    code = diff_coverage.main(["coverage.xml", "--fail-under=80"])

    assert code == 7  # the exit code of diff-cover is the hook result
    forwarded, diffs = json.loads(fake_diff_cover.read_text())
    diff_file = Path(forwarded[-1].removeprefix("--diff-file="))
    assert forwarded[:-1] == ["coverage.xml", "--fail-under=80"]
    assert not diff_file.exists()  # the temporary file is removed afterwards
    assert "-x = 1" in diffs[0] and "+x = 2" in diffs[0]
    assert "x = 3" not in diffs[0]


def test_diff_coverage_in_a_project_names_files_from_the_root(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, fake_diff_cover: Path
) -> None:
    """In a monorepo it runs in `api/`; diff-cover needs root paths to leave `web/` out."""
    repo = tmp_path / "repo"
    repo.mkdir()
    base, _ = _repo_with_a_change(repo)
    for name in ("api", "web"):
        (repo / name).mkdir()
        (repo / name / "m.py").write_text("x = 1\n")
    _git(repo, "add", ".")
    _git(repo, "commit", "-q", "-m", "projects")
    monkeypatch.chdir(repo / "api")
    monkeypatch.setenv("PRE_COMMIT_FROM_REF", base)
    monkeypatch.setenv("PRE_COMMIT_TO_REF", _git(repo, "rev-parse", "HEAD"))

    assert diff_coverage.main(["coverage.xml"]) == 7
    _, diffs = json.loads(fake_diff_cover.read_text())
    assert "+++ b/api/m.py" in diffs[0] and "+++ b/web/m.py" in diffs[0]


def test_diff_coverage_compares_with_a_branch_outside_a_push(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, fake_diff_cover: Path
) -> None:
    _repo_with_a_change(tmp_path)
    _git(tmp_path, "branch", "origin/main", "HEAD")
    monkeypatch.chdir(tmp_path)
    _clear_push_env(monkeypatch)

    assert diff_coverage.main(["coverage.xml"]) == 7
    assert json.loads(fake_diff_cover.read_text())[0] == [
        "coverage.xml",
        "--compare-branch=origin/main",
    ]

    _git(tmp_path, "branch", "develop", "HEAD")  # compare branch exists
    assert diff_coverage.main(["--compare-branch", "develop", "coverage.xml"]) == 7
    recorded = json.loads(fake_diff_cover.read_text())[0]
    assert recorded == ["coverage.xml", "--compare-branch=develop"]


def test_diff_coverage_drops_the_double_dash(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, fake_diff_cover: Path
) -> None:
    _repo_with_a_change(tmp_path)
    _git(tmp_path, "branch", "origin/main", "HEAD")
    monkeypatch.chdir(tmp_path)
    _clear_push_env(monkeypatch)

    assert diff_coverage.main(["coverage.xml", "--", "--fail-under=80"]) == 7
    assert json.loads(fake_diff_cover.read_text())[0] == [
        "coverage.xml",
        "--fail-under=80",
        "--compare-branch=origin/main",
    ]


def test_pushed_range_tolerates_odd_environments(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    repo = tmp_path / "repo"
    repo.mkdir()
    base, head = _repo_with_a_change(repo)
    monkeypatch.chdir(repo)
    from_ref, to_ref = "PRE_COMMIT_FROM_REF", "PRE_COMMIT_TO_REF"

    assert diff_coverage.pushed_range({}) is None
    assert diff_coverage.pushed_range({from_ref: head}) is None
    assert diff_coverage.pushed_range({from_ref: "0" * 40, to_ref: head}) is None
    assert diff_coverage.pushed_range({from_ref: base, to_ref: "0" * 40}) is None
    assert diff_coverage.pushed_range({from_ref: "no-such-ref", to_ref: head}) is None
    assert diff_coverage.pushed_range({from_ref: base, to_ref: head}) == (base, head)


# --------------------------------------------------------------------------- check-properties


def test_properties_file_without_problems() -> None:
    text = (
        "# comment\n"
        "! another comment\n"
        "\n"
        "server.port = 8080\n"
        "greeting: Hello\n"
        "path    C\\:\\\\temp\n"
        "unicode = \\u00e9\\u00e8\n"
        "long = one \\\n"
        "    two \\\\\n"
        "    three\n"
        "empty\n"
    )

    assert check_properties.check(text) == []


@pytest.mark.parametrize(
    ("text", "fragment"),
    [
        ("a = 1\nb = 2\na = 3\n", "duplicate key `a`"),
        ("a.b = 1\na.c = 2\n", ""),  # different keys are fine
        ("key = \\u12\n", "malformed"),
        ("key = \\uZZZZ\n", "malformed"),
        ("key\\u0041 = 1\nkeyA = 2\n", "duplicate key `keyA`"),  # compared after unescaping
        ("first = 1\n\\\n  # not a comment, it continues the value\n", ""),
    ],
)
def test_properties_problems(text: str, fragment: str) -> None:
    problems = check_properties.check(text)

    if fragment:
        assert len(problems) == 1
        assert fragment in problems[0][1]
    else:
        assert problems == []


@pytest.mark.parametrize(
    ("line", "expected"),
    [
        # the examples of the java.util.Properties documentation
        ("buttery = salty", ("buttery", "salty")),
        ("hello there", ("hello", "there")),
        ("hello there", ("hello", "there")),
        ("fruit.apple, fruit.plum : \\u00e9", ("fruit.apple,", "fruit.plum : é")),
        ("fruit.pear : \\u00e9", ("fruit.pear", "é")),
        ("cheese\\: = decayed", ("cheese:", "decayed")),
        ("tomatoes", ("tomatoes", "")),
        # separator and escape handling
        ("a=b=c", ("a", "b=c")),
        ("a : b", ("a", "b")),
        ("a   b", ("a", "b")),
        ("key\\ value=1", ("key value", "1")),
        ("a\\tb = c\\td", ("a\tb", "c\td")),
        ("path = C:\\\\temp", ("path", "C:\\temp")),
    ],
)
def test_split_property(line: str, expected: tuple[str, str]) -> None:
    assert check_properties.split_property(line) == expected


def test_properties_reports_the_first_line_of_a_continuation() -> None:
    problems = check_properties.check("key = 1\nkey = \\\n    2\n")

    assert problems[0][0] == 2


def test_properties_main_prints_file_and_line(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture
) -> None:
    good = tmp_path / "good.properties"
    good.write_text("a = 1\n")
    bad = tmp_path / "bad.properties"
    bad.write_bytes("a = 1\na = 2\n".encode("latin-1"))
    monkeypatch.chdir(tmp_path)

    assert check_properties.main(["good.properties", "bad.properties"]) == 1
    assert (
        capsys.readouterr().out
        == "bad.properties:2: duplicate key `a` (first declared on line 1)\n"
    )


# --------------------------------------------------------------------------- no-push-to-branch


@pytest.mark.parametrize(
    ("environ", "argv", "blocked"),
    [
        ({}, [], False),
        ({"PRE_COMMIT_REMOTE_BRANCH": "refs/heads/main"}, [], True),
        ({"PRE_COMMIT_REMOTE_BRANCH": "refs/heads/master"}, [], True),
        ({"PRE_COMMIT_REMOTE_BRANCH": "refs/heads/feature/x"}, [], False),
        ({"PRE_COMMIT_REMOTE_BRANCH": "refs/heads/develop"}, ["-b", "develop"], True),
        ({"PRE_COMMIT_REMOTE_BRANCH": "refs/heads/release/1.0"}, ["-p", "^release/"], True),
        ({"PRE_COMMIT_REMOTE_BRANCH": "refs/heads/main"}, ["-b", "other"], False),
        ({"PRE_COMMIT_LOCAL_BRANCH": "refs/heads/main"}, [], False),  # not the destination
    ],
)
def test_no_push_to_branch(
    environ: dict[str, str], argv: list[str], blocked: bool, monkeypatch: pytest.MonkeyPatch
) -> None:
    for key in ("PRE_COMMIT_REMOTE_BRANCH", "PRE_COMMIT_LOCAL_BRANCH"):
        monkeypatch.delenv(key, raising=False)
    for key, value in environ.items():
        monkeypatch.setenv(key, value)

    assert no_push_to_branch.main(argv) == int(blocked)


# --------------------------------------------------------------------------- terraform-validate


def test_terraform_validate_runs_once_per_changed_directory(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    for name in ("modules/a", "modules/b"):
        (tmp_path / name).mkdir(parents=True)
        (tmp_path / name / "main.tf").write_text('resource "null_resource" "x" {}\n')
    monkeypatch.chdir(tmp_path)
    calls: list[tuple[str, tuple[str, ...]]] = []

    def fake_which(name: str) -> str:
        return "/usr/bin/terraform"

    def fake_run(tool: str, arguments: list[str], directory: Path, env: dict[str, str]):
        calls.append((directory.as_posix(), tuple(arguments)))
        return subprocess.CompletedProcess((tool, *arguments), 0, stdout="", stderr="")

    monkeypatch.setattr(terraform_validate.shutil, "which", fake_which)
    monkeypatch.setattr(terraform_validate, "run", fake_run)

    code = terraform_validate.main(["modules/a/main.tf", "modules/a/vars.tf", "modules/b/main.tf"])

    assert code == 0
    assert calls == [
        ("modules/a", ("validate", "-no-color")),
        ("modules/b", ("validate", "-no-color")),
    ]


def test_terraform_validate_initializes_before_retrying(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture
) -> None:
    (tmp_path / "main.tf").write_text('resource "null_resource" "x" {}\n')
    monkeypatch.chdir(tmp_path)
    calls: list[tuple[str, ...]] = []
    outcomes = iter([1, 0, 1])  # validate fails, init succeeds, validate fails again

    def fake_which(name: str) -> str:
        return "/usr/bin/terraform"

    def fake_run(tool: str, arguments: list[str], directory: Path, env: dict[str, str]):
        calls.append(tuple(arguments))
        return subprocess.CompletedProcess(
            (tool, *arguments), next(outcomes), stdout="", stderr="Error: Invalid resource type"
        )

    monkeypatch.setattr(terraform_validate.shutil, "which", fake_which)
    monkeypatch.setattr(terraform_validate, "run", fake_run)

    assert terraform_validate.main(["main.tf"]) == 1
    assert calls == [
        ("validate", "-no-color"),
        ("init", "-backend=false", "-input=false", "-no-color", "-upgrade=false"),
        ("validate", "-no-color"),
    ]
    assert "Error: Invalid resource type" in capsys.readouterr().err


def test_terraform_validate_needs_the_binary(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    (tmp_path / "main.tf").write_text("")
    monkeypatch.chdir(tmp_path)
    monkeypatch.setattr(terraform_validate.shutil, "which", lambda name: None)

    assert terraform_validate.main(["main.tf"]) == 1


def test_terraform_validate_without_files_is_a_no_op(monkeypatch: pytest.MonkeyPatch) -> None:
    def never(*args, **kwargs):  # pragma: no cover - must not be called
        raise AssertionError("terraform must not run")

    monkeypatch.setattr(terraform_validate.shutil, "which", never)

    assert terraform_validate.main([]) == 0
