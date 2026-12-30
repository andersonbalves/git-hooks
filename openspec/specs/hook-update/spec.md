# hook-update Specification

## Purpose

Keeps a configured repository on the current catalog release, including the cases where changing the revision alone would fail or miss new recommendations.

## Requirements

### Requirement: Move to a newer release
The CLI SHALL move the configuration to the newest catalog release, or to a given revision, comparing release tags by their numeric parts and showing the difference before writing.

#### Scenario: Numeric order
- **WHEN** the configuration uses `v2026.12.21.3` and the catalog has `v2026.12.21.10`
- **THEN** the CLI offers `v2026.12.21.10`

#### Scenario: Already current
- **WHEN** the configuration uses the newest release
- **THEN** the CLI says so and writes nothing

#### Scenario: Several projects
- **WHEN** the repository has configurations at the root, `api` and `web`
- **THEN** all of them move to the target release in the same operation, even if they started at different ones

#### Scenario: Catalog unreachable
- **WHEN** the catalog cannot be read
- **THEN** `update` fails with the Git error, and the interface still allows edits at the configured revision when it is available

### Requirement: Update offered in the interface
When a newer release exists, the hooks screen SHALL offer the update in one line, without blocking edits.

#### Scenario: User ignores the offer
- **WHEN** the user edits hooks without accepting the update
- **THEN** the configured release does not change

#### Scenario: Configured at a commit
- **WHEN** the configuration uses a commit id, which has no order among the releases
- **THEN** the interface offers no update, and `update` still moves to the newest release when asked

### Requirement: Hooks that no longer exist
When a configured hook is missing from the target release, the CLI SHALL name it and require a decision before writing.

#### Scenario: In the interface
- **WHEN** the target release has no `bar` and the configuration uses it
- **THEN** the user chooses between removing `bar` and cancelling the update

#### Scenario: Update cancelled
- **WHEN** the user cancels and the target release also changes recommendations
- **THEN** the selection and every setting stay as they were

#### Scenario: From the command line
- **WHEN** `update --yes` finds a missing hook without `--drop-missing`
- **THEN** it exits with an error that names the hook and writes nothing

### Requirement: Only new suggestions
The CLI SHALL suggest the hooks that the detected profiles recommend in the target release and did not recommend in the configured one, unselected and with their level.

#### Scenario: Hook declined before
- **WHEN** a hook was already recommended in the configured release and is not in the configuration
- **THEN** the update does not suggest it

#### Scenario: Configured release without recommendations
- **WHEN** the configured release does not publish the hooks catalog
- **THEN** the update proceeds and says that new hooks cannot be compared

### Requirement: New projects are reported
The CLI SHALL report projects that were detected and have no configuration, without configuring them on its own.

#### Scenario: Project added after the setup
- **WHEN** a configured repository gains `worker/pyproject.toml`
- **THEN** the interface and `update` name `worker` as not configured

### Requirement: Recommended values follow the release
An entry identical to its recommendation in the configured release SHALL change to the recommendation of the target release. An entry adjusted by the user SHALL be kept.

#### Scenario: Adjusted arguments
- **WHEN** the recommended arguments change and the user had adjusted that hook
- **THEN** the hook keeps the user's arguments and the CLI reports the new recommendation

### Requirement: Fixed tool versions are reported
The update SHALL list the hooks whose tool version the user fixed, with the version of the target release, and keep them.

#### Scenario: Ruff behind the catalog
- **WHEN** `ruff-check` is fixed at an older version than the target release uses
- **THEN** the update shows both versions and keeps the fixed one

#### Scenario: Update accepted in the interface
- **WHEN** the update keeps fixed versions or adjusted hooks
- **THEN** the review lists all of them before anything is written
