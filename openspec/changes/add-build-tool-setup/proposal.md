# Proposal

## Why

The `maven` and `gradle` profiles call tasks that the project's build may not have: in a Gradle project without Spotless, `format-gradle` fails with `Task 'spotlessCheck' not found`. The setup only raises this as a question, so users have to edit the build by hand before the hooks work.

## What Changes

- Choosing a hook also adds the tool it needs to the project's build, shown in the same review as the rest. A tool the build already has is used as it is.
- The added tools run only through the hooks. `gradle build` and `mvn verify` behave as before for the team and in CI.
- Every tool is a hook of its own that the user can choose: formatting (Spotless), coverage (JaCoCo) and linters (PMD and SpotBugs for Maven and Gradle, detekt for Gradle).
- Missing formatting and coverage tools are suggested by level. Missing linters are listed, never preselected.
- Formatting fixes only the changed files, instead of checking the whole project.
- Removing a hook removes what was added for it, unless somebody changed it.
- When a build file cannot be edited safely, the tool leaves it alone and shows the text to paste.
- The catalog describes what each hook adds to a build. The hooks catalog moves to a new format version, so older copies of `git-hooks` ask to be updated.

Out of scope: .NET, set aside by the owner on 2026-12-30, with the findings kept in `docs/BACKLOG.md`; detekt for Maven, which has no official plugin; choosing the version or rules of an added tool in the interface; changing the project's own tool configuration; CI pipelines.

## Capabilities

### New Capabilities
- `build-setup`: adding the tools that hooks need to a project's Gradle or Maven build, keeping them apart from the normal build, and removing them.

### Modified Capabilities
- `hook-setup`: the suggested selection considers the tools already in the build, and the review covers build files.
- `environment-check`: reports configured hooks whose tool is no longer in the build.
- `hooks-catalog`: publishes what each hook adds to a build and how to recognize a tool already there.

## Impact

- `config/recommendations.yaml`: the `gradle` and `maven` profiles, new linter hooks and what each one adds.
- `cli-node/`: reading, verifying and exporting the new data.
- `cli-setup/`: detection in build files, build edits, selection, review and `doctor`. `prek validate-config` must run only on `prek` configurations.
- `runners/run.py`: passing the changed files to a command in one argument. It stays stdlib only.
- `README.md`, `cli-setup/README.md`, `docs/COVERAGE.md`, `docs/BACKLOG.md` and the regenerated outputs.
- Reverses a non-goal of `add-consumer-setup-cli`, which left `pom.xml` and other project files alone.
- Repositories already configured change only when their owner updates or edits the hooks.
