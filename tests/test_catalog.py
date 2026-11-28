"""Tests for `harness-catalog` (runners/catalog.py)."""

from __future__ import annotations

import io
import zipfile
from pathlib import Path

import pytest
from conftest import make_mirror, make_original, sha256, write

from runners import catalog

# --------------------------------------------------------------------------- build


def test_build_concatenates_sources_with_header_and_banner(root: Path) -> None:
    make_original(
        root,
        "commons",
        """\
        - id: task-run
          name: task-run
          entry: harness-run
          language: python
        """,
    )
    make_mirror(
        root,
        "python",
        "astral-sh",
        "ruff-pre-commit",
        """\
        - id: ruff-check
          name: ruff-check
          entry: ruff check --force-exclude
          language: python
        """,
        ref="v0.17.6",
        pins={"ruff-check": "ruff==0.17.6"},
    )

    result = catalog.build(root, catalog.load_config(root))

    assert result.errors == []
    manifest = result.manifest
    assert manifest.startswith("# " + "=" * 77 + "\n")
    assert "AUTO-GENERATED FILE" in manifest
    assert "Proprietary hooks are owned by ACME." in manifest
    assert manifest.index("pre_commit_hooks/commons/originals") < manifest.index(
        "pre_commit_hooks/python/astral-sh/ruff-pre-commit"
    )
    assert "# Upstream:  https://github.com/astral-sh/ruff-pre-commit" in manifest
    assert "# Ref:       v0.17.6" in manifest
    assert "# License:   MIT" in manifest
    assert "- id: task-run" in manifest and "- id: ruff-check" in manifest
    assert [info.id for info in result.infos] == ["task-run", "ruff-check"]


def test_build_output_is_offline_and_leaves_mirrors_untouched(
    root: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    def no_network(*args, **kwargs):  # pragma: no cover - must not be called
        raise AssertionError("build must not touch the network")

    monkeypatch.setattr(catalog, "_download", no_network)
    monkeypatch.setattr(catalog, "_api_json", no_network)
    hooks = make_mirror(
        root,
        "python",
        "astral-sh",
        "ruff-pre-commit",
        """\
        - id: ruff-check
          name: ruff-check
          entry: ruff check
          language: python
        """,
        pins={"ruff-check": "ruff==0.17.6"},
    )
    before = hooks.read_bytes()

    result = catalog.build(root, catalog.load_config(root))

    assert result.errors == []
    assert "additional_dependencies: [ruff==0.17.6]" in result.manifest
    assert hooks.read_bytes() == before  # verbatim mirror is never rewritten


def test_pins_drop_and_overrides_are_applied(root: Path) -> None:
    make_mirror(
        root,
        "markdown",
        "lycheeverse",
        "lychee",
        """\
        - id: lychee
          name: lychee
          entry: scripts/lychee_pre_commit.sh
          language: script
        - id: lychee-system
          name: lychee-system
          entry: lychee
          language: system
        - id: lychee-docker
          name: lychee-docker
          entry: lycheeverse/lychee:0.24.2
          language: docker_image
          pass_filenames: true
        """,
        license="Apache-2.0",
        drop=[{"id": "lychee", "reason": "bash script, not portable"}],
        overrides={"lychee-docker": {"pass_filenames": "false"}},
    )

    result = catalog.build(root, catalog.load_config(root))

    assert result.errors == []
    assert [info.id for info in result.infos] == ["lychee-system", "lychee-docker"]
    docker = next(info for info in result.infos if info.id == "lychee-docker")
    assert docker.pass_filenames is False
    assert "- id: lychee\n" not in result.manifest
    assert "pass_filenames: false" in result.manifest


def test_dropped_hooks_that_empty_a_source_are_skipped(root: Path) -> None:
    make_original(
        root,
        "commons",
        """\
        - id: kept
          name: kept
          entry: kept
          language: python
        """,
    )
    make_mirror(
        root,
        "shell",
        "acme",
        "only-bash",
        """\
        - id: bash-only
          name: bash-only
          entry: hooks/x.sh
          language: script
        """,
        drop=[{"id": "bash-only", "reason": "bash"}],
    )

    result = catalog.build(root, cfg := catalog.load_config(root))

    assert result.errors == []
    assert [info.id for info in result.infos] == ["kept"]
    assert "only-bash" not in result.manifest
    assert any("exports no hooks" in warning for warning in result.warnings)
    assert catalog.build(root, cfg).manifest == result.manifest


def test_build_accepts_a_list_of_pins_and_preserves_upstream_comments(root: Path) -> None:
    make_mirror(
        root,
        "notebooks",
        "nbQA-dev",
        "nbQA",
        """\
        # kept for backwards compatibility
        - id: nbqa-ruff
          name: nbqa-ruff
          entry: nbqa "ruff check"
          language: python
          additional_dependencies: [ruff]
        """,
        pins={"nbqa-ruff": ["nbqa==1.10.0", "ruff==0.17.6"]},
    )

    result = catalog.build(root, catalog.load_config(root))

    assert result.errors == []
    assert "# kept for backwards compatibility" in result.manifest
    assert "additional_dependencies: [nbqa==1.10.0, ruff==0.17.6]" in result.manifest
    assert "additional_dependencies: [ruff]" not in result.manifest


# --------------------------------------------------------------------------- validation


def test_duplicate_hook_id_is_an_error(root: Path) -> None:
    hook = """\
        - id: {id}
          name: {id}
          entry: x
          language: python
    """
    make_original(root, "commons", hook.format(id="shellcheck"))
    make_mirror(root, "shell", "acme", "dupe", hook.format(id="shellcheck"))

    result = catalog.build(root, catalog.load_config(root))

    assert any("duplicate hook id `shellcheck`" in error for error in result.errors)


def test_pin_on_environmentless_language_is_an_error(root: Path) -> None:
    make_mirror(
        root,
        "commons",
        "acme",
        "fail-hook",
        """\
        - id: forbid
          name: forbid
          entry: not allowed
          language: fail
        """,
        pins={"forbid": "something==1.0"},
    )

    result = catalog.build(root, catalog.load_config(root))

    assert any(
        "pin for `forbid`" in error and "installs no environment" in error
        for error in result.errors
    )


@pytest.mark.parametrize(
    ("adaptation", "fragment"),
    [
        ({"pins": {"nope": "x==1"}}, "`pins` target `nope`"),
        ({"drop": [{"id": "nope"}]}, "`drop` target `nope`"),
        ({"overrides": {"nope": {"name": "x"}}}, "`overrides` target `nope`"),
    ],
)
def test_adaptations_must_reference_existing_hooks(
    root: Path, adaptation: dict, fragment: str
) -> None:
    make_mirror(
        root,
        "python",
        "acme",
        "one-hook",
        """\
        - id: real
          name: real
          entry: x
          language: python
        """,
        **adaptation,
    )

    result = catalog.build(root, catalog.load_config(root))

    assert any(fragment in error for error in result.errors)


def test_hook_without_pinned_dependency_is_an_error(root: Path) -> None:
    make_mirror(
        root,
        "python",
        "acme",
        "one-hook",
        """\
        - id: real
          name: real
          entry: real
          language: python
        """,
    )

    result = catalog.build(root, catalog.load_config(root))

    assert any("`real` has no pinned dependency" in error for error in result.errors)


def test_unpinned_upstream_dependency_is_an_error(root: Path) -> None:
    make_mirror(
        root,
        "python",
        "acme",
        "one-hook",
        """\
        - id: real
          name: real
          entry: real
          language: python
          additional_dependencies: [tool]
        """,
    )

    result = catalog.build(root, catalog.load_config(root))

    assert any("`real` dependency `tool` is not pinned" in error for error in result.errors)


def test_upstream_pin_satisfies_the_policy_without_local_pins(root: Path) -> None:
    make_mirror(
        root,
        "python",
        "acme",
        "one-hook",
        """\
        - id: real
          name: real
          entry: real
          language: python
          additional_dependencies: ["tool@1.2.3"]
        """,
    )

    result = catalog.build(root, catalog.load_config(root))

    assert result.errors == []
    assert 'additional_dependencies: ["tool@1.2.3"]' in result.manifest


def test_repo_dependent_languages_cannot_be_mirrored(root: Path) -> None:
    make_mirror(
        root,
        "commons",
        "acme",
        "docker-and-script",
        """\
        - id: from-script
          name: from-script
          entry: scripts/run.sh
          language: script
        - id: from-dockerfile
          name: from-dockerfile
          entry: tool
          language: docker
        """,
        drop=[{"id": "from-script", "reason": "bash script from the upstream repository"}],
    )

    result = catalog.build(root, catalog.load_config(root))

    errors = [error for error in result.errors if "cannot be mirrored" in error]
    assert len(errors) == 1 and "`from-dockerfile`" in errors[0]


def test_originals_may_ship_their_own_scripts(root: Path) -> None:
    make_original(
        root,
        "commons",
        """\
        - id: own-script
          name: own-script
          entry: runners/own.sh
          language: script
        """,
    )

    result = catalog.build(root, catalog.load_config(root))

    assert result.errors == []


@pytest.mark.parametrize(
    ("license", "outcome"),
    [
        ("GPL-3.0-only", "error"),
        ("AGPL-3.0", "error"),
        ("LGPL-2.1", "error"),
        ("MPL-2.0", "warning"),
        ("MIT OR Apache-2.0", None),
    ],
)
def test_copyleft_licenses_are_rejected_for_mirrors(root: Path, license: str, outcome) -> None:
    make_mirror(
        root,
        "config",
        "acme",
        "licensed",
        """\
        - id: lint
          name: lint
          entry: lint
          language: python
        """,
        license=license,
    )

    result = catalog.build(root, catalog.load_config(root))

    errors = [item for item in result.errors if "copyleft" in item]
    warnings = [item for item in result.warnings if "copyleft" in item]
    assert bool(errors) is (outcome == "error")
    assert bool(warnings) is (outcome == "warning")


def test_unidentified_license_is_an_error(root: Path) -> None:
    make_mirror(
        root,
        "config",
        "acme",
        "licensed",
        """\
        - id: lint
          name: lint
          entry: lint
          language: python
        """,
        license="NOASSERTION",
    )

    result = catalog.build(root, catalog.load_config(root))

    assert any("license not identified" in error for error in result.errors)


def test_mirror_without_license_file_is_an_error(root: Path) -> None:
    hooks = make_mirror(
        root,
        "config",
        "acme",
        "unlicensed",
        """\
        - id: lint
          name: lint
          entry: lint
          language: python
        """,
        license="MIT",
    )
    # keep sync.yaml consistent, only drop the license file itself
    sync = hooks.parent / "sync.yaml"
    sync.write_text(
        "\n".join(
            line for line in sync.read_text().splitlines() if not line.startswith("  LICENSE:")
        )
        + "\n"
    )
    (hooks.parent / "LICENSE").unlink()

    result = catalog.build(root, catalog.load_config(root))

    assert any("no license file mirrored" in error for error in result.errors)


def test_tampered_mirror_file_is_an_error(root: Path) -> None:
    hooks = make_mirror(
        root,
        "python",
        "acme",
        "one-hook",
        """\
        - id: real
          name: real
          entry: x
          language: python
        """,
    )
    hooks.write_text(hooks.read_text() + "# local edit\n")

    result = catalog.build(root, catalog.load_config(root))

    assert any("differs from the upstream copy" in error for error in result.errors)


def test_mirror_without_sync_file_is_an_error(root: Path) -> None:
    hooks = make_mirror(
        root,
        "python",
        "acme",
        "one-hook",
        """\
        - id: real
          name: real
          entry: x
          language: python
        """,
    )
    (hooks.parent / "sync.yaml").unlink()

    result = catalog.build(root, catalog.load_config(root))

    assert any("missing sync.yaml" in error for error in result.errors)


def test_manifest_passes_pre_commit_schema(root: Path) -> None:
    pre_commit_clientlib = pytest.importorskip("pre_commit.clientlib")
    make_original(
        root,
        "commons",
        """\
        - id: forbid-paths
          name: forbid paths
          entry: not allowed
          language: fail
          files: ^$
        """,
    )
    make_mirror(
        root,
        "python",
        "acme",
        "one-hook",
        """\
        - id: real
          name: real
          entry: real
          language: python
          args: [--fix]
          types: [python]
        """,
        pins={"real": "real==1.0.0"},
    )

    result = catalog.build(root, catalog.load_config(root))

    assert result.errors == []
    output = write(root / "out.yaml", result.manifest)
    hooks = pre_commit_clientlib.load_manifest(str(output))
    assert [hook["id"] for hook in hooks] == ["forbid-paths", "real"]


def test_invalid_manifest_is_reported(root: Path) -> None:
    make_original(
        root,
        "commons",
        """\
        - id: no-entry
          name: broken
          language: python
        """,
    )

    result = catalog.build(root, catalog.load_config(root))

    assert any("pre-commit rejected the manifest" in error for error in result.errors)


# --------------------------------------------------------------------------- commands


def test_check_mode_fails_until_outputs_are_written(
    root: Path, capsys: pytest.CaptureFixture
) -> None:
    make_original(
        root,
        "commons",
        """\
        - id: a
          name: a
          entry: a
          language: python
        """,
    )
    args = ["--root", str(root)]

    assert catalog.main(["build", "--check", *args]) == 1
    assert "out of date: .pre-commit-hooks.yaml" in capsys.readouterr().err

    assert catalog.main(["build", *args]) == 0
    assert (root / ".pre-commit-hooks.yaml").is_file()
    assert (root / "docs/HOOKS.md").is_file()
    # the skill snapshot is the same generated catalog
    assert (root / "docs/HOOKS.md").read_bytes() == (
        root / "skill/references/catalog.md"
    ).read_bytes()
    # mirror directories get a generated README (covered in the README tests)
    assert not (root / "pre_commit_hooks/commons/originals/README.md").exists()

    assert catalog.main(["build", "--check", *args]) == 0
    assert "catalog is up to date: 1 hooks" in capsys.readouterr().out

    (root / ".pre-commit-hooks.yaml").write_text("# edited by hand\n")
    assert catalog.main(["build", "--check", *args]) == 1


def test_check_mode_fails_on_errors_without_writing(root: Path) -> None:
    make_original(
        root,
        "commons",
        """\
        - id: a
          name: a
          entry: a
          language: python
        - id: a
          name: a again
          entry: a
          language: python
        """,
    )

    assert catalog.main(["build", "--root", str(root)]) == 1
    assert not (root / ".pre-commit-hooks.yaml").exists()


def test_missing_adopted_root_is_reported(tmp_path: Path, capsys: pytest.CaptureFixture) -> None:
    empty = tmp_path / "empty"
    empty.mkdir()

    code = catalog.main(["build", "--root", str(empty)])

    assert code == 1
    assert "is not the repository root" in capsys.readouterr().err


def test_sync_only_accepts_slug_or_path(root: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    for index, repo in enumerate(("alpha", "beta")):
        make_mirror(
            root,
            "python",
            "acme",
            repo,
            f"""\
            - id: hook-{index}
              name: hook
              entry: x
              language: python
            """,
        )
    synced: list[str] = []
    monkeypatch.setattr(
        catalog, "sync_mirror", lambda root, cfg, src, resolve: synced.append(src.slug) or []
    )

    assert catalog.main(["sync", "--only", "acme/beta", "--root", str(root)]) == 0

    assert synced == ["acme/beta"]


# --------------------------------------------------------------------------- sync


def make_archive(repo: str, files: dict[str, bytes], symlink: str | None = None) -> bytes:
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, "w") as archive:
        for name, content in files.items():
            archive.writestr(f"{repo}-v1.0.0/{name}", content)
        if symlink:
            info = zipfile.ZipInfo(f"{repo}-v1.0.0/{symlink}")
            info.external_attr = 0o120777 << 16  # symlink
            archive.writestr(info, "LICENSE")
    return buffer.getvalue()


def test_extract_whitelisted_keeps_only_root_license_and_hooks_files() -> None:
    blob = make_archive(
        "upstream",
        {
            ".pre-commit-hooks.yaml": b"- id: a\n",
            "LICENSE": b"MIT",
            "LICENSE-APACHE": b"Apache",
            "NOTICE.md": b"notice",
            "README.md": b"readme",
            "docs/LICENSE": b"nested",
            "setup.py": b"print('hi')",
            "../../evil.py": b"pwned",
            "top-level-file-without-root-dir": b"x",
        },
        symlink="COPYING",
    )

    files = catalog.extract_whitelisted(blob, extra=["setup.py"])

    assert files == {
        ".pre-commit-hooks.yaml": b"- id: a\n",
        "LICENSE": b"MIT",
        "LICENSE-APACHE": b"Apache",
        "NOTICE.md": b"notice",
        "setup.py": b"print('hi')",
    }


def test_sync_mirror_downloads_from_the_mirror_and_records_checksums(
    root: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    hooks = make_mirror(
        root,
        "python",
        "astral-sh",
        "ruff-pre-commit",
        """\
        - id: old
          name: old
          entry: old
          language: python
        """,
        ref="v0.17.6",
        pins={"new": "new==1.0.0"},
    )
    seen_urls: list[str] = []
    blob = make_archive(
        "ruff-pre-commit",
        {
            ".pre-commit-hooks.yaml": b"- id: new\n  name: new\n  entry: new\n  language: python\n",
            "LICENSE": b"MIT License\n",
        },
    )

    def fake_download(url: str, timeout: int = 180) -> bytes:
        seen_urls.append(url)
        return blob

    monkeypatch.setattr(catalog, "_download", fake_download)
    monkeypatch.setattr(catalog, "resolve_commit", lambda cfg, o, r, ref: "abc123def456")

    cfg = catalog.load_config(root)
    src = catalog.discover(root, cfg["source_root"])[0]
    catalog.sync_mirror(root, cfg, src)

    assert seen_urls == ["https://mirror.example.com/astral-sh/ruff-pre-commit/archive/v0.17.6.zip"]
    assert hooks.read_bytes() == b"- id: new\n  name: new\n  entry: new\n  language: python\n"
    sync = (hooks.parent / "sync.yaml").read_text()
    assert f".pre-commit-hooks.yaml: {sha256(hooks)}" in sync
    assert "commit: abc123def456" in sync
    assert "ref: v0.17.6" in sync and "license: MIT" in sync  # hand-maintained fields survive
    assert f"synced: {catalog.date.today().isoformat()}" in sync
    assert catalog.build(root, cfg).errors == []


def test_sync_refuses_an_archive_without_hooks_file(
    root: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    make_mirror(
        root,
        "python",
        "acme",
        "not-a-hook-repo",
        """\
        - id: old
          name: old
          entry: old
          language: python
        """,
    )
    monkeypatch.setattr(
        catalog,
        "_download",
        lambda url, timeout=180: make_archive("not-a-hook-repo", {"README.md": b"nope"}),
    )
    cfg = catalog.load_config(root)
    src = catalog.discover(root, cfg["source_root"])[0]

    with pytest.raises(catalog.CatalogError, match="has no .pre-commit-hooks.yaml"):
        catalog.sync_mirror(root, cfg, src)


def test_sync_rejects_a_non_zip_response() -> None:
    class FakeResponse(io.BytesIO):
        def __enter__(self):
            return self

        def __exit__(self, *args):
            return False

    import urllib.request

    def fake_urlopen(request, timeout=0):
        return FakeResponse(b"<html>login page</html>")

    original = urllib.request.urlopen
    urllib.request.urlopen = fake_urlopen
    try:
        with pytest.raises(catalog.CatalogError, match="not a zip archive"):
            catalog._download("https://mirror.example.com/a/b/archive/v1.zip")
    finally:
        urllib.request.urlopen = original


def test_add_mirror_creates_the_directory_and_detects_the_license(
    root: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(catalog, "_api_json", lambda cfg, path: None)
    monkeypatch.setattr(
        catalog,
        "_download",
        lambda url, timeout=180: make_archive(
            "tool",
            {
                ".pre-commit-hooks.yaml": b"- id: a\n  name: a\n  entry: a\n  language: python\n",
                "LICENSE": b"Apache License\nVersion 2.0\n",
            },
        ),
    )

    src = catalog.add_mirror(root, catalog.load_config(root), "acme/tool", "python", "v1.2.3")

    assert src.directory == root / "pre_commit_hooks/python/acme/tool"
    assert src.hooks_file.is_file()
    meta = catalog._load_sync(src)
    assert meta["license"] == "Apache-2.0"
    assert meta["ref"] == "v1.2.3" and meta["commit"] is None
    errors = catalog.build(root, catalog.load_config(root)).errors
    assert errors == [f"{src.rel}: `a` has no pinned dependency to install its tool"]


def test_add_mirror_rolls_back_on_failure(root: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(
        catalog,
        "_download",
        lambda url, timeout=180: make_archive("tool", {"README.md": b"nothing"}),
    )

    with pytest.raises(catalog.CatalogError):
        catalog.add_mirror(root, catalog.load_config(root), "acme/tool", "python", "v1.2.3")

    assert not (root / "pre_commit_hooks/python/acme/tool").exists()


def test_add_mirror_refuses_an_existing_directory(root: Path) -> None:
    make_mirror(
        root,
        "python",
        "acme",
        "tool",
        """\
        - id: a
          name: a
          entry: a
          language: python
        """,
    )

    with pytest.raises(catalog.CatalogError, match="already exists"):
        catalog.add_mirror(root, catalog.load_config(root), "acme/tool", "python", "v1.2.3")


@pytest.mark.parametrize(
    ("text", "expected"),
    [
        ("MIT License\n\nCopyright (c) x", "MIT"),
        ("Apache License\nVersion 2.0", "Apache-2.0"),
        ("GNU GENERAL PUBLIC LICENSE\nVersion 3", "GPL-3"),
        ("GNU AFFERO GENERAL PUBLIC LICENSE\nVersion 3", "AGPL-3"),
        ("GNU LESSER GENERAL PUBLIC LICENSE\nVersion 2.1", "LGPL-2.1"),
        ("Mozilla Public License, version 2.0", "MPL-2.0"),
        (
            "Mozilla Public License, version 2.0\n\n1. Definitions\n\n... "
            '"Secondary License" means either the GNU General Public License, '
            "Version 2.0 ...",
            "MPL-2.0",
        ),
        (
            "Copyright (c) 2016 Someone\n\nPermission to use, copy, modify, and distribute "
            "this software for any\npurpose with or without fee is hereby granted",
            "ISC",
        ),
        ("The 3-Clause BSD License\n\nCopyright (c) x\n\nRedistribution and use", "BSD-3-Clause"),
        (
            "Copyright (c) 2014 someone\n\nPermission is hereby granted, free of charge, to any\n"
            "person obtaining a copy of this software and associated documentation files",
            "MIT",
        ),
        (
            "Permission to use, copy, modify, and/or distribute this software for any\n"
            "purpose with or without fee is hereby granted",
            "ISC",
        ),
        (
            "Redistribution and use in source and binary forms, with or without",
            "BSD-2-Clause",
        ),
        (
            "Redistribution and use in source and binary forms\n"
            "Neither the name of the copyright holder nor the names of its",
            "BSD-3-Clause",
        ),
        ("ISC License", "ISC"),
        (
            "This is free and unencumbered software released into the public domain. "
            "For more information, please refer to <http://unlicense.org>",
            "Unlicense",
        ),
        ("Creative Commons Zero v1.0", "CC0-1.0"),
        ("proprietary and confidential", "NOASSERTION"),
    ],
)
def test_guess_license(tmp_path: Path, text: str, expected: str) -> None:
    (tmp_path / "LICENSE").write_text(text)

    assert catalog.guess_license(tmp_path) == expected


def test_license_detection_handles_dual_licensing(tmp_path: Path) -> None:
    (tmp_path / "LICENSE-MIT").write_text("MIT License")
    (tmp_path / "LICENSE-APACHE").write_text("Apache License\nVersion 2.0")
    (tmp_path / "NOTICE").write_text("notice")

    assert catalog.guess_license(tmp_path) == "Apache-2.0 OR MIT"


# --------------------------------------------------------------------------- catalog docs


def test_render_catalog_groups_by_category_and_source(root: Path) -> None:
    make_original(
        root,
        "commons",
        """\
        - id: task-run
          name: run a command
          description: Runs a command. With a pipe | char.
          entry: harness-run
          language: python
          stages: [pre-push, manual]
        """,
    )
    make_mirror(
        root,
        "python",
        "astral-sh",
        "ruff-pre-commit",
        """\
        - id: ruff-check
          name: ruff-check
          description: Run ruff
          entry: ruff check
          language: python
          args: [--fix]
        """,
        ref="v0.17.6",
        pins={"ruff-check": "ruff==0.17.6"},
    )

    result = catalog.build(root, catalog.load_config(root))
    docs = result.docs

    assert result.errors == []
    assert "AUTO-GENERATED" in docs
    assert "repo: https://git.example.com/acme/git-hooks" in docs
    assert docs.index("## commons") < docs.index("## python")
    assert "### astral-sh/ruff-pre-commit (mirror)" in docs
    assert "ref `v0.17.6`" in docs and "license `MIT`" in docs
    assert "### Original (proprietary)" in docs
    assert "| `ruff-check` | Run ruff | `python` | all | `ruff check --fix` |" in docs
    assert "With a pipe \\| char." in docs
    task_run_row = (
        "| `task-run` | Runs a command. With a pipe \\| char. "
        "| `python` | pre-push, manual | `harness-run` |"
    )
    assert task_run_row in docs


def test_readme_documents_sync_metadata_and_adaptations(root: Path) -> None:
    make_mirror(
        root,
        "markdown",
        "acme",
        "tool",
        """\
        - id: lint
          name: lint
          entry: lint
          language: python
        - id: legacy
          name: legacy
          entry: scripts/run.sh
          language: script
        """,
        ref="v0.15.1",
        pins={"lint": "lint==0.15.1"},
        drop=[{"id": "legacy", "reason": "bash script from the upstream repository"}],
        overrides={"lint": {"stages": "[pre-push]"}},
    )
    result = catalog.build(root, catalog.load_config(root))
    assert result.errors == []

    readme = catalog.render_readme(result.mirrors[0][0], result.mirrors[0][1])

    assert "# acme/tool (internal mirror)" in readme
    assert "| **Upstream Repository** | https://github.com/acme/tool |" in readme
    assert "| **Synced Version / Tag** | `v0.15.1` |" in readme
    assert "| **License** | `MIT`" in readme
    assert "commits?path=.pre-commit-hooks.yaml" in readme
    assert "verbatim copy from upstream `v0.15.1`" in readme
    assert "- `lint`: `lint==0.15.1`" in readme
    assert "- `legacy` — bash script from the upstream repository" in readme
    assert "- `lint`: `stages`" in readme
    assert "## How to Update" in readme and "sync --only acme/tool" in readme


def test_readme_without_adaptations_and_without_branch(root: Path) -> None:
    make_mirror(
        root,
        "python",
        "acme",
        "plain",
        """\
        - id: one
          name: one
          entry: one
          language: system
        """,
    )
    result = catalog.build(root, catalog.load_config(root))
    assert result.errors == []
    readme = catalog.render_readme(result.mirrors[0][0], result.mirrors[0][1])

    assert "/compare/" not in readme  # no default branch recorded
    assert "| **Synced Commit SHA** | `unknown` |" in readme
    assert "None: the exported manifest is the verbatim upstream definition." in readme


def test_notices_summarize_components_and_deduplicate_license_texts(root: Path) -> None:
    make_mirror(
        root,
        "python",
        "acme",
        "one",
        """\
        - id: one
          name: one
          entry: one
          language: python
        """,
        pins={"one": "one==1.0.0"},
    )
    make_mirror(
        root,
        "python",
        "other",
        "two",
        """\
        - id: two
          name: two
          entry: two
          language: python
        """,
        pins={"two": "two==2.0.0"},
    )
    result = catalog.build(root, catalog.load_config(root))

    notices = catalog.render_notices(root, catalog.load_config(root), result.mirrors)

    assert "# Third-Party Notices" in notices
    assert "proprietary to **ACME**" in notices
    assert "[acme/one](https://github.com/acme/one)" in notices
    assert "[other/two](https://github.com/other/two)" in notices
    assert "### MIT" in notices
    # both mirrors share the identical license text: a single notice
    assert notices.count("MIT License\n") == 1
    assert "pre_commit_hooks/python/acme/one/LICENSE" in notices
    assert "pre_commit_hooks/python/other/two/LICENSE" in notices


def test_notices_keep_distinct_license_texts_apart(root: Path) -> None:
    make_mirror(
        root,
        "python",
        "acme",
        "one",
        """\
        - id: one
          name: one
          entry: one
          language: python
        """,
        pins={"one": "one==1.0.0"},
    )
    make_mirror(
        root,
        "python",
        "other",
        "two",
        """\
        - id: two
          name: two
          entry: two
          language: python
        """,
        pins={"two": "two==2.0.0"},
    )
    # a license file that differs only in the copyright line
    (root / "pre_commit_hooks/python/other/two/LICENSE").write_text(
        "MIT License\n\nCopyright (c) someone else\n"
    )
    sync = root / "pre_commit_hooks/python/other/two/sync.yaml"
    lines = [line for line in sync.read_text().splitlines() if not line.startswith("  LICENSE:")]
    sync.write_text("\n".join(lines) + "\n")

    result = catalog.build(root, catalog.load_config(root))

    notices = catalog.render_notices(root, catalog.load_config(root), result.mirrors)
    assert notices.count("### MIT") == 2  # two different texts, two notices


def test_envless_languages_matches_pre_commit_when_available() -> None:
    pytest.importorskip("pre_commit")
    from pre_commit.all_languages import languages

    without_env = {name for name, language in languages.items() if language.ENVIRONMENT_DIR is None}

    envless = catalog.envless_languages()
    assert without_env <= envless
    assert {"system", "fail", "pygrep", "docker_image", "unsupported_script"} <= envless
    assert "python" not in envless and "node" not in envless


def test_build_without_any_source_is_an_error(root: Path) -> None:
    result = catalog.build(root, catalog.load_config(root))

    assert any("no .pre-commit-hooks.yaml found" in error for error in result.errors)
