"""Every recommendation the catalog publishes must give a config that prek accepts."""

from __future__ import annotations

import json
import subprocess
import sys
from pathlib import Path

import pytest
from ruamel.yaml import YAML

ROOT = Path(__file__).resolve().parent.parent
LEVELS = ("light", "default", "strict")
CATALOG = json.loads((ROOT / "config/generated/hooks-catalog.json").read_text(encoding="utf-8"))
PROFILES = {profile["name"]: profile for profile in CATALOG["profiles"]}
LANGUAGES = {hook["id"]: hook["language"] for hook in CATALOG["hooks"]}
RUNTIMES = {"python", "node", "golang", "rust"}


def consumer_config(names: list[str], level: str, repo: str, rev: str) -> dict:
    """The recipe described at the top of ``config/recommendations.yaml``."""
    selected: dict[str, dict[str, dict]] = {"builtin": {}, "catalog": {}}
    for name in names:
        for item in PROFILES[name]["hooks"]:
            if LEVELS.index(item["level"]) <= LEVELS.index(level):
                hook = item["hook"]
                selected[item["source"]][hook.get("alias", hook["id"])] = hook
    used = {LANGUAGES[hook["id"]] for hook in selected["catalog"].values()}
    return {
        "minimum_prek_version": CATALOG["minimum_prek_version"],
        "default_install_hook_types": ["pre-commit", "commit-msg", "pre-push"],
        "default_stages": ["pre-commit"],
        "default_language_version": dict.fromkeys(sorted(used & RUNTIMES), "system"),
        "repos": [
            {"repo": "builtin", "hooks": list(selected["builtin"].values())},
            {"repo": repo, "rev": rev, "hooks": list(selected["catalog"].values())},
        ],
    }


def toml(value: object) -> str:
    """JSON strings and arrays are valid TOML; only the tables differ."""
    if isinstance(value, dict):
        return "{" + ", ".join(f"{key} = {toml(item)}" for key, item in value.items()) + "}"
    if isinstance(value, list):
        return "[" + ", ".join(toml(item) for item in value) + "]"
    return json.dumps(value)


@pytest.mark.parametrize("name", ["prek.toml", ".pre-commit-config.yaml"])
@pytest.mark.parametrize("level", LEVELS)
@pytest.mark.parametrize("language", [name for name in PROFILES if name != "base"])
def test_prek_accepts_the_config(language: str, level: str, name: str, tmp_path: Path) -> None:
    config = tmp_path / name
    content = consumer_config(["base", language], level, "https://git.example.com/hooks", "v1.0.0")
    if name == "prek.toml":
        lines = [f"{key} = {toml(value)}\n" for key, value in content.items()]
        config.write_text("".join(lines), encoding="utf-8")
    else:
        YAML().dump(content, config)
    prek = Path(sys.executable).with_name("prek")
    result = subprocess.run(
        [prek, "validate-config", str(config)], capture_output=True, text=True, check=False
    )
    assert result.returncode == 0, result.stderr
    assert "unknown" not in result.stderr.lower()


def test_a_stricter_level_replaces_the_hook_with_the_same_alias() -> None:
    hooks = consumer_config(["base", "python"], "strict", "r", "v")["repos"][1]["hooks"]
    tests = [hook for hook in hooks if hook.get("alias") == "tests-python"]
    assert len(tests) == 1
    assert "--cov-fail-under=80" in tests[0]["args"]


def test_every_exported_hook_is_published() -> None:
    manifest = YAML(typ="safe").load(ROOT / ".pre-commit-hooks.yaml")
    assert set(LANGUAGES) == {hook["id"] for hook in manifest}
