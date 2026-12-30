# Design

## Context

See `proposal.md` for the motivation. Trials in throwaway projects on 2026-12-30 (Gradle 8.14.3, Maven 3.9.9, JDK 21, Spotless 8.12.0 and 3.12.0) shaped the approach:

| Trial | Result |
| :--- | :--- |
| Gradle: script file plus one line in a Kotlin build | Works, and keeps a Spotless configured by the project |
| Gradle: applied only with `-PgitHooks`, two modules | Normal `check` has none of our tasks; with the option, Spotless rejects a bad file and PMD runs |
| Gradle: applying Spotless inside `plugins.withId` in a module | Fails, because Spotless calls `afterEvaluate` on the root, already evaluated. Applying it in the module's `afterEvaluate` works |
| Gradle: script reusing `gradle.settings.pluginManagement.repositories` | Works, so no repository address is needed in the script |
| Gradle: `-PspotlessIdeHook=<file>` | Formats one file in 0.8 s with a warm daemon |
| Gradle: init script, build untouched | Failed twice; not pursued |
| Maven: Spotless in a profile | Normal `compile` unaffected; with the profile, a bad file is rejected |
| Maven: Spotless by coordinates, no configuration | Fails: it needs configuration in the POM |
| Maven: Spotless in a separate POM | **Passes without checking anything** |
| Maven: JaCoCo by coordinates | Writes the XML report without touching the POM |
| Maven: any profile activated with `-P` | Turns off the `activeByDefault` profiles of the same POM |

Task group 1 closed the remaining gaps, with Gradle 8.14.3 and 9.9.4, a three-module Java and Kotlin project and a three-module Maven project. The Gradle script it validated is `trials/git-hooks.gradle`.

| Trial | Result |
| :--- | :--- |
| Gradle 8 and 9: normal `check` | None of our tasks |
| Gradle 8 and 9: PMD, SpotBugs, detekt | Reject planted problems naming the file, accept clean code |
| Gradle 8: PMD with its default version, 6.55 | **Passes without checking** code for Java 21, so the script fixes version 7 |
| Gradle: detekt plugin | Fails to load, because a script does not see the project's Kotlin plugin. A task that runs `detekt-cli` works |
| Gradle and Maven: formatting one file | Only that file changes |
| Maven: PMD and SpotBugs by coordinates, no configuration | Reject planted problems in a module, accept a clean one |
| Maven: tests with JaCoCo by coordinates | Keep the `activeByDefault` profile |
| Gradle and Maven: registry with login | Plugins and formatters come from it, with nothing about it in our text |

`cli-setup` already plans several files together, shows their difference and writes all or none (`src/infra/write.ts`).

## Goals / Non-Goals

**Goals:**
- The smallest edit each build tool allows, always recognizable as ours.
- Knowledge about tools stays in the catalog; the CLI only knows how to edit each kind of file.

**Non-Goals:**
- A general editor for Gradle or POM files.
- Finding tools inherited from outside the repository, such as a corporate parent POM.
- Running the build during setup.

## Decisions

### 1. The least invasive way that works, per tool

| | Change to the project | Activated by |
| :--- | :--- | :--- |
| Gradle, all tools | `gradle/git-hooks.gradle` and one line in the root build file | `-PgitHooks=<tool>` |
| Maven: Spotless | one `<profile>` with id `git-hooks` in `pom.xml` | `-DgitHooks` |
| Maven: JaCoCo, PMD, SpotBugs | nothing, called by coordinates with a fixed version | - |

*Alternative:* adding plugins to the main build. Spotless, PMD, SpotBugs and detekt attach themselves to Gradle's `check`, so one person's choice could break the build of the whole team.

### 2. Gradle: a tool is active only when named
The line in the build applies the script only when `gitHooks` is set, and the script configures only the tools in its value. `tests-gradle` runs `check` with `-PgitHooks=jacoco`, so selected linters do not run inside the tests, nor does a whole-project formatting check.

The script is Groovy, which Kotlin builds can apply too. It takes its repositories from `pluginManagement`, or the plugin portal when there are none. It skips plugins the module already has. When only `settings.gradle(.kts)` exists, the CLI creates the root build file with the line.

*Alternative:* declaring the plugins in the project's `plugins {}`. It needs a second edit, in a block that is hard to change safely.

### 3. Maven: the profile only where it is needed
The profile holds configuration and no executions bound to phases; hooks call goals directly. Tests and coverage never use it, because activating it would turn off `activeByDefault` profiles that the tests may depend on.

### 4. .NET is left out
The owner set it aside. The `dotnet` profile stays as it is, and `docs/BACKLOG.md` keeps what the trials found.

### 5. Recipes live in the catalog
`config/recommendations.yaml` gains `builds`, the text to add per build tool, divided in one part per tool, and an optional `setup` in the facts of a hook:

| Field | Meaning |
| :--- | :--- |
| `tool`, `detect` | its name, and the words that reveal it in build files |
| `build`, `part`, `arg` | the part to add, and the argument that activates it; only a hook with that argument gets the part |
| `optional` | not preselected unless the tool is in the build: the linters |
| `drop` | arguments left out when the tool is in the build, such as the JaCoCo goals called by coordinates |

The activation is a property in both tools, `-PgitHooks=<tool>` and `-DgitHooks`, so the same arguments work when the project configures the tool itself. Naming a profile that does not exist with `-P` is a warning in Maven 3 and an error in Maven 4.

`hooks-catalog.json` moves to `format: 2`. An older CLI would otherwise configure hooks without their tools. The new CLI reads formats 1 and 2, because an update also reads the configured release.

*Alternative:* recipes inside `cli-setup`. Every tool version would need a new CLI release.

### 6. Edits are text insertions, verified
- **Marked blocks:** every insertion sits between comments that name `git-hooks`. Marks replace a state file.
- **`pom.xml`:** a small scanner that understands comments and CDATA finds the insertion point: the end of `<profiles>`, or of the root element. No XML library is added.
- **Gradle:** the line goes at the end of the file, outside any block.
- **Check:** removing the insertion must give back the original text, byte by byte, including line endings.
- **Refusal:** prefixed XML, a foreign `git-hooks` profile, or damaged marks. The hook is then left out of the configuration and the text to paste is shown. Once pasted, the marks make it recognizable.

`applyChanges` calls `prek validate-config` for each change, and must skip files that are not `prek` configurations.

### 7. Removing and updating need no state
What the configured release would have written can be computed again. If the file matches, it is replaced or removed; if not, somebody edited it, so it stays and is reported.

### 8. Finding a tool that is already there
The CLI searches the project's build files, including modules, `buildSrc`, included builds and `gradle/libs.versions.toml`, for the recipe's patterns, ignoring comments. A tool found outside our marks is never configured again. The review says "not found in the build", not "missing", since a parent POM may bring it.

### 9. Formatting fixes the changed files
`task-run` gains `--files-as TEMPLATE`. File names follow a second `--`, where `prek` appends them, and are joined with commas as absolute paths: `{}` for Gradle's `-PspotlessIdeHook={}`, `{regex}` for Maven's `-DspotlessFiles={regex}`, whose values are patterns. These hooks set `pass_filenames` and `require_serial`. `prek` fails a hook that changes files, so the user reviews and stages the result.

*Alternative:* `ratchetFrom 'origin/main'`. It depends on the name of the branch and on it having been fetched.

### 10. Linters check the whole project
PMD, SpotBugs and detekt see whole modules, so they can reject old code in a first commit. That is why they start unselected and say so. SpotBugs needs compiled classes and runs on push. PMD uses the default rules of `maven-pmd-plugin` in both tools; SpotBugs its defaults; detekt only empty catch blocks, printed stack traces and unused private code.

### 11. The total minimum coverage stays in the project
The strict Gradle tests stop calling `jacocoTestCoverageVerification`, which passes silently without a rule. A project that has a rule attached to `check` keeps it. `diff-coverage` enforces the minimum for changed lines.

## Risks / Trade-offs

- [A tool inherited from a parent POM is not found and gets configured twice] → The review shows the addition and its wording; the user unselects it or keeps their own command.
- [Rules enforced only by hooks can be skipped] → Accepted by the owner. CI can run `prek`.
- [Tool versions in recipes age, and `harness-tui` does not bump them] → Kept together in one file; automating it is a later change.
- [The first run downloads plugins, which can be slow or need a login] → Uses the project's repositories. The README says to run `prek run --all-files` once.
- [Two hooks starting Gradle at once wait for each other] → `require_serial` and the shared daemon.
- [Script plugins touch other modules, which Gradle's isolated projects forbid] → Active only with the option, so normal builds are unaffected. Known limit.
- [In multi-module builds the coverage reports are one per module] → The review keeps asking for the report paths, as today.

## Migration Plan

1. Close the gaps of task group 1 and adjust the recipes.
2. Release the catalog in format 2 together with the CLI that reads it.

Configured repositories keep working on their release. Moving to the new one offers the additions in the usual review. Undoing is removing the hooks, or reverting the commit in the consumer's repository.
