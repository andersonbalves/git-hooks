# release-workflow Specification

## Purpose

Orchestrates trunk-based catalog maintenance, atomic commits, pull request preparation, and CalVer release publishing across both the interactive TUI and headless CLI without requiring a CI/CD server.

## Requirements

### Requirement: Single-target bump replaces batch updates
The CLI and TUI MUST NOT expose an `update all` action that puts several mirrors in one commit (`ctrl-u` or unfiltered multi-mirror `update`) and SHALL instead provide a single-mirror `bump` action (`ctrl-b` in the TUI and `harness-tui bump <selector>` headlessly).

#### Scenario: User invokes bump without a target or with multiple targets
- **WHEN** a user runs `harness-tui bump` without specifying a single mirror selector
- **THEN** the CLI exits with a usage error requiring exactly one mirror

#### Scenario: TUI keybindings omit update all
- **WHEN** the user opens the TUI footer, help overlay, or command palette
- **THEN** `update all` (`ctrl-u`) is absent and `bump` (`ctrl-b`) is bound for the selected mirror

### Requirement: Sequential bump queue
The TUI SHALL provide a bump queue (`ctrl-a`) that lists every outdated mirror for a single review and then bumps the accepted ones in sequence, creating one commit per mirror.

#### Scenario: A mirror in the queue fails
- **WHEN** a mirror cannot be downloaded, verified or committed
- **THEN** the queue stops there, keeps the commits already created, and reports the failure and the mirrors not started

#### Scenario: User stops the queue
- **WHEN** the user presses `esc` while the queue runs
- **THEN** the current mirror is finished and no other mirror is started

### Requirement: Release tab with a suggested next step
The TUI SHALL provide a Release tab showing the commits ahead of `main` and which are not pushed, the open PRs, the next version and its changelog preview, and SHALL run the single next step on `enter` through the existing preview and confirmation.

#### Scenario: Commits are not pushed
- **WHEN** the `feat/*` branch has commits that are not on `origin`
- **THEN** the suggested step is to push and open or update the PR, not to release

### Requirement: Fast-path bump preview with inline tag override
When `ctrl-b` is triggered on a mirror in the TUI, the interface SHALL automatically check upstream if no check result is cached, open directly on the preview for the recommended target showing proposed pin updates and the exact commit message, and allow switching to another upstream tag before confirming.

#### Scenario: Bump on an unchecked mirror with available update
- **WHEN** the user presses `ctrl-b` on an unchecked mirror that has a newer upstream release
- **THEN** the TUI fetches upstream refs and opens the bump preview directly for the recommended tag displaying pin diffs and the generated commit message

#### Scenario: Switching target tag from fast-path preview
- **WHEN** the user presses `v` inside the bump preview overlay
- **THEN** the TUI opens the tag picker so the user can select an alternate upstream ref and return to its preview

### Requirement: Automatic work branch management for catalog commits
Before creating any catalog commit, the CLI and TUI MUST ensure HEAD is on a `feat/*` branch—creating and switching to `feat/YYYYMMDD` from `main` when currently on `main`, reusing the active branch when already on `feat/*`, and aborting one-shot mutations if the working tree has uncommitted changes beforehand. The one exception is `edit`, which SHALL accept pending changes that belong only to the mirror being edited, so that it can finish a deferred `add` or `bump`.

#### Scenario: Starting a bump from clean main
- **WHEN** the user confirms a mirror bump while on a clean `main` branch on `2026-12-02`
- **THEN** the tool creates or checks out `feat/20261202`, applies the bump, rebuilds outputs, verifies the catalog, and commits

#### Scenario: Local main is behind origin
- **WHEN** the user confirms a mutation on a local `main` that is behind `origin/main`
- **THEN** the tool creates the work branch from `origin/main`, changes no file, and asks the user to review the operation again

#### Scenario: Bump fails to download or sync
- **WHEN** a bump fails before the catalog is rebuilt
- **THEN** the tool restores `config/mirrors.yaml` and the mirror's directory, leaving the working tree clean

#### Scenario: Continuing work on an existing feature branch
- **WHEN** the user performs another catalog mutation while already on `feat/20261201`
- **THEN** the tool keeps `feat/20261201` active and appends the new atomic commit to that branch

#### Scenario: One-shot mutation blocked by dirty working tree
- **WHEN** the user triggers a one-shot mutation (`bump`, `add`, `remove`, `enable`, `disable`, or `toggle`) with pre-existing uncommitted changes
- **THEN** the tool aborts before modifying files and instructs committing with `harness-tui commit` or cleaning the working tree first

#### Scenario: Editing the mirror that has the pending changes
- **WHEN** the user edits a mirror and every uncommitted change belongs to that same mirror
- **THEN** the tool applies the edit and commits it together with the pending changes

#### Scenario: Editing a mirror while another unit is pending
- **WHEN** the user edits a mirror and the uncommitted changes belong to another catalog unit or to unrelated files
- **THEN** the tool aborts before modifying files

### Requirement: Standardized commits across one-shot and two-step mutations
One-shot mutations (`bump`, `add` when pins pass verification, `remove`, `enable`, `disable`, `edit`, and hook `toggle`) MUST automatically rebuild, verify, and commit with the standardized message, while two-step edits (`originals` hooks/runners or manual `pins` edits) SHALL be committed via `harness-tui commit` (headless and TUI palette).

#### Scenario: Committing an originals edit via CLI
- **WHEN** a developer edits `pre_commit_hooks/commons/originals/.pre-commit-hooks.yaml` and `runners/diff_coverage.py` and runs `harness-tui commit`
- **THEN** the tool runs `build` and `verify`, ensures a `feat/*` branch, detects `commons/originals` as the single changed unit, and creates the standardized `feat(originals)` or `fix(originals)` commit

#### Scenario: Add mirror requiring manual pins defers commit until valid
- **WHEN** `add` syncs a mirror whose upstream hooks lack required pins so `verify` fails
- **THEN** the tool leaves the mirror staged/uncommitted on `feat/YYYYMMDD` with a hint to configure `pins` and run `harness-tui commit`

### Requirement: Live batch progress in TUI title bar and safe local undo
When on a `feat/*` branch, the TUI title bar SHALL display the count of commits ahead of `main` (plus open PR number when present), and the command palette SHALL provide `Undo last catalog commit` to reset the latest commit only if it has not been pushed to the remote.

#### Scenario: Title bar reflects accumulated commits
- **WHEN** the active branch `feat/20261202` is 3 commits ahead of `main`
- **THEN** the TUI title bar displays `feat/20261202 (+3 commits)` alongside any open PR badge

#### Scenario: Undo blocked for already-pushed commit
- **WHEN** the user selects `Undo last catalog commit` and `HEAD` already exists on the remote tracking branch
- **THEN** the tool refuses to reset and notifies the user that pushed commits cannot be undone via local reset

#### Scenario: Undo succeeds for unpushed commit
- **WHEN** the user confirms `Undo last catalog commit` for an unpushed catalog commit on `feat/20261202`
- **THEN** the tool resets `HEAD~1`, reloads the catalog state in the TUI, and decrements the ahead commit counter

### Requirement: Idempotent branch finalization and Pull Request preview
The `Finalize branch` command palette action and `harness-tui pr` subcommand SHALL display a scrollable preview of the standardized PR title and grouped commit summary, ask for confirmation, push the `feat/*` branch, and either create a new PR targeting `main` or update the existing open PR body without modifying `CHANGELOG.md`.

#### Scenario: Opening a new PR from a feature branch
- **WHEN** the user confirms `Finalize branch` on `feat/20261202` with no existing open PR
- **THEN** the tool pushes `feat/20261202` to `origin` and opens a PR targeting `main` with a standardized title and categorized summary of the branch commits

#### Scenario: Re-running Finalize branch after adding another commit
- **WHEN** an open PR already exists for `feat/20261202` and the user adds one more mirror commit and confirms `Finalize branch`
- **THEN** the tool pushes the new commit and updates the existing PR title/body via GitHub instead of failing

### Requirement: CalVer Mode 4B release generation
`Generate Release` (palette and `harness-tui release`) SHALL list open PRs targeting `main`, verify the chosen PR is conflict-free, compute the next `vYYYY.MM.DD.N` (`N >= 1`) tag on `main`, preview `CHANGELOG.md` and release notes, push `chore(release): vYYYY.MM.DD.N` to the PR branch, merge via `--merge --delete-branch --match-head-commit`, publish the tag and GitHub Release on `main`, and return locally to `main`.

#### Scenario: First release of the day with conflict-free PR
- **WHEN** the user selects an open conflict-free PR on `2026-12-02` with no prior `v2026.12.02.*` tags on `main` and confirms the release preview
- **THEN** the tool commits `CHANGELOG.md` under `## [v2026.12.02.1] - 2026-12-02` to the PR branch, merges the PR into `main` via merge commit deleting the remote `feat/*` branch, creates tag `v2026.12.02.1` and GitHub Release Notes on `main`, and checks out updated `main` locally

#### Scenario: Second release on the same day increments sequence number
- **WHEN** tag `v2026.12.02.1` already exists on `main` and another PR is released on `2026-12-02`
- **THEN** the tool assigns `v2026.12.02.2` for the `CHANGELOG.md` entry, commit message, tag, and GitHub Release

#### Scenario: Conflicting PR blocked from release
- **WHEN** the user selects an open PR whose GitHub mergeability state indicates conflicts with `main`
- **THEN** the tool aborts before pushing a changelog commit or merging and reports the conflict

#### Scenario: Mergeability not known yet
- **WHEN** GitHub has not finished computing whether the selected PR conflicts with `main`
- **THEN** the tool asks again a limited number of times and, if the answer is still unknown, aborts before pushing a changelog commit or merging

#### Scenario: Local PR branch has unpushed commits
- **WHEN** the user confirms a release and the local PR branch has commits that are not on `origin`
- **THEN** the tool aborts before switching branches and keeps those commits untouched

#### Scenario: Retrying after a failed approval or merge
- **WHEN** a previous run pushed `chore(release): vYYYY.MM.DD.N` to the PR branch but the PR was not merged
- **THEN** the retry reuses that version and does not add a duplicate changelog commit

#### Scenario: Merged release was never published
- **WHEN** the newest release merge on `main` has no matching tag
- **THEN** the tool offers to publish its tag and GitHub Release before releasing any other PR
