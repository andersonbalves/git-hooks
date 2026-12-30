"""Tests for runners.catalog_commit_guard (independent pre-commit + commit-msg gate)."""

from __future__ import annotations

import json
import subprocess
from pathlib import Path

import pytest

from runners import catalog_commit_guard as guard


def _git(repo: Path, *args: str) -> str:
    result = subprocess.run(
        ("git", "-C", str(repo), "-c", "user.name=t", "-c", "user.email=t@t", *args),
        capture_output=True,
        text=True,
        check=True,
    )
    return result.stdout.strip()


@pytest.fixture
def sample_repo(tmp_path: Path) -> Path:
    """Initializes a realistic mini-catalog repository with mirrors, originals and runners."""
    repo = tmp_path / "repo"
    repo.mkdir()
    subprocess.run(("git", "init", "-q", str(repo)), check=True)

    (repo / "config").mkdir()
    (repo / "config/catalog.yaml").write_text(
        "output: .pre-commit-hooks.yaml\n"
        "docs_output: docs/HOOKS.md\n"
        "notices_output: THIRD_PARTY_NOTICES.md\n"
        "skill_catalog_output: .agents/skills/pre-commit-harness/references/catalog.md\n",
        encoding="utf-8",
    )
    (repo / "config/mirrors.yaml").write_text(
        "mirrors:\n"
        "  astral-sh/ruff-pre-commit:\n"
        "    category: python\n"
        "    ref: v0.17.6\n"
        "    pins:\n"
        "      ruff-check: ruff==0.17.6\n"
        "  gitleaks/gitleaks:\n"
        "    category: commons\n"
        "    ref: v8.30.1\n"
        "    pins:\n"
        "      gitleaks: github.com/zricethezav/gitleaks/v8@v8.30.1\n",
        encoding="utf-8",
    )
    (repo / "pyproject.toml").write_text(
        '[project]\nname = "git-hooks"\nversion = "0.1.0"\n\n'
        "[project.scripts]\n"
        'harness-diff-coverage = "runners.diff_coverage:main"\n'
        'harness-check-properties = "runners.check_properties:main"\n'
        'harness-catalog-commit-guard = "runners.catalog_commit_guard:main"\n',
        encoding="utf-8",
    )
    (repo / "package.json").write_text(
        json.dumps({"name": "git-hooks", "bin": {"harness-commitlint-range": "runners/range.js"}}),
        encoding="utf-8",
    )

    ruff_dir = "pre_commit_hooks/python/astral-sh/ruff-pre-commit"
    for rel, content in {
        f"{ruff_dir}/.pre-commit-hooks.yaml": "- id: ruff-check\n",
        f"{ruff_dir}/sync.lock.yaml": "ref: v0.17.6\n",
        f"{ruff_dir}/README.md": "# ruff\n",
        "pre_commit_hooks/commons/gitleaks/gitleaks/.pre-commit-hooks.yaml": "- id: gitleaks\n",
        "pre_commit_hooks/commons/gitleaks/gitleaks/sync.lock.yaml": "ref: v8.30.1\n",
        "pre_commit_hooks/commons/gitleaks/gitleaks/README.md": "# gitleaks\n",
        "pre_commit_hooks/commons/originals/.pre-commit-hooks.yaml": (
            "- id: diff-coverage\n  entry: harness-diff-coverage\n"
            "- id: commitlint-range\n  entry: harness-commitlint-range\n"
        ),
        "pre_commit_hooks/config/originals/.pre-commit-hooks.yaml": (
            "- id: check-properties\n  entry: harness-check-properties\n"
        ),
        "runners/diff_coverage.py": "def main(): return 0\n",
        "runners/check_properties.py": "def main(): return 0\n",
        "runners/range.js": "console.log('ok');\n",
        "runners/catalog_commit_guard.py": "# repo tooling\n",
        ".pre-commit-hooks.yaml": "# generated\n",
        "docs/HOOKS.md": "# hooks\n",
        "THIRD_PARTY_NOTICES.md": "# notices\n",
        "cli-node/src/main.ts": "export {};\n",
        "tests/test_runners.py": "def test_ok(): pass\n",
    }.items():
        path = repo / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content, encoding="utf-8")

    _git(repo, "add", ".")
    _git(repo, "commit", "-q", "-m", "initial")
    return repo


def _msg_file(tmp_path: Path, content: str) -> str:
    msg = tmp_path / "COMMIT_EDITMSG"
    msg.write_text(content, encoding="utf-8")
    return str(msg)


def test_single_mirror_bump_passes_pre_commit_and_commit_msg(
    sample_repo: Path, tmp_path: Path
) -> None:
    (sample_repo / "config/mirrors.yaml").write_text(
        (sample_repo / "config/mirrors.yaml")
        .read_text()
        .replace("v0.17.6", "v0.18.0")
        .replace("0.17.6", "0.18.0"),
        encoding="utf-8",
    )
    (sample_repo / "pre_commit_hooks/python/astral-sh/ruff-pre-commit/sync.lock.yaml").write_text(
        "ref: v0.18.0\n", encoding="utf-8"
    )
    (sample_repo / "pre_commit_hooks/python/astral-sh/ruff-pre-commit/README.md").write_text(
        "# ruff v0.18.0\n", encoding="utf-8"
    )
    (sample_repo / ".pre-commit-hooks.yaml").write_text("# regenerated\n", encoding="utf-8")
    (sample_repo / "THIRD_PARTY_NOTICES.md").write_text("# regenerated notices\n", encoding="utf-8")
    _git(sample_repo, "add", ".")

    assert guard.main(["--stage", "pre-commit", "--repo", str(sample_repo)]) == 0

    msg = _msg_file(
        tmp_path,
        "feat(mirror): bump astral-sh/ruff-pre-commit from v0.17.6 to v0.18.0\n\n# comment\n",
    )
    assert guard.main(["--stage", "commit-msg", "--repo", str(sample_repo), msg]) == 0


@pytest.mark.parametrize(
    "subject",
    [
        "feat(mirror): add astral-sh/ruff-pre-commit@v0.18.0",
        "feat(mirror): remove astral-sh/ruff-pre-commit",
        "feat(mirror): enable astral-sh/ruff-pre-commit@v0.18.0",
        "feat(mirror): disable astral-sh/ruff-pre-commit",
        "fix(mirror): configure astral-sh/ruff-pre-commit (pins)",
    ],
)
def test_all_mirror_message_templates_accepted(
    sample_repo: Path, tmp_path: Path, subject: str
) -> None:
    (sample_repo / "pre_commit_hooks/python/astral-sh/ruff-pre-commit/sync.lock.yaml").write_text(
        "ref: updated\n", encoding="utf-8"
    )
    _git(sample_repo, "add", ".")
    msg = _msg_file(tmp_path, subject)

    assert guard.main(["--stage", "commit-msg", "--repo", str(sample_repo), msg]) == 0


def test_two_mirrors_staged_together_rejected(
    sample_repo: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    (sample_repo / "pre_commit_hooks/python/astral-sh/ruff-pre-commit/sync.lock.yaml").write_text(
        "ref: v0.18.0\n", encoding="utf-8"
    )
    (sample_repo / "pre_commit_hooks/commons/gitleaks/gitleaks/sync.lock.yaml").write_text(
        "ref: v8.31.0\n", encoding="utf-8"
    )
    _git(sample_repo, "add", ".")

    assert guard.main(["--stage", "pre-commit", "--repo", str(sample_repo)]) == 1
    err = capsys.readouterr().err
    assert "mirror:astral-sh/ruff-pre-commit" in err
    assert "mirror:gitleaks/gitleaks" in err


def test_two_mirrors_modified_in_mirrors_yaml_only_rejected(
    sample_repo: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    text = (
        (sample_repo / "config/mirrors.yaml")
        .read_text()
        .replace("v0.17.6", "v0.18.0")
        .replace("v8.30.1", "v8.31.0")
    )
    (sample_repo / "config/mirrors.yaml").write_text(text, encoding="utf-8")
    _git(sample_repo, "add", "config/mirrors.yaml")

    assert guard.main(["--stage", "pre-commit", "--repo", str(sample_repo)]) == 1
    assert "2 units are staged" in capsys.readouterr().err


@pytest.mark.parametrize(
    ("source", "named"),
    [
        ("pre_commit_hooks/commons/gitleaks/gitleaks/LICENSE", "mirror:gitleaks/gitleaks"),
        ("docs/tool.md", "docs/tool.md"),
    ],
)
def test_renaming_a_file_into_a_mirror_rejected(
    sample_repo: Path, capsys: pytest.CaptureFixture[str], source: str, named: str
) -> None:
    (sample_repo / source).write_text("one\ntwo\nthree\nfour\n", encoding="utf-8")
    _git(sample_repo, "add", ".")
    _git(sample_repo, "commit", "-q", "-m", "file to move")
    _git(sample_repo, "config", "diff.renames", "true")
    _git(sample_repo, "mv", source, "pre_commit_hooks/python/astral-sh/ruff-pre-commit/LICENSE")

    assert guard.main(["--stage", "pre-commit", "--repo", str(sample_repo)]) == 1
    assert named in capsys.readouterr().err


def test_mixing_mirror_and_originals_rejected(
    sample_repo: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    (sample_repo / "pre_commit_hooks/python/astral-sh/ruff-pre-commit/sync.lock.yaml").write_text(
        "ref: v0.18.0\n", encoding="utf-8"
    )
    (sample_repo / "pre_commit_hooks/commons/originals/.pre-commit-hooks.yaml").write_text(
        "- id: diff-coverage\n  entry: harness-diff-coverage\n- id: extra\n  entry: echo\n",
        encoding="utf-8",
    )
    _git(sample_repo, "add", ".")

    assert guard.main(["--stage", "pre-commit", "--repo", str(sample_repo)]) == 1
    err = capsys.readouterr().err
    assert "mirror:astral-sh/ruff-pre-commit" in err
    assert "originals:commons" in err


def test_mixing_mirror_and_cli_rejected(
    sample_repo: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    (sample_repo / "pre_commit_hooks/python/astral-sh/ruff-pre-commit/sync.lock.yaml").write_text(
        "ref: v0.18.0\n", encoding="utf-8"
    )
    (sample_repo / "cli-node/src/main.ts").write_text("/* hi */\n", encoding="utf-8")
    _git(sample_repo, "add", ".")

    assert guard.main(["--stage", "pre-commit", "--repo", str(sample_repo)]) == 1
    assert "cli-node/src/main.ts" in capsys.readouterr().err


def test_generator_change_rebuilding_all_mirror_readmes_allowed(
    sample_repo: Path, tmp_path: Path
) -> None:
    (sample_repo / "cli-node/src/main.ts").write_text("/* new template */\n", encoding="utf-8")
    (sample_repo / "pre_commit_hooks/python/astral-sh/ruff-pre-commit/README.md").write_text(
        "# new format ruff\n", encoding="utf-8"
    )
    (sample_repo / "pre_commit_hooks/commons/gitleaks/gitleaks/README.md").write_text(
        "# new format gitleaks\n", encoding="utf-8"
    )
    (sample_repo / "THIRD_PARTY_NOTICES.md").write_text("# new notices\n", encoding="utf-8")
    (sample_repo / ".pre-commit-hooks.yaml").write_text("# new manifest\n", encoding="utf-8")
    _git(sample_repo, "add", ".")

    assert guard.main(["--stage", "pre-commit", "--repo", str(sample_repo)]) == 0
    msg = _msg_file(tmp_path, "feat(cli): update mirror README layout")
    assert guard.main(["--stage", "commit-msg", "--repo", str(sample_repo), msg]) == 0


def test_global_mirror_settings_allow_rebuilt_outputs(sample_repo: Path) -> None:
    manifest = sample_repo / "config/mirrors.yaml"
    manifest.write_text(f"default_ref: main\n{manifest.read_text()}", encoding="utf-8")
    (sample_repo / "docs/HOOKS.md").write_text("# rebuilt\n", encoding="utf-8")
    _git(sample_repo, "add", ".")

    assert guard.main(["--stage", "pre-commit", "--repo", str(sample_repo)]) == 0


def test_recommendations_allow_the_rebuilt_hooks_catalog(sample_repo: Path) -> None:
    generated = sample_repo / "config/generated/hooks-catalog.json"
    generated.parent.mkdir()
    generated.write_text("{}\n", encoding="utf-8")
    _git(sample_repo, "add", ".")
    assert guard.main(["--stage", "pre-commit", "--repo", str(sample_repo)]) == 1

    (sample_repo / "config/recommendations.yaml").write_text("profiles: {}\n", encoding="utf-8")
    _git(sample_repo, "add", ".")
    assert guard.main(["--stage", "pre-commit", "--repo", str(sample_repo)]) == 0


def _with_the_manifest_at_the_root(repo: Path) -> None:
    _git(repo, "mv", "config/mirrors.yaml", "mirrors.yaml")
    _git(repo, "commit", "-q", "-m", "old layout")


def test_moving_the_manifest_changes_no_mirror(sample_repo: Path) -> None:
    _with_the_manifest_at_the_root(sample_repo)
    _git(sample_repo, "mv", "mirrors.yaml", "config/mirrors.yaml")
    (sample_repo / "cli-node/src/main.ts").write_text("/* new path */\n", encoding="utf-8")
    (sample_repo / "docs/HOOKS.md").write_text("# rebuilt\n", encoding="utf-8")
    _git(sample_repo, "add", ".")

    assert guard.classify_staged(sample_repo).units == frozenset()
    assert guard.main(["--stage", "pre-commit", "--repo", str(sample_repo)]) == 0


def test_mirrors_edited_while_moving_the_manifest_are_named(
    sample_repo: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    _with_the_manifest_at_the_root(sample_repo)
    _git(sample_repo, "mv", "mirrors.yaml", "config/mirrors.yaml")
    manifest = sample_repo / "config/mirrors.yaml"
    manifest.write_text(
        manifest.read_text().replace("v0.17.6", "v0.18.0").replace("v8.30.1", "v8.31.0"),
        encoding="utf-8",
    )
    _git(sample_repo, "add", ".")

    assert guard.main(["--stage", "pre-commit", "--repo", str(sample_repo)]) == 1
    err = capsys.readouterr().err
    assert "mirror:astral-sh/ruff-pre-commit" in err
    assert "mirror:gitleaks/gitleaks" in err


def test_manual_edit_to_generated_output_without_source_or_cli_rejected(
    sample_repo: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    (sample_repo / "THIRD_PARTY_NOTICES.md").write_text("tampered\n", encoding="utf-8")
    _git(sample_repo, "add", "THIRD_PARTY_NOTICES.md")

    assert guard.main(["--stage", "pre-commit", "--repo", str(sample_repo)]) == 1
    assert "generated catalog outputs" in capsys.readouterr().err


def test_originals_runner_and_tests_commit_validates_category_and_message(
    sample_repo: Path, tmp_path: Path
) -> None:
    (sample_repo / "runners/diff_coverage.py").write_text(
        "def main(): return 1\n", encoding="utf-8"
    )
    (sample_repo / "tests/test_runners.py").write_text(
        "def test_updated(): pass\n", encoding="utf-8"
    )
    _git(sample_repo, "add", ".")

    assert guard.main(["--stage", "pre-commit", "--repo", str(sample_repo)]) == 0

    ok_msg = _msg_file(tmp_path, "fix(originals): commons - handle empty diff range")
    assert guard.main(["--stage", "commit-msg", "--repo", str(sample_repo), ok_msg]) == 0

    wrong_cat_msg = _msg_file(tmp_path, "fix(originals): config - handle empty diff range")
    assert guard.main(["--stage", "commit-msg", "--repo", str(sample_repo), wrong_cat_msg]) == 1


def test_two_originals_runners_from_different_categories_rejected(sample_repo: Path) -> None:
    (sample_repo / "runners/diff_coverage.py").write_text(
        "def main(): return 1\n", encoding="utf-8"
    )
    (sample_repo / "runners/check_properties.py").write_text(
        "def main(): return 1\n", encoding="utf-8"
    )
    _git(sample_repo, "add", ".")

    assert guard.main(["--stage", "pre-commit", "--repo", str(sample_repo)]) == 1


def test_toggling_originals_disabled_hooks_in_mirrors_yaml_maps_to_originals_unit(
    sample_repo: Path, tmp_path: Path
) -> None:
    original = (sample_repo / "config/mirrors.yaml").read_text()
    (sample_repo / "config/mirrors.yaml").write_text(
        f"disabled_hooks: [diff-coverage]\n{original}", encoding="utf-8"
    )
    _git(sample_repo, "add", "config/mirrors.yaml")

    assert guard.main(["--stage", "pre-commit", "--repo", str(sample_repo)]) == 0
    msg = _msg_file(tmp_path, "feat(originals): update commons/diff-coverage")
    assert guard.main(["--stage", "commit-msg", "--repo", str(sample_repo), msg]) == 0


def test_freeform_commit_message_rejected_for_catalog_change(
    sample_repo: Path, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    (sample_repo / "pre_commit_hooks/python/astral-sh/ruff-pre-commit/sync.lock.yaml").write_text(
        "ref: v0.18.0\n", encoding="utf-8"
    )
    _git(sample_repo, "add", ".")
    msg = _msg_file(tmp_path, "feat: update ruff")

    assert guard.main(["--stage", "commit-msg", "--repo", str(sample_repo), msg]) == 1
    assert "Expected one of:" in capsys.readouterr().err


def test_release_changelog_commit_rules(sample_repo: Path, tmp_path: Path) -> None:
    (sample_repo / "CHANGELOG.md").write_text(
        "# Changelog\n\n## [v2026.12.02.1]\n", encoding="utf-8"
    )
    _git(sample_repo, "add", "CHANGELOG.md")

    assert guard.main(["--stage", "pre-commit", "--repo", str(sample_repo)]) == 0
    good = _msg_file(tmp_path, "chore(release): v2026.12.02.1")
    assert guard.main(["--stage", "commit-msg", "--repo", str(sample_repo), good]) == 0

    bad_zero = _msg_file(tmp_path, "chore(release): v2026.12.02.0")
    assert guard.main(["--stage", "commit-msg", "--repo", str(sample_repo), bad_zero]) == 1

    # Mixing another file with CHANGELOG.md is rejected.
    (sample_repo / "cli-node/src/main.ts").write_text("/* x */\n", encoding="utf-8")
    _git(sample_repo, "add", "cli-node/src/main.ts")
    assert guard.main(["--stage", "pre-commit", "--repo", str(sample_repo)]) == 1


def test_spoofed_catalog_or_release_scope_on_tooling_commit_rejected(
    sample_repo: Path, tmp_path: Path
) -> None:
    (sample_repo / "runners/catalog_commit_guard.py").write_text("# updated\n", encoding="utf-8")
    _git(sample_repo, "add", "runners/catalog_commit_guard.py")

    normal = _msg_file(tmp_path, "feat(cli): add commit guard")
    assert guard.main(["--stage", "commit-msg", "--repo", str(sample_repo), normal]) == 0

    spoof_mirror = _msg_file(tmp_path, "feat(mirror): remove gitleaks/gitleaks")
    assert guard.main(["--stage", "commit-msg", "--repo", str(sample_repo), spoof_mirror]) == 1

    spoof_release = _msg_file(tmp_path, "chore(release): v2026.12.02.1")
    assert guard.main(["--stage", "commit-msg", "--repo", str(sample_repo), spoof_release]) == 1


def test_empty_or_comment_only_commit_message_allows_abort(
    sample_repo: Path, tmp_path: Path
) -> None:
    (sample_repo / "pre_commit_hooks/python/astral-sh/ruff-pre-commit/sync.lock.yaml").write_text(
        "ref: v0.18.0\n", encoding="utf-8"
    )
    _git(sample_repo, "add", ".")
    aborted = _msg_file(tmp_path, "\n# Please enter the commit message\n")

    assert guard.main(["--stage", "commit-msg", "--repo", str(sample_repo), aborted]) == 0
