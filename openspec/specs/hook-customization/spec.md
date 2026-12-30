# hook-customization Specification

## Purpose

Gives advanced users control over individual hooks, during setup and later, without adding decisions to the common flow.

## Requirements

### Requirement: Settings on demand
The interface SHALL open a hook's settings from the hooks screen with one key, in a new setup and in an existing configuration alike. The common flow SHALL never require opening them.

#### Scenario: Setup without adjustments
- **WHEN** the user finishes a setup without opening any settings
- **THEN** every hook keeps its suggested values

#### Scenario: Adjusted hook
- **WHEN** a hook differs from its suggested values
- **THEN** the list marks it as adjusted and its settings offer to restore the suggestion

### Requirement: Only applicable settings
The settings SHALL show only what applies to the hook, reading current values from the configuration.

#### Scenario: Hook without a pinned tool
- **WHEN** the user opens a hook that installs no tool of its own
- **THEN** the tool version is not offered

### Requirement: Choice of when a hook runs
The CLI SHALL let the user choose among the stages the catalog approves for the hook and SHALL mark the suggested one. A hook without approved alternatives SHALL show its stage as fixed.

#### Scenario: Hook with alternatives
- **WHEN** `typescript` is approved for `pre-commit` and `pre-push` and the user picks `pre-push`
- **THEN** the configuration runs it on push and installs that Git hook type

#### Scenario: Hook that is only effective in one stage
- **WHEN** the user asks to run `gitleaks` on push
- **THEN** the CLI refuses and explains that the stage is not approved for this hook

#### Scenario: Stage set by hand
- **WHEN** the configuration already has a stage that is not approved
- **THEN** the CLI keeps it and shows a warning

### Requirement: Minimum coverage
The CLI SHALL ask for the minimum coverage of a project's stack once and apply it to every hook of that stack in the project. The value MUST be a whole number from 0 to 100.

#### Scenario: Python at 90
- **WHEN** the user sets 90 for Python in the `strict` level
- **THEN** both the test hook and the changed-lines hook require 90

#### Scenario: Two projects of the same stack
- **WHEN** `api` and `worker` are Python projects and the user sets 90 for `api`
- **THEN** `worker` keeps its own minimum

#### Scenario: Minimum kept in the project
- **WHEN** the stack keeps its total minimum in the project's own files
- **THEN** the CLI says which file to change and does not edit it

### Requirement: Tool version
The CLI SHALL let the user fix the version of a hook's tool when the hook has exactly one pinned dependency. Selected hooks of the project that share that same dependency SHALL change together.

#### Scenario: Ruff fixed
- **WHEN** the user fixes the version of `ruff-check` and `ruff-format` is selected with the same dependency
- **THEN** both use the chosen version and the CLI says they stop following the catalog

#### Scenario: Inexact version
- **WHEN** the user enters a range such as `>=0.17`
- **THEN** the CLI refuses it and asks for an exact version

### Requirement: Arguments and ignored files
The CLI SHALL let the user replace a hook's arguments, starting from the ones in effect, and set a pattern of ignored files. Invalid values SHALL be refused before the review.

#### Scenario: Argument with a space
- **WHEN** the user enters a quoted argument that contains a space
- **THEN** it is stored as a single argument

#### Scenario: Invalid pattern
- **WHEN** the ignored files pattern is not a valid regular expression
- **THEN** the CLI shows the error and keeps the previous value

### Requirement: Settings from the command line
The `edit` command SHALL accept every setting for a hook named by alias or id, with its project when it is not at the root, and restoring the suggestion.

#### Scenario: Ambiguous id
- **WHEN** `edit task-run` runs and two hooks have that id
- **THEN** it exits with an error that lists their aliases
