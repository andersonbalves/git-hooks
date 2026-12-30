# Spec Delta

## MODIFIED Requirements

### Requirement: Suggested selection
The CLI SHALL preselect the hooks of the detected profiles up to the chosen level, with `default` as the suggested level. A later entry with the same alias, or the same id without an alias, SHALL replace the earlier one.

#### Scenario: Strict replaces the default tests
- **WHEN** the user picks `strict` in a Python project
- **THEN** `tests-python` appears once, with the coverage arguments

#### Scenario: Condition not met
- **WHEN** a hook's preselection conditions do not match the files of the repository
- **THEN** the hook is listed but not selected, with the reason

#### Scenario: Hook already configured from another repository
- **WHEN** the configuration has a hook with the same id from another repository
- **THEN** the suggestion is listed but not selected, with the reason

#### Scenario: Formatting or coverage tool not in the build
- **WHEN** the level recommends a formatting or coverage hook whose tool was not found in the build
- **THEN** the hook is selected and the list says what will be added

#### Scenario: Linter not in the build
- **WHEN** a linter hook needs a tool that was not found in the build
- **THEN** the hook is listed but not selected, saying what it would add

#### Scenario: Linter already in the build
- **WHEN** the build already declares the linter and the level includes its hook
- **THEN** the hook is selected

### Requirement: Review before writing
The CLI SHALL show the environment check, the open questions of the chosen profiles and level, and the exact difference in every file, build files included, and SHALL write only after one confirmation.

#### Scenario: User cancels
- **WHEN** the user leaves at the review
- **THEN** no file changes

#### Scenario: Confirmed with prek available
- **WHEN** the user confirms and `prek` meets the minimum version
- **THEN** the CLI writes the configuration and installs the Git hooks

#### Scenario: Build file in the review
- **WHEN** a selected hook adds a tool to the build
- **THEN** the review shows the difference of each build file, and the same confirmation covers it

#### Scenario: Failure while writing
- **WHEN** one of the files cannot be written
- **THEN** the configuration and the build files all stay as they were
