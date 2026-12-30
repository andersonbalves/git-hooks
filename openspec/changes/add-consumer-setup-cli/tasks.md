# Tasks

## 1. Repository layout

- [x] 1.1 Teach `runners/catalog_commit_guard.py` the paths of `config/`, `config/generated/` as generated, `config/recommendations.yaml` as global configuration, and the relocated manifest; verify each scenario of `specs/catalog-commit-guard` in `tests/test_catalog_commit_guard.py`
- [x] 1.2 Move `catalog.yaml`, `mirrors.yaml` and `profiles.yaml` (as `recommendations.yaml`) to `config/`, updating `cli-node/`, `runners/catalog.py` and fixtures; verify with `uv run pytest`, `task test`, `task build` leaving no difference, and the guard accepting the commit
- [x] 1.3 Update the paths in the messages and in the texts the renderers write, and rebuild; verify that every relative link in the tracked Markdown files resolves
- [x] 1.4 Update `README.md` (layout table and the reason for each root file), `AGENTS.md`, `docs/`, `cli-node/README.md` and the `bump-mirrors` skill; verify that `git grep` finds no old path outside the changelog, the archive and verbatim mirrors
- [x] 1.5 Preview a bump with `task bump -- <mirror> --dry-run` and run a real one in a throwaway clone; verify that it commits with the moved manifest

## 2. Hooks catalog

- [x] 2.1 Read `config/recommendations.yaml` with the new fields in `cli-node/src/app/profiles.ts` (renamed to match) and report the inconsistencies of `specs/hooks-catalog`; verify with one failing case per scenario
- [x] 2.2 Fill the file: short descriptions for every recommended hook and for the 10 hooks without one, relevant files per category, coverage arguments, `needs`/`unless`, questions by level and `--fail-under-lines=80` in Rust; verify with `task verify`
- [x] 2.3 Decide the approved stages of each recommended hook by reading its entry, recording the reason in a comment where a stage is left out; verify by running each hook approved for `pre-push` in a scratch repository with a violation already committed and seeing it fail
- [x] 2.4 Generate `config/generated/hooks-catalog.json` in `build`; verify that it holds the same ids as `.pre-commit-hooks.yaml`, that a second build changes nothing, and that `verify` rejects an edited copy
- [x] 2.5 Update `tests/test_profiles.py` to build its configurations from the generated file, in TOML and YAML, with the default runtimes and minimum version; verify with `uv run pytest`

## 3. Package

- [x] 3.1 Create `cli-setup/` with launcher, `package.json`, lockfile, `tsconfig.json` and a commander program that answers `--help`; verify that `npm ci`, typecheck and `--help` succeed on Node 24
- [x] 3.2 Wire it into `.gitignore`, `Taskfile.yml` (`setup` to run it, `test` to include it) and the pre-push gates of `.pre-commit-config.yaml`; verify with `task setup -- --help` and `task test`

## 4. Catalog and repository reading

- [x] 4.1 Read the catalog at a revision from a URL or path, with release ordering, commit ids and clear errors; verify with tests over temporary Git repositories, including `.3` versus `.10` and a revision without the hooks catalog
- [x] 4.2 Parse the hooks catalog into the domain model, refusing unknown formats; verify by parsing this repository's own file in a test
- [x] 4.3 Detect projects and their stacks, projects covered by a parent, and relevant categories, honoring Git ignore rules and `.prekignore`; verify the analysis scenarios of `specs/hook-setup`

## 5. Selection and configuration file

- [x] 5.1 Build the suggested selection from profiles, level and conditions; verify the selection scenarios, and that `prek validate-config` accepts every profile at every level
- [x] 5.2 Write a new configuration in TOML and YAML with the global settings of `specs/hook-setup`; verify with exact-output tests
- [x] 5.3 Edit an existing YAML configuration by text splices, with parsed-back verification and atomic writes; verify with tests for comments, other repositories, CRLF, flow style, anchors, an empty `repos` and refusal to write
- [x] 5.4 Edit an existing `prek.toml` with the same verification; verify the same cases, plus inline and `[[repos.hooks]]` tables and both files present
- [x] 5.5 Change the level keeping adjustments and extra hooks; verify the level change scenario
- [x] 5.6 Plan and write one configuration per project, with the union of Git hook types at the root and restoration on failure; verify with a Python and Node monorepo that `prek install` installs every type and that a commit in one project does not run the other's hooks
- [x] 5.7 Check the coverage hooks inside a project; verify that `diff-coverage` in `api/` fails for uncovered pushed lines of `api/` and ignores those of `web/`

## 6. Hook settings

- [x] 6.1 Implement stage, arguments, ignored files and restoring the suggestion; verify the matching scenarios of `specs/hook-customization`
- [x] 6.2 Implement minimum coverage per stack; verify a change to 90 for every profile that has coverage arguments
- [x] 6.3 Implement the tool version for Python, Node, Go and Rust dependency formats, including hooks that share one; verify with one real catalog hook of each format

## 7. Environment

- [x] 7.1 Implement the `prek`, runtime, command and hook type checks and the `doctor` command; verify the scenarios of `specs/environment-check` with a controlled `PATH`

## 8. Commands

- [x] 8.1 Implement `init`, `add`, `remove` and `edit` over the plans, with the `project:hook` notation, confirmation, `--yes`, `--dry-run`, exit codes and `prek install`; verify end to end in temporary repositories
- [x] 8.2 Implement `update` over every project, with missing hooks, new suggestions, new projects, changed recommendations and fixed versions; verify the scenarios of `specs/hook-update` with a two-release test catalog

## 9. Interface

- [x] 9.1 Build the level, projects, hooks and review screens with search, scrolling and the relevant categories; verify the interface scenarios of `specs/hook-setup` with rendered-frame tests, including an 80x24 terminal and `NO_COLOR`
- [x] 9.2 Build the hook settings screen; verify with frame tests that only applicable settings appear and that escape keeps the selection
- [x] 9.3 Add the update offer and the missing-hook decision; verify with frame tests
- [x] 9.4 Try the full flow in a real terminal on a Python, a Node, a monorepo and an already configured repository, and record in the change any friction found

## 10. Documentation and integration

- [x] 10.1 Write `cli-setup/README.md`, point the root `README.md` quick start to the CLI and to `prek.toml`, explain monorepos, and update `AGENTS.md` and `docs/BACKLOG.md`; verify that the documented commands run as written
- [x] 10.2 Configure a scratch single-project repository and a scratch monorepo from this clone with `--catalog <path> --rev HEAD` and run `prek run --all-files` in each; verify that the hooks install and run
- [x] 10.3 Run `uv run pytest`, `task test` and `uv run prek run --all-files`; verify that all pass

## 11. Verification findings

- [x] 11.1 Keep the setup untouched when an update is cancelled, and list in the review everything an update kept; verify with frame tests where the target release also changes recommendations
- [x] 11.2 Offer no release to a configuration at a commit id; verify with a commit after the newest tag
- [x] 11.3 Follow the `default_stages` of an existing file in the stage of a hook; verify with `doctor`, `edit --reset` and `add` over a file that defaults to `pre-push`
- [x] 11.4 Cover the unreachable catalog in the interface and in `update`, and the diff that `diff-coverage` checks from a project folder; verify with `uv run pytest` and `task test`
