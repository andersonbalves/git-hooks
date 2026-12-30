# Proposal

## Why

Configuring the catalog in a repository is manual: read `profiles.yaml`, combine the recipe by hand, copy it into the `prek` configuration, and repeat the reasoning on every new release. Users need a tool that looks at their repository, suggests hooks, and keeps the configuration current.

That tool needs one description of every hook the catalog offers, not only of the recommended ones. Adding it is also the moment to fix a layout where hand-edited and generated files share the repository root and nobody can tell them apart.

## What Changes

**Consumer CLI**
- New CLI in its own package, `cli-setup/` (command `git-hooks`, provisional names), independent from `harness-tui`: the two may later live in different repositories.
- Setup: detect the projects of the repository and their stacks, ask for a level, preselect hooks, and write the configuration after one review. New configurations are `prek.toml`, the default of `prek`; existing ones keep their format, TOML or YAML.
- Editing: add and remove hooks and change the level, keeping comments and the hooks of other repositories.
- Monorepos: one configuration per project, using the workspace mode of `prek`, plus one at the root for what applies to the whole repository.
- Every catalog hook can be found and used. Hooks outside the profiles that match files of the project, such as the Docker ones when there is a `Dockerfile`, are pointed out and never preselected.
- Advanced settings per hook, one key away from the common flow: when it runs, minimum coverage, tool version, arguments and ignored files.
- Update: move to a newer catalog release, resolve hooks that no longer exist, and suggest only what is new.
- Environment check: `prek`, its version, and the runtimes and commands the chosen hooks need.
- Every action works in a guided interface and as a command for scripts.

**Catalog**
- `harness-tui build` generates `config/generated/hooks-catalog.json`: every exported hook, its facts, and the profiles. It is the only file consumer tools read.
- `config/recommendations.yaml` replaces `profiles.yaml` and holds only what cannot be derived from the hooks.

**Repository layout**
- Hand-edited files move to `config/`: `catalog.yaml`, `mirrors.yaml`, `recommendations.yaml`.
- Generated data goes to `config/generated/`, which starts with `hooks-catalog.json`.
- Generated documents stay where readers look for them (`docs/HOOKS.md`, `THIRD_PARTY_NOTICES.md` and the `README.md` of each mirror), and `.pre-commit-hooks.yaml` stays at the root, where `prek` requires it.
- `README.md` says why each remaining root file is there.

Out of scope: publishing to Artifactory, running straight from a Git URL, running the hooks with pre-commit, and installing `prek` or runtimes.

## Capabilities

### New Capabilities
- `hook-setup`: analyzing a repository, suggesting hooks, and creating or editing the selection in its configuration.
- `hook-customization`: per-hook settings, their suggested values and their limits.
- `hook-update`: moving a configuration to a newer catalog release.
- `environment-check`: verifying `prek`, runtimes and commands before hooks fail.
- `hooks-catalog`: the description of every hook and recommendation that the catalog publishes for consumer tools.

### Modified Capabilities
- `catalog-commit-guard`: the new paths, everything under `config/generated/` as generated, `config/recommendations.yaml` as global configuration, and moving the mirror manifest without counting its mirrors as changed.

## Impact

- New: `cli-setup/` with its own dependencies, lockfile, tests and README; `config/`.
- Moved: `catalog.yaml`, `mirrors.yaml`, `profiles.yaml`.
- Changed: `cli-node/` (paths, recommendations, new output), `runners/catalog_commit_guard.py`, `runners/catalog.py` (path only), their tests, `Taskfile.yml`, `.pre-commit-config.yaml`, `.gitignore`, `README.md`, `AGENTS.md`, `docs/`, the `bump-mirrors` skill, and the regenerated outputs.
- Consumers' hooks are not affected: `.pre-commit-hooks.yaml` and the root package files stay in place.
- Branches opened before the move conflict with it and should be merged first.
- No release has the new file yet, so the CLI works with releases from the next one on.
