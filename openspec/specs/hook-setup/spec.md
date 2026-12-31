# hook-setup Specification

## Purpose

Lets a user configure the catalog's hooks in their repository, and change that selection later, without knowing the catalog or the configuration format.

## Requirements

### Requirement: Repository analysis
The CLI SHALL apply the `base` profile to the repository root, and every other profile to each folder where its `detect` patterns match a file, showing which file led to it. Files ignored by Git and folders listed in `.prekignore` SHALL be left out.

#### Scenario: Two stacks at the root
- **WHEN** the root has `pyproject.toml` and `package.json`
- **THEN** the CLI selects `base`, `python` and `node` for the root and names both files

#### Scenario: Projects in subfolders
- **WHEN** the repository has `api/pyproject.toml` and `web/package.json`
- **THEN** the CLI finds the root with `base`, `api` with `python` and `web` with `node`

#### Scenario: Installed packages
- **WHEN** an ignored `node_modules/` holds `package.json` files
- **THEN** the CLI does not treat them as projects

#### Scenario: No known stack
- **WHEN** no profile's file exists in the repository
- **THEN** the CLI suggests only the `base` hooks

#### Scenario: Outside a Git repository
- **WHEN** the CLI runs outside a Git repository
- **THEN** it exits with an error and writes nothing

### Requirement: One configuration per project
In a repository with projects in subfolders, the CLI SHALL write one configuration in each selected project, with the hooks of its stacks, and one at the root. Every configuration SHALL use the same catalog release.

#### Scenario: Two projects
- **WHEN** the user confirms a setup with the projects `api` and `web`
- **THEN** the root, `api` and `web` each get a configuration, and a commit that only touches `web` does not run the tests of `api`

#### Scenario: Push hook only in a project
- **WHEN** only `api` has hooks that run on push
- **THEN** the root configuration also declares the push hook type, so that it is installed

#### Scenario: Write failure
- **WHEN** one of the files cannot be written
- **THEN** the CLI restores the others and reports the error

### Requirement: Projects covered by a parent
A project whose stack was also detected in a parent folder SHALL be listed but not selected, naming the parent.

#### Scenario: Package of a workspace
- **WHEN** both the root and `packages/ui` have a `package.json`
- **THEN** `packages/ui` is listed as covered by the root, and the user can still select it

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

### Requirement: Guided interface
Without a subcommand in a terminal, the CLI SHALL open a guided flow with one decision per screen, no tabs, and the same keys on every screen: arrows move, space selects, enter continues, escape goes back. Every screen SHALL show its keys.

#### Scenario: Repository without a configuration
- **WHEN** the user opens the CLI in a repository without a configuration
- **THEN** it goes through level, hooks and review, in that order

#### Scenario: Repository with a configuration
- **WHEN** the user opens the CLI in a configured repository
- **THEN** it opens at the hooks screen with the configured hooks selected

#### Scenario: Repository with several projects
- **WHEN** more than one project is detected
- **THEN** a projects screen takes the place of the hooks screen, and one key opens the hooks of each project

#### Scenario: Going back
- **WHEN** the user presses escape on the review screen
- **THEN** the hooks screen returns with the selection intact

#### Scenario: No terminal
- **WHEN** the CLI runs without a subcommand and without a terminal
- **THEN** it exits with a usage error that names the equivalent commands

### Requirement: Hook list
The hooks screen SHALL group hooks by when they run, with a short description of each, and SHALL let the user search every hook the catalog exports.

#### Scenario: Hook outside the recommendations
- **WHEN** the user searches for a catalog hook that no detected profile recommends and selects it
- **THEN** it joins the selection

### Requirement: Other hooks for the project
The CLI SHALL point out the categories of unselected catalog hooks that match files anywhere in the repository, naming one matching file. It SHALL NOT preselect them.

#### Scenario: Dockerfile in a subfolder
- **WHEN** the repository has `deploy/Dockerfile` and no Docker hook selected
- **THEN** the hooks screen shows one line for the Docker category, which opens its hooks

#### Scenario: From the command line
- **WHEN** `init` finds matching categories
- **THEN** it lists their hooks as available without adding them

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

### Requirement: Configuration format
The CLI SHALL create `prek.toml` in a repository without a configuration, or YAML when asked, and SHALL keep the format of an existing configuration. A project's new configuration SHALL use the format of the root.

#### Scenario: Existing YAML
- **WHEN** the repository has only `.pre-commit-config.yaml`
- **THEN** the CLI edits that file and creates no `prek.toml`

#### Scenario: Both files present
- **WHEN** the repository has `prek.toml` and `.pre-commit-config.yaml`
- **THEN** the CLI edits `prek.toml`, the one `prek` uses, and warns that the other is ignored

### Requirement: New configuration contents
A new configuration SHALL declare the catalog release, the minimum `prek` version, `pre-commit` as the default stage, the Git hook types that the selected hooks need, and system runtimes instead of downloaded ones.

#### Scenario: Selection with commit message and push hooks
- **WHEN** the selection has `commitizen` and `commitizen-branch`
- **THEN** the configuration installs the `pre-commit`, `commit-msg` and `pre-push` hook types

### Requirement: Existing configuration is preserved
When changing an existing configuration, the CLI SHALL keep the content, comments and formatting outside the entries it changes, in TOML and in YAML, and SHALL refuse to write when the result does not hold exactly the intended hooks.

#### Scenario: Adding a hook
- **WHEN** the user adds one hook to a file with comments and hooks from other repositories
- **THEN** the difference shows only the added hook and the settings it needs

#### Scenario: Unreadable configuration
- **WHEN** the CLI cannot parse the configuration
- **THEN** it exits with an error that names the file and writes nothing

### Requirement: Level change
The user SHALL be able to change the level of an existing configuration. Hooks selected outside the profiles, hooks of other repositories and settings adjusted by the user SHALL be kept.

#### Scenario: From strict to default
- **WHEN** the user changes the level to `default` with `typos` and an extra `shellcheck` selected
- **THEN** `typos` is unselected and `shellcheck` stays

### Requirement: Commands for scripts
The CLI SHALL offer `init`, `add`, `remove` and `edit` with the same results as the interface. Commands that write SHALL ask for confirmation, accept `--yes`, and show the difference without writing with `--dry-run`.

#### Scenario: No terminal and no confirmation
- **WHEN** a command that writes runs without a terminal and without `--yes`
- **THEN** it exits with code 2 and writes nothing

#### Scenario: Setup over an existing configuration
- **WHEN** `init` runs in a repository that already uses the catalog
- **THEN** it exits with an error that points to `edit` and `update`

#### Scenario: Hook of a project
- **WHEN** the user runs `add api:typos`
- **THEN** the hook is added to the configuration of `api`, and an id without a project refers to the root

#### Scenario: Unknown hook
- **WHEN** `add` receives an id the catalog does not export
- **THEN** it exits with an error that suggests the closest ids

### Requirement: Catalog source
The CLI SHALL read the catalog from the Git URL or local clone given by option or environment variable, at the newest release or at a given revision, and SHALL never assume an address.

#### Scenario: Local clone during development
- **WHEN** the user passes a local clone and the revision `HEAD`
- **THEN** the CLI uses the files of that commit and records its commit id

#### Scenario: Release without recommendations
- **WHEN** the chosen revision does not publish the hooks catalog
- **THEN** the CLI exits with an error that names the revision

#### Scenario: No address given
- **WHEN** neither the option nor the variable is set
- **THEN** the CLI exits with a usage error that explains both
