# catalog-commit-guard Specification

## Purpose

Enforces repository commit hygiene independently of the catalog CLI by validating staged file boundaries and commit message formats for mirrors, authored original hooks, generated catalog outputs, and releases.

## Requirements

### Requirement: Single catalog source unit per commit
The commit guard MUST reject any commit whose staged diff modifies more than one catalog source unit, where a unit is either one mirror (`<category>/<org>/<repo>` in `pre_commit_hooks/` plus its entry in `config/mirrors.yaml`) or one originals category (`pre_commit_hooks/<category>/originals/` plus its `disabled_hooks` in `config/mirrors.yaml` and associated runner scripts). A renamed or moved file MUST count as a change to both its old and its new path.

#### Scenario: Commit modifies a single mirror
- **WHEN** a commit stages changes only for `astral-sh/ruff-pre-commit` in `config/mirrors.yaml`, its `pre_commit_hooks/python/astral-sh/ruff-pre-commit/` files, and regenerated catalog outputs
- **THEN** the pre-commit guard allows the staged file set

#### Scenario: Commit modifies two mirrors together
- **WHEN** a commit stages source changes for both `astral-sh/ruff-pre-commit` and `gitleaks/gitleaks`
- **THEN** the pre-commit guard fails with an error naming the multiple catalog units detected

#### Scenario: File moved from one mirror to another
- **WHEN** a commit stages a file renamed from the `gitleaks/gitleaks` directory to the `astral-sh/ruff-pre-commit` directory
- **THEN** the pre-commit guard fails with an error naming both catalog units

#### Scenario: Commit mixes mirror and originals changes
- **WHEN** a commit stages changes to a mirror entry and to `pre_commit_hooks/commons/originals/.pre-commit-hooks.yaml`
- **THEN** the pre-commit guard fails and instructs committing each unit separately

### Requirement: Catalog source commits isolated from non-catalog files
When a commit modifies any catalog source unit, the commit guard MUST reject the commit if unrelated non-catalog paths (such as `cli-node/`, `openspec/`, or repository root configs unrelated to the unit) are staged in the same commit.

#### Scenario: Catalog change mixed with CLI source edit
- **WHEN** a commit stages both a mirror update in `config/mirrors.yaml` and a TypeScript file under `cli-node/src/`
- **THEN** the pre-commit guard rejects the commit due to mixed catalog and tooling changes

### Requirement: Generated catalog outputs protected from ad-hoc edits
When generated catalog outputs (`.pre-commit-hooks.yaml`, `docs/HOOKS.md`, `THIRD_PARTY_NOTICES.md`, `config/generated/`, the optional `skill_catalog_output` of `config/catalog.yaml`, or per-mirror `README.md` files) are staged without any catalog source unit change, the commit guard MUST allow the commit only if the generator or global configuration (`cli-node/`, or `catalog.yaml`, `recommendations.yaml` or the global settings of `mirrors.yaml` in `config/`) is also changed in the staged diff.

#### Scenario: Generator change rebuilds all per-mirror READMEs
- **WHEN** a commit modifies `cli-node/` rendering logic and stages regenerated `pre_commit_hooks/*/*/*/README.md` and `THIRD_PARTY_NOTICES.md` without changing `config/mirrors.yaml` or `sync.lock.yaml`
- **THEN** the pre-commit guard permits the commit without flagging multiple mirror folders

#### Scenario: Global mirror settings rebuild the outputs
- **WHEN** a commit changes only the global settings of `config/mirrors.yaml` (such as `default_ref`) and stages the regenerated outputs
- **THEN** the pre-commit guard permits the commit

#### Scenario: Manual edit to generated manifest alone
- **WHEN** a commit stages `.pre-commit-hooks.yaml` or `THIRD_PARTY_NOTICES.md` with neither a catalog source unit change nor a `cli-node/`, `config/catalog.yaml`, `config/recommendations.yaml` or `config/mirrors.yaml` global settings change
- **THEN** the pre-commit guard rejects the commit as an unauthorized edit to generated outputs

#### Scenario: Recommendations rebuild the hooks catalog
- **WHEN** a commit changes `config/recommendations.yaml` and stages the regenerated `config/generated/hooks-catalog.json`
- **THEN** the pre-commit guard permits the commit

### Requirement: Standardized commit message grammar for catalog and release commits
During the `commit-msg` stage, the commit guard MUST require catalog source commits to match the standardized `feat(mirror): ...`, `fix(mirror): ...`, `feat(originals): ...`, or `fix(originals): ...` templates referencing the exact staged unit, and MUST require `CHANGELOG.md`-only release commits to match `chore(release): vYYYY.MM.DD.N`.

#### Scenario: Mirror bump commit with matching standardized message
- **WHEN** `astral-sh/ruff-pre-commit` ref changes from `v0.17.6` to `v0.18.0` and the commit message is `feat(mirror): bump astral-sh/ruff-pre-commit from v0.17.6 to v0.18.0`
- **THEN** the `commit-msg` guard accepts the commit message

#### Scenario: Catalog commit with free-form conventional commit message
- **WHEN** `astral-sh/ruff-pre-commit` is updated and the commit message is `feat: update ruff`
- **THEN** the `commit-msg` guard rejects the commit and prints the expected message pattern for that unit

#### Scenario: Non-catalog commit uses standard Conventional Commits
- **WHEN** a commit modifies only `cli-node/` or `tests/` with message `feat(cli): add release preview scroll`
- **THEN** the `commit-msg` guard allows the commit without enforcing mirror or originals templates

#### Scenario: Release changelog commit matches CalVer format
- **WHEN** a commit stages `CHANGELOG.md` with message `chore(release): v2026.12.02.1`
- **THEN** the `commit-msg` guard accepts the commit message

### Requirement: Validator implemented independently from the catalog CLI
The commit guard MUST execute without invoking the `harness-tui` binary so that defects in the CLI cannot bypass commit boundary or commit message enforcement.

#### Scenario: Guard validates staged diff without CLI binary
- **WHEN** `git commit` runs the repository pre-commit and commit-msg hooks
- **THEN** the commit guard inspects Git staged state and commit message directly without calling `harness-tui`

### Requirement: Relocated mirror manifest
When the mirror manifest moves between the repository root and `config/`, the commit guard MUST compare the content of the two locations, so that only mirrors whose entry changed count as changed.

#### Scenario: Manifest moved without changes
- **WHEN** a commit moves `mirrors.yaml` to `config/mirrors.yaml` with the same entries, together with tooling changes and regenerated outputs
- **THEN** the pre-commit guard detects no mirror change and permits the commit

#### Scenario: Mirror edited during the move
- **WHEN** a commit moves the manifest and changes the `ref` of two mirrors
- **THEN** the pre-commit guard fails with an error naming both mirrors
