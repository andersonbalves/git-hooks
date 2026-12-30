# Design

> **Update (Node port).** This change was first built in Rust under `cli/`. Commit
> `027878c` replaced that tool with the Node version in `cli-node/`, which keeps the
> same layers and behavior. The Rust paths and `cargo` commands below are historical:
> read `cli/src/<layer>/<file>.rs` as the matching module in `cli-node/src/<layer>/`,
> `cli/` in the guard rules as `cli-node/`, and `cargo test` as `task test`.
> The specs describe the current behavior.

## Context

`harness-tui` (`cli/`) already owns the catalog manifest (`mirrors.yaml`), per-mirror locks (`sync.lock.yaml`), generated outputs (`.pre-commit-hooks.yaml`, `docs/HOOKS.md`, `THIRD_PARTY_NOTICES.md`, skill catalog copy, and per-mirror `README.md`), verification, and TUI state. Its architecture strictly separates pure logic (`domain/`), side-effect traits (`infra/`), testable use cases (`app/`), and front ends (`headless/`, `tui/`). Meanwhile, `runners/` hosts pure-stdlib Python scripts (`dependencies = []` in `pyproject.toml`), and `.pre-commit-config.yaml` dogfoods `catalog-build-check` (`harness-tui verify`) alongside `commitizen` (`cz check`). See `proposal.md` for motivation and scope.

## Goals / Non-Goals

**Goals:**
- Keep `domain/` and `app/` 100% unit-testable offline via trait abstractions (`GitOps` and extended `GitHubApi`) without touching network or real GitHub repositories in `cargo test`.
- Keep the Python commit guard pure-stdlib (`dependencies = []`) and completely decoupled from `cli/` so CLI bugs cannot bypass commit rules.
- Share one canonical commit grammar between the Rust generator/changelog parser and the Python `commit-msg` validator.
- Preserve smooth TUI responsiveness (background worker threads via `run_op`, pure `views.rs`, keyboard-first previews).

**Non-Goals:**
- Server-side CI/CD pipelines (GitHub Actions, webhooks, bots).
- Automated merge conflict resolution when two branches touch the same mirror.
- Semantic Versioning inference for upstream hook changes.

## Decisions

### 1. CalVer `vYYYY.MM.DD.N` + Merge Commit + Mode 4B Release Lifecycle
- **Choice**: Releases use `vYYYY.MM.DD.N` (`N` starting at `1` per UTC/local release date on `main`, zero-padded month/day: e.g., `v2026.12.02.1`). `Finalize branch` (`harness-tui pr`) only pushes `feat/*` and creates/updates the PR without touching `CHANGELOG.md`. `Generate Release` (`harness-tui release`) checks out the PR branch, commits `CHANGELOG.md` (`chore(release): vYYYY.MM.DD.N`), pushes, merges via `gh pr merge --merge --delete-branch --match-head-commit <sha>`, tags the resulting merge commit on `main`, and creates the GitHub Release.
- **Rationale**:
  - CalVer avoids meaningless SemVer major bumps in a multi-ecosystem catalog while giving consumers immediate visibility into snapshot freshness.
  - Merge commits preserve every atomic mirror/`originals` commit in `main` (`git blame` and per-directory `git log` stay exact), whereas squash merge would collapse them.
  - Deferring `CHANGELOG.md` to `Generate Release` (Mode 4B) respects branch protection on `main` (no direct pushes to `main`) while preventing `CHANGELOG.md` conflicts and stale version numbers across open PRs.
- **Alternatives considered**:
  - *Squash merge*: Discarded because per-mirror commit history on `main` is lost.
  - *Writing `CHANGELOG.md` during `Finalize branch`*: Discarded because opening two PRs or merging on the next day immediately causes conflicts or date mismatches.
  - *Direct commit to `main` after PR merge (Mode 4A)*: Discarded because corporate GitHub branch protection typically blocks direct pushes to `main`.

### 2. Pure-Stdlib Python Commit Guard (`runners/catalog_commit_guard.py`)
- **Choice**: Implement `harness-catalog-commit-guard` in `runners/catalog_commit_guard.py` using only the Python standard library, exposing two modes (`--stage pre-commit` and `--stage commit-msg`) wired into `.pre-commit-config.yaml`.
- **File classification**:
  - *Catalog Source Units*:
    - Mirror unit `mirror:<org>/<repo>`: changes inside a mirror block `<org>/<repo>:` of `mirrors.yaml` (detected by comparing `HEAD:mirrors.yaml` and staged `:mirrors.yaml` via an indentation-aware block splitter) and non-generated files under `pre_commit_hooks/<cat>/<org>/<repo>/` (everything except `README.md`).
    - Originals unit `originals:<cat>`: `pre_commit_hooks/<cat>/originals/.pre-commit-hooks.yaml`, top-level `disabled_hooks` in `mirrors.yaml` (mapped to their `<cat>/originals` owner by reading the staged `.pre-commit-hooks.yaml` files), and associated scripts under `runners/` (excluding `catalog.py` and `catalog_commit_guard.py`).
  - *Derived Outputs*: `.pre-commit-hooks.yaml`, `docs/HOOKS.md`, `.agents/skills/pre-commit-harness/references/catalog.md`, `THIRD_PARTY_NOTICES.md`, and `pre_commit_hooks/*/*/*/README.md`.
  - *Generator / Global Config*: `cli/**`, `catalog.yaml` and the global settings of `mirrors.yaml`.
  - Renames count as a deletion plus an addition (`git diff --no-renames`), so a move cannot hide the unit it left.
  - *Release File*: `CHANGELOG.md`.
- **Enforcement rules**:
  1. If `>= 1` Catalog Source Unit is staged: must be **exact count == 1**, only Derived Outputs may accompany it, and `commit-msg` must match the unit's `feat|fix(mirror|originals): ...` pattern.
  2. If `0` Catalog Source Units are staged and Derived Outputs are staged: a *Generator / Global Config* change must also be staged (legitimate generator rebuild); otherwise fail.
  3. If `CHANGELOG.md` is staged alone: `commit-msg` must match `^chore\(release\): v\d{4}\.\d{2}\.\d{2}\.[1-9]\d*$`.
- **Rationale**: Keeps `pyproject.toml` runtime dependencies empty and never calls `harness-tui`, satisfying defense-in-depth while allowing `cli/` template improvements that touch all 30+ mirror `README.md` files at once.

### 3. Canonical Commit Grammar & Changelog Parser (`cli/src/domain/release.rs`)
- **Choice**: Define structured `CatalogCommit` variants that both format commit messages and parse commit subjects back into categorized PR / `CHANGELOG.md` / Release Notes sections:
  - `feat(mirror): add <org>/<repo>@<ref>`
  - `feat(mirror): bump <org>/<repo> from <old_ref> to <new_ref>`
  - `feat(mirror): remove <org>/<repo>`
  - `feat(mirror): enable <org>/<repo>@<ref>`
  - `feat(mirror): disable <org>/<repo>`
  - `fix(mirror): configure <org>/<repo> (<detail>)`
  - `feat(originals): add <hook_id> in <category>`
  - `feat(originals): update <category>/<target>`
  - `feat(originals): remove <hook_id> from <category>`
  - `fix(originals): <category> - <summary>`
  - `chore(release): vYYYY.MM.DD.N`
- **Rationale**: Every template is 100% valid under `commitizen` (`cz_conventional_commits`), deterministic to validate in Python, and lossless to group into **Mirrors (Added / Updated / Removed / Configured)**, **Originals**, and **Tooling / Internal** (for any `feat(cli)` / `fix(cli)` commits on a branch) when building PR descriptions and `CHANGELOG.md`.

### 4. `GitOps` Trait + Extended `GitHubApi` in `cli/src/infra/`
- **Choice**:
  - Introduce `cli/src/infra/git.rs` (`GitOps` trait + `GitCli` implementation via `process::run`) encapsulating: current branch, dirty check, ahead count vs `origin/main` (or `main`), unpushed-HEAD check, checkout/create `feat/YYYYMMDD` from `main`, stage paths + commit, reset `HEAD~1`, push `-u origin <branch>`, fetch/checkout/pull `main`, list `vYYYY.MM.DD.*` tags, and commit log between refs.
  - Extend `GitHubApi` (`cli/src/infra/github.rs`) with PR & release operations via `gh`: `viewer_login`, `open_prs(base)`, `find_pr_for_branch(head)`, `create_pr`, `edit_pr`, `pr_mergeability`, `approve_pr`, `merge_pr_with_head_guard`, and `create_release`.
- **Rationale**: Reuses the existing `process::run` non-interactive `gh`/`git` execution (`GH_PROMPT_DISABLED=1`, `GIT_TERMINAL_PROMPT=0`, `LC_ALL=C`) and allows complete `FakeGit` + `FakeGitHub` testing in `cli/src/app/`.

### 5. TUI Ergonomics & Subcommand Symmetry
- **Choice**:
  - **CLI subcommands**:
    - `harness-tui bump <selector> [--to REF] [--dry-run] [--skip-pins] [--yes]` (replaces `update`; single selector required).
    - `harness-tui commit [-m SUMMARY] [--yes]` (runs `build` + `verify`, infers the single changed unit against `HEAD`, ensures `feat/YYYYMMDD`, commits).
    - `harness-tui pr [--dry-run] [--yes]` (previews PR title/body, pushes `feat/*`, creates or updates open PR).
    - `harness-tui release [--pr NUMBER] [--dry-run] [--yes]` (Mode 4B CalVer release).
  - **TUI (`cli/src/tui/`)**:
    - Remove `Action::UpdateAllOutdated` (`ctrl-u`); rename/rebind `UpdateSelected` to `Action::BumpSelected` (`ctrl-b`).
    - Palette-only actions (`key()` returns `""`, hidden from footer, searchable in `ctrl-p`): `CommitCatalogChange`, `UndoLastCommit`, `FinalizeBranch`, `GenerateRelease`.
    - `ctrl-b` fast-path: if selected mirror lacks check status, spawns check + transitions directly into `WizardStep::Preview` for the recommended target, displaying proposed pin changes and the exact commit message; pressing `v` swaps to `WizardStep::Target` for manual tag selection.
    - Title bar (`views.rs`): appends `(+N commits)` (and `· PR #M` when cached/known) next to `feat/*`.
    - Scrollable preview confirmation overlay (`ConfirmPreview`) for `FinalizeBranch` and `GenerateRelease` so users inspect the full PR markdown or `CHANGELOG.md` entry before pressing `Enter`.

## Risks / Trade-offs

- **[GitHub forbids approving one's own PR]** → `Generate Release` checks `viewer_login()` against the PR author and calls `approve_pr` only when they differ, proceeding directly to `gh pr merge` when self-releasing.
- **[Branch protection with "Dismiss stale pull request approvals when new commits are pushed"]** → Because Mode 4B pushes `chore(release): vYYYY.MM.DD.N` immediately before `gh pr merge`, repositories requiring a *separate* human approval with dismiss-on-push enabled would invalidate prior approval. Mitigation: document recommended branch protection settings in `cli/README.md` (or run `Generate Release` as the approving reviewer so approval happens *after* step 4's push, which our step order already does: push changelog commit → approve if `author != viewer` → merge!).
- **[GitHub computes mergeability asynchronously, so a just-pushed PR reports `UNKNOWN`]** → `release` asks again a few times and refuses while it is still unknown, before the changelog commit is pushed.
- **[Upstream mirror adds a new unpinned hook during `add` or `bump`]** → `verify` fails before commit. Mitigation: `add`/`bump` switches to `feat/YYYYMMDD` first, writes the synced files, leaves them uncommitted with a clear diagnostic, and lets the user set `pins` and finish with `harness-tui commit` (or palette `Commit catalog change`).
- **[Dirty working tree before one-shot TUI action]** → Pre-flight check refuses one-shot mutations when `git status --porcelain` is non-empty, preventing accidental inclusion of unrelated edits.

## Migration Plan

1. Implement and land `cli-release-workflow` itself via a normal `feat(cli): ...` branch/PR (since `cli/` changes do not trigger mirror/originals commit templates, and tests validate both the Python guard and Rust workflows).
2. Wire `catalog-commit-guard` into `.pre-commit-config.yaml` (`pre-commit` and `commit-msg` stages, placed before `commitizen`).
3. Update `README.md` (`rev: vYYYY.MM.DD.N` examples) and `cli/README.md` (workflow, commands, TUI shortcuts, branch protection note).
4. On the first `Generate Release`, `CHANGELOG.md` is initialized automatically if absent; subsequent releases prepend the new `## [vYYYY.MM.DD.N] - YYYY-MM-DD` section below the file header.
