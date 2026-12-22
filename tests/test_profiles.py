"""Every combination in ``profiles.yaml`` must give a config that prek accepts."""

from __future__ import annotations

import subprocess
import sys
from pathlib import Path

import pytest
from ruamel.yaml import YAML

ROOT = Path(__file__).resolve().parent.parent
LEVELS = ("light", "default", "strict")
PROFILES = YAML(typ="safe").load(ROOT / "profiles.yaml")["profiles"]


def consumer_config(names: list[str], level: str, repo: str, rev: str) -> dict:
    """The recipe described at the top of ``profiles.yaml``."""
    selected: dict[str, dict[str, dict]] = {"builtin": {}, "catalog": {}}
    for name in names:
        for step in LEVELS[: LEVELS.index(level) + 1]:
            for source, hooks in PROFILES[name][step].items():
                for hook in hooks:
                    selected[source][hook.get("alias", hook["id"])] = hook
    return {
        "default_install_hook_types": ["pre-commit", "commit-msg", "pre-push"],
        "default_stages": ["pre-commit"],
        "repos": [
            {"repo": "builtin", "hooks": list(selected["builtin"].values())},
            {"repo": repo, "rev": rev, "hooks": list(selected["catalog"].values())},
        ],
    }


@pytest.mark.parametrize("level", LEVELS)
@pytest.mark.parametrize("language", [name for name in PROFILES if name != "base"])
def test_prek_accepts_the_config(language: str, level: str, tmp_path: Path) -> None:
    config = tmp_path / ".pre-commit-config.yaml"
    content = consumer_config(["base", language], level, "https://git.example.com/hooks", "v1.0.0")
    YAML().dump(content, config)
    prek = Path(sys.executable).with_name("prek")
    result = subprocess.run(
        [prek, "validate-config", str(config)], capture_output=True, text=True, check=False
    )
    assert result.returncode == 0, result.stderr


def test_a_stricter_level_replaces_the_hook_with_the_same_alias() -> None:
    hooks = consumer_config(["base", "python"], "strict", "r", "v")["repos"][1]["hooks"]
    tests = [hook for hook in hooks if hook.get("alias") == "tests-python"]
    assert len(tests) == 1
    assert "--cov-fail-under=80" in tests[0]["args"]
