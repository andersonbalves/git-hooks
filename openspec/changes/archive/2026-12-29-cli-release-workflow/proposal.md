# Proposal

> **Update (Node port).** This change was first built in Rust under `cli/`. Commit
> `027878c` replaced that tool with the Node version in `cli-node/`, which keeps the
> same layers and behavior. The Rust paths and `cargo` commands below are historical:
> read `cli/src/<layer>/<file>.rs` as the matching module in `cli-node/src/<layer>/`,
> `cli/` in the guard rules as `cli-node/`, and `cargo test` as `task test`.
> The specs describe the current behavior.

## Why

Consumer repositories import this catalog by pinning an immutable `rev` tag, and this repository intentionally runs without any server-side CI/CD pipeline. Managing branch creation, atomic per-hook/mirror history, pull requests, `CHANGELOG.md`, and release tags manually across dozens of upstream mirrors and authored `originals` hooks is error-prone and risks inconsistent changelogs or multi-mirror commits slipping onto `main`.

## What Changes

- **BREAKING**: Remove `UpdateAllOutdated` (`ctrl-u` in the TUI) and multi-target/unfiltered batch updates in `harness-tui update`, since multi-mirror edits violate the single-unit-per-commit invariant.
- Replace `UpdateSelected` (`ctrl-a`) in the TUI with `ctrl-b` (`bump` / headless `harness-tui bump <selector>`), using a fast-path preview (auto-checking upstream when unchecked, jumping directly to the recommended target preview with pin bumps, exact commit message preview, and an inline key to switch to an older tag) that ensures a `feat/YYYYMMDD` branch, updates, rebuilds, verifies, and commits atomically.
- Route every catalog-affecting CLI/TUI mutation (`bump`, `add`, `remove`, `enable`, `disable`, `edit`, hook `toggle`) through automated `feat/YYYYMMDD` branch management and standardized Conventional Commit generation, plus add `harness-tui commit` (headless and TUI command palette) to build, verify, infer/validate the single changed unit, and commit two-step edits (`originals/` + `runners/` changes or manual `pins` configuration).
- Enhance TUI branch awareness and safety with a live title-bar batch indicator (`feat/YYYYMMDD (+N commits)` plus open PR badge when present) and a command-palette `Undo last catalog commit` action that resets only unpushed catalog commits after confirmation.
- Add **Finalize branch** (TUI command palette + headless `harness-tui pr`) with a scrollable preview and idempotent execution: pushes the `feat/*` branch and creates—or updates via `gh pr edit` if already open—a standardized Pull Request targeting `main` without touching `CHANGELOG.md` yet (preventing parallel PR conflicts).
- Add **Generate Release** (TUI command palette + headless `harness-tui release`) using CalVer `vYYYY.MM.DD.N` (`N` starting at `1`) and **Mode 4B** merge-commit workflow: lists open PRs targeting `main`, checks conflict-free mergeability, computes the exact CalVer tag against `main`, previews the rendered `CHANGELOG.md` section and release notes, pushes `chore(release): vYYYY.MM.DD.N` updating `CHANGELOG.md` to the PR branch, approves (when authored by another user) and merges with `--merge --delete-branch --match-head-commit`, and creates the tag + GitHub Release Notes on `main`.
- Add a standalone, pure-stdlib Python validator in `runners/` wired into `.pre-commit-config.yaml` (`pre-commit` and `commit-msg` stages) that enforces at most one catalog source unit (`<cat>/<org>/<repo>` or `<cat>/originals`) per commit and strict `feat|fix(mirror|originals): ...` / `chore(release): vYYYY.MM.DD.N` commit messages—isolated from the Rust CLI so a CLI bug cannot bypass repository invariants, while allowing bulk generated-output rebuilds when `cli/` or `catalog.yaml` changes.

## Capabilities

### New Capabilities
- `catalog-commit-guard`: Independent Python `pre-commit` and `commit-msg` gate enforcing single-unit isolation across mirrors and `originals`, protecting generated outputs from ad-hoc edits while permitting generator (`cli/` / `catalog.yaml`) rebuilds, and enforcing standardized catalog and release commit message grammar.
- `release-workflow`: Trunk-based Git and GitHub release lifecycle in `harness-tui` (both TUI and headless subcommands): `feat/YYYYMMDD` branch lifecycle, atomic catalog commits (`bump`, `commit`, and catalog mutations), TUI batch indicator and safe local undo, idempotent PR creation/updating (`pr`), and Mode 4B CalVer `vYYYY.MM.DD.N` release generation (`release`) with `CHANGELOG.md` and GitHub Release Notes.

### Modified Capabilities
<!-- None: no prior capability specs exist in openspec/specs/. -->

## Impact

- **Rust CLI & TUI (`cli/`)**: New Git infrastructure adapter (`cli/src/infra/git.rs`) and extended GitHub PR/Release adapter (`cli/src/infra/github.rs`); new application workflows (`bump`, `commit`, `pr`, `release`, `undo`, changelog/PR rendering); updated subcommands in `cli/src/main.rs`; updated keybindings, overlays, title bar, and command palette in `cli/src/tui/`.
- **Python Runners & Gates (`runners/`, `tests/`, `pyproject.toml`, `.pre-commit-config.yaml`)**: New pure-stdlib script (e.g., `harness-catalog-commit-guard`) registered in `pyproject.toml` and wired into `.pre-commit-config.yaml` on `pre-commit` and `commit-msg`, with unit tests in `tests/`.
- **Repository Documentation & Artifacts**: `README.md` (documenting CalVer `vYYYY.MM.DD.N` tags for consumers), `cli/README.md` (new commands, shortcuts, and release workflow), and `CHANGELOG.md` (created on first release and maintained automatically).
