# Tasks

## 1. Trials that settle the recipes

Run in throwaway projects and record each result in the table of `design.md`. No product code yet.

- [x] 1.1 Gradle: final script with activation by tool, on Gradle 8 and 9, Groovy and Kotlin, one and several modules; verify that normal `check` has none of our tasks and that Spotless with `-PspotlessIdeHook` fixes only the given file
- [x] 1.2 Choose rules for PMD, SpotBugs and detekt; verify that each one rejects a module with a planted problem and accepts a clean one, in Gradle and, for PMD and SpotBugs, in Maven
- [x] 1.3 Maven: profile and coordinates with several modules; verify that a planted problem in a module fails, `-DspotlessFiles` reaches only the given file, and tests keep an `activeByDefault` profile
- [x] 1.4 .NET, in an SDK container; the findings are in `docs/BACKLOG.md`, and .NET is out of this change
- [x] 1.5 Verify that Gradle and Maven download the added plugins from a repository with login configured only in the project or machine, using a local registry

## 2. Changed files in one argument

- [x] 2.1 Add `--files-as` to `runners/run.py`; verify with `uv run pytest`, covering spaces, pattern characters, no files, Windows paths and unchanged behavior without the option
- [x] 2.2 Document it in the description of `task-run` and rebuild; verify with `task verify`

## 3. Recipes in the catalog

- [x] 3.1 Read, verify and export `setup` in `cli-node/`, with format 2; verify with one failing test per scenario of `specs/hooks-catalog`
- [x] 3.2 Write the recipes and the linter hooks for `gradle` and `maven`, update formatting and the strict Gradle tests, and drop the questions the setup now answers; verify with `task build`, `task verify` and `uv run pytest`
- [x] 3.3 Update `README.md`, `docs/COVERAGE.md` and `docs/BACKLOG.md`; verify that their commands match the generated catalog

## 4. Build files in the setup CLI

- [x] 4.1 Read formats 1 and 2; verify with this repository's file and one from an earlier release
- [x] 4.2 Find tools in build files; verify with tests for modules, version catalogs, comments and our own marks
- [x] 4.3 Insert, replace and remove the additions for the Gradle files and `pom.xml`; verify the scenarios of "Build edits are safe" with exact-output tests, including CRLF, CDATA, an existing `<profiles>`, a foreign `git-hooks` profile and damaged marks

## 5. Selection, review and removal

- [x] 5.1 Preselect according to the tools found and show what each hook adds; verify the new scenarios of `specs/hook-setup` in the interface and in the commands
- [x] 5.2 Plan build files with the configuration and run `prek validate-config` only on `prek` files; verify that a failed write restores all of them and that `--dry-run` shows them
- [x] 5.3 Remove and update additions with `remove`, `edit --level` and `update`; verify the scenarios of "Additions follow the selection"
- [x] 5.4 Report lost additions in `doctor`; verify the scenarios of `specs/environment-check`
- [x] 5.5 Update `cli-setup/README.md`: what changes in a build, how CI can enforce it, and linters on old code; verify each command as written

## 6. Whole flow

- [x] 6.1 With real Gradle and Maven projects, set up, commit bad code, fix, push and remove every hook; verify that each hook fails and passes when it should, the normal build never changes, and the build files end as they started
- [x] 6.2 Run `task test`, `task verify`, `uv run pytest` and `uv run prek run --all-files`; verify that all pass
