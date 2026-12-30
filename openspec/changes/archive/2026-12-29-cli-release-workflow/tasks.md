# Tasks

> **Update (Node port).** This change was first built in Rust under `cli/`. Commit
> `027878c` replaced that tool with the Node version in `cli-node/`, which keeps the
> same layers and behavior. The Rust paths and `cargo` commands below are historical:
> read `cli/src/<layer>/<file>.rs` as the matching module in `cli-node/src/<layer>/`,
> `cli/` in the guard rules as `cli-node/`, and `cargo test` as `task test`.
> The specs describe the current behavior.

## 1. Python Catalog Commit Guard

- [x] 1.1 Implement `runners/catalog_commit_guard.py` (`--stage pre-commit` and `--stage commit-msg`) using pure Python stdlib to enforce single-unit isolation (`mirror:<org>/<repo>` or `originals:<cat>`), protect generated outputs unless `cli/` or `catalog.yaml` is staged, and validate catalog/release commit messages; verify with unit tests via `uv run pytest tests/test_catalog_commit_guard.py`.
- [x] 1.2 Register `harness-catalog-commit-guard` in `pyproject.toml` and wire local `pre-commit` and `commit-msg` hooks in `.pre-commit-config.yaml`; verify hook wiring and test suite via `uv run pytest` and `uv run pre-commit run --all-files`.

## 2. Domain Grammar, CalVer & Changelog Rendering

- [x] 2.1 Create `cli/src/domain/release.rs` with `CatalogCommit` formatting and parsing, CalVer `vYYYY.MM.DD.N` (`N >= 1`) next-version computation, categorized PR body rendering, and `CHANGELOG.md` section prepending/initialization; verify all cases with unit tests via `cargo test --manifest-path cli/Cargo.toml release`.

## 3. Git & GitHub Infrastructure Adapters

- [x] 3.1 Implement `cli/src/infra/git.rs` (`GitOps` trait, `GitCli` subprocess adapter, and `FakeGit` test double) supporting branch/dirty queries, `feat/YYYYMMDD` branch creation and reuse, ahead/unpushed commit checks, staging/committing, `HEAD~1` reset, push, and `main` tag/commit log queries; verify with unit tests via `cargo test --manifest-path cli/Cargo.toml git`.
- [x] 3.2 Extend `GitHubApi`, `GhApi`, and `FakeGitHub` (`cli/src/infra/github.rs` and `cli/src/app/testing.rs`) with viewer login, open PR listing, branch PR lookup, PR create/edit, mergeability inspection, conditional PR approval, `--merge --delete-branch --match-head-commit` merging, and GitHub Release creation; verify JSON parsing and fakes via `cargo test --manifest-path cli/Cargo.toml github`.

## 4. Application Release & Atomic Commit Use Cases

- [x] 4.1 Implement `feat/YYYYMMDD` branch enforcement, dirty-tree pre-flight checks, single-unit diff inference, automatic atomic commits on one-shot mutations (`bump`, `add`, `remove`, `enable`, `disable`, `edit`, hook `toggle`), two-step `commit` (`originals` and manual `pins`), and unpushed-only `undo` in `cli/src/app/`; verify happy and failure paths against `FakeGit` and `FakeGitHub` via `cargo test --manifest-path cli/Cargo.toml`.
- [x] 4.2 Implement idempotent `pr` (`Finalize branch`) and Mode 4B `release` (`Generate Release`) workflows in `cli/src/app/`; verify conflict rejection, self-approval skip, `CHANGELOG.md` commit push, `--match-head-commit` merge, CalVer sequence increment, and local return to `main` via `cargo test --manifest-path cli/Cargo.toml`.

## 5. Headless CLI Subcommands & Documentation

- [x] 5.1 Replace multi-mirror `update` with single-selector `bump`, and add `commit`, `pr`, and `release` subcommands (including `--dry-run` and `--yes`) in `cli/src/main.rs` and `cli/src/headless/`; verify CLI dispatch and argument errors via `cargo test --manifest-path cli/Cargo.toml` and `cargo run --manifest-path cli/Cargo.toml -- --help`.
- [x] 5.2 Document CalVer `rev: vYYYY.MM.DD.N` usage in `README.md` and document the trunk-based workflow, headless commands, TUI shortcuts, palette actions, and branch protection notes in `cli/README.md`; verify formatting and yamllint/ruff/markdown checks pass.

## 6. Interactive TUI Workflow & Ergonomics

- [x] 6.1 Remove `UpdateAllOutdated` (`ctrl-u`), bind `BumpSelected` to `ctrl-b` with fast-path auto-check, commit message preview, and `v` tag-picker switch, and wire palette-only actions (`Commit catalog change`, `Undo last catalog commit`, `Finalize branch`, `Generate Release`) in `cli/src/tui/keys.rs`, `cli/src/tui/state.rs`, and `cli/src/tui/mod.rs`; verify transitions via `cargo test --manifest-path cli/Cargo.toml tui`.
- [x] 6.2 Render the live `feat/* (+N commits)` and open PR badge in `title_bar` plus scrollable markdown preview confirmation modals for `Finalize branch` and `Generate Release` in `cli/src/tui/views.rs`; verify layout rendering via `--dump-frame` and TUI view tests (`cargo test --manifest-path cli/Cargo.toml tui`).

## 7. End-to-End Repository Gate Verification

- [x] 7.1 Run full Rust, Python, and pre-commit verification (`cargo fmt --manifest-path cli/Cargo.toml -- --check`, `cargo clippy --manifest-path cli/Cargo.toml --all-targets -- -D warnings`, `cargo test --manifest-path cli/Cargo.toml`, `uv run pytest`, and `uv run pre-commit run --all-files`) and confirm zero errors or warnings.

## Workflow follow-up

- Archive `cli-release-workflow` once implementation and verification are complete.
