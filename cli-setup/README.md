# git-hooks

Configures the hooks of this catalog in **your** repository. It looks at your
files, suggests hooks, lets you adjust them, and writes `prek.toml`. It also
moves an existing configuration to a newer release.

To maintain the catalog itself, use [`harness-tui`](../cli-node/README.md).

## Requirements

- Node 24+ with npm, and Git with read access to the catalog.
- [prek](https://prek.j178.dev), to install and run the hooks. Without it the
  configuration is still written, and the tool says what to do next.
- The runtimes of the hooks you choose. `git-hooks doctor` lists what is missing.

## Installing

From a clone of this repository:

```bash
npm ci --prefix cli-setup
npm install --global ./cli-setup       # puts `git-hooks` on PATH, as a link
```

Without the second command, run `node <clone>/cli-setup/bin/git-hooks.mjs`. npm uses the
registry of your own `.npmrc`.

Then tell the tool where the catalog is. This address is also written to the
configuration, so use the one your whole team can reach:

```bash
export GIT_HOOKS_CATALOG=https://github.example.com/<your-org>/git-hooks
```

`--catalog <address>` does the same for one command.

## Using it

Run it anywhere inside your repository:

```bash
git-hooks
```

1. Choose how strict the hooks should be.
2. Check the suggested hooks. In a repository with several projects, a list of
   projects comes first; press `e` to see the hooks of one.
3. Review what will be written, and press enter.

Nothing is written before that last step. Every screen shows its keys; the main
ones are:

| Key | Does |
| :--- | :--- |
| space | selects |
| enter, esc | continues, goes back |
| `e` | adjusts the hook: when it runs, minimum coverage, tool version, arguments, ignored files |
| `/` | searches every hook of the catalog |
| `l` | changes the level |
| `u` | moves to the newer release, when there is one |

In a repository that already uses the catalog, it opens with your current hooks.

## First push to an empty remote

`commitizen-branch` checks the commits of a push, and the first push to an empty
remote has nothing to compare them with, so it fails. Skip it that one time:

```bash
SKIP=commitizen-branch git push -u origin main                      # default
SKIP=commitizen-branch,no-push-to-branch git push -u origin main    # strict
```

## Commands

For scripts, or when you know what you want. All of them show the difference and
ask before writing; `--yes` skips the question and `--dry-run` only shows.

```bash
git-hooks init --level strict             # light, default or strict
git-hooks add shellcheck                  # by id
git-hooks remove typos
git-hooks edit --level light              # keeps your other hooks and adjustments
git-hooks edit ruff-check --exclude '^generated/'
git-hooks edit ruff-check -- --fix --quiet             # replaces its arguments
git-hooks edit tests-python --min-coverage 90          # for every hook of the stack
git-hooks edit ruff-check --tool-version 0.17.1        # stops following the catalog
git-hooks edit ruff-check --reset                      # back to the suggestion
git-hooks update                          # or: git-hooks --rev <tag> update
git-hooks doctor                          # exits with 1 when something is missing
```

Exit codes: 0 for success, 1 for a failure, 2 for wrong usage.

## Several projects in one repository

Each project gets its own configuration, and `prek` runs its hooks only for its
own files. A folder is a project when it has a file such as `pyproject.toml` or
`package.json`. The root always has a configuration, with the hooks that apply to
the whole repository, because `prek install` reads it.

Name a hook of a project as `project:hook`:

```bash
git-hooks add api:shellcheck
git-hooks edit web:tests-node --min-coverage 70
git-hooks edit --level strict --project worker    # also configures a new project
```

A package inside a project of the same language, such as a workspace member, is
handled by its parent. Include it by hand if you need separate hooks. Folders
ignored by Git or listed in `.prekignore` are skipped.

## Gradle and Maven builds

Some hooks need a tool that your build may not have. Choosing the hook also adds
the tool, and the review shows it:

| Hooks | Tool | Gradle | Maven |
| :--- | :--- | :--- | :--- |
| `format-*` | Spotless | added | added |
| `lint-pmd-*`, `lint-spotbugs-*` | PMD, SpotBugs | added | nothing to add |
| `lint-detekt-gradle` | detekt | added | - |
| `tests-*`, in `strict` | JaCoCo | added | nothing to add |

- **Your normal build does not change.** In Gradle, the tools live in
  `gradle/git-hooks.gradle`, applied by one line of the root build file only when a
  hook asks. In Maven, they are a `git-hooks` profile in `pom.xml`.
- **A tool you already have is used as you configured it.** One that comes from a
  parent POM outside the repository is not found: check the review.
- **Formatting fixes only the files you changed.** The commit stops, and you add the
  result and commit again.
- **Linters check the whole project**, old code included, so they are never
  preselected unless the build has them: `git-hooks add lint-pmd-gradle`.
- **Removing the hook removes what it added.** What you changed by hand stays, and
  the tool says so.
- **When the build file cannot be edited safely**, the hook is left out and you get
  the text to paste. Paste it and add the hook again.

The first run downloads the tools, from the repositories your build already uses. To
enforce the same rules in CI, run `prek run --from-ref origin/main --to-ref HEAD`
there; with `--all-files`, old code would have to be formatted too.

## What it changes in your files

- Only the lines of what you changed. Comments, other repositories and settings
  stay as they were.
- A file it cannot edit safely is left alone, and the message names the hooks to
  edit by hand.
- An existing `.pre-commit-config.yaml` stays in YAML. When both files exist,
  `prek.toml` is the one edited, because `prek` ignores the other.

## Working on it

```bash
task setup -- --help        # runs it in the current folder
npm --prefix cli-setup run typecheck
npm --prefix cli-setup test
```

To try catalog changes before a release, commit them and run
`git-hooks --catalog <path-of-your-clone> --rev HEAD`.

`src/domain/` holds the rules and touches no files; `src/infra/` talks to Git and
the disk; `src/app/` joins both; `src/tui/` and `src/main.ts` are the two ways in.
The hooks and recommendations come from `config/generated/hooks-catalog.json`,
read at the chosen revision, never from this folder.
