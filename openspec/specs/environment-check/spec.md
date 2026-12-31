# environment-check Specification

## Purpose

Tells users what is missing on their machine before a commit fails, and keeps hooks from downloading runtimes from the internet in closed networks.

## Requirements

### Requirement: Prek check
The CLI SHALL verify that `prek` is available and meets the minimum version the catalog declares. It SHALL NOT install or update it.

#### Scenario: Prek missing
- **WHEN** `prek` is not on the machine and the user confirms a setup
- **THEN** the CLI writes the configuration, does not install the Git hooks, and says how to install `prek` and what to run next

#### Scenario: Prek too old
- **WHEN** the installed version is lower than the minimum
- **THEN** the CLI shows both versions, asks for an update and does not install the Git hooks

### Requirement: Runtime check
The CLI SHALL check the runtime of every selected hook and name the hooks that need each missing one. A missing runtime SHALL be a warning, not a block.

#### Scenario: Go missing
- **WHEN** `gitleaks` is selected and Go is not available
- **THEN** the review warns that `gitleaks` needs Go

#### Scenario: Runtime nobody needs
- **WHEN** no selected hook uses Node
- **THEN** the CLI does not mention Node

### Requirement: Project command check
The CLI SHALL check that the commands called by the selected hooks exist, on the machine or in the folder of their project.

#### Scenario: Missing Maven wrapper
- **WHEN** `tests-maven` calls `./mvnw` and the file does not exist
- **THEN** the review warns that `tests-maven` needs it

### Requirement: Hook type check
The CLI SHALL warn when a configured hook runs in a Git hook type that the root configuration does not install, because `prek` reads that list only from the root.

#### Scenario: Type declared only in a project
- **WHEN** only `api` declares the push hook type
- **THEN** `doctor` names the hooks that never run and how to fix the root configuration

#### Scenario: Stage that comes from the file
- **WHEN** neither a hook nor the catalog names a stage, `default_stages` is `pre-push` and only `pre-commit` is installed
- **THEN** `doctor` says that the hook never runs

### Requirement: Standalone report
A `doctor` command SHALL run the same checks on the configured hooks without writing anything, and exit with code 1 when something is missing.

#### Scenario: Everything available
- **WHEN** `prek`, the runtimes and the commands are available
- **THEN** `doctor` reports them and exits with code 0

### Requirement: Build tool check
The CLI SHALL warn when a configured hook depends on an addition to the build that is no longer there, naming the hook, the file and how to restore it.

#### Scenario: Addition deleted
- **WHEN** someone deleted what `format-gradle` had added to the build
- **THEN** `doctor` names the hook and the file, and exits with code 1

#### Scenario: Addition damaged
- **WHEN** an addition lost its tool and the comments that delimit it are damaged
- **THEN** `doctor` names the hook, the file and what to repair, and exits with code 1

#### Scenario: Tool configured by the project
- **WHEN** the hook uses a tool that the project itself declares
- **THEN** `doctor` does not report it
