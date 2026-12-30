# Design

## Context

See `proposal.md` for the motivation. What shapes the approach:

- `profiles.yaml` already has stacks, levels and combination rules, and `tests/test_profiles.py` proves `prek` accepts the result. It covers 25 of the 209 exported hook ids.
- `prek init` creates `prek.toml` by default. With both formats present, `prek` uses the TOML file and warns.
- `prek` has a workspace mode. In a trial with 0.6.2, a nested configuration ran in its own folder, with paths relative to it, and only when its files changed. A root configuration also sees the files of the projects. `prek install` read `default_install_hook_types` only from the root, silently ignoring a type declared in a project.
- `prek update` orders our CalVer tags correctly and keeps comments, but only fails with `hook is missing` when a hook is gone.
- 180 of the exported hooks declare no stage and 10 have no description. Some lose their effect silently elsewhere: `gitleaks` scans staged content, and `golangci-lint` compares with `HEAD`.
- Consumers have Git access to the catalog, because `prek` clones it.
- The commit guard allows one mirror per commit and only generated files beside it, so a hand-written file with an entry per hook would block every bump that brings a new hook.
- The destination has Node 24+, an internal Artifactory and no Rust. No internal URL goes into this repository.

## Goals / Non-Goals

**Goals:**
- `cli-setup/` can move to another repository by copying the folder.
- One plan per operation, shared by the interface, the commands, `--dry-run` and the tests.
- Knowledge about hooks lives in the catalog, not in the CLI.

**Non-Goals:**
- Sharing code with `cli-node/`.
- Editing the project's own files (`pom.xml`, `.testcoverage.yml`, `pyproject.toml`).
- Exposing every `prek` key. The rest is edited in the configuration file, which the CLI preserves.
- Moving root files whose place is set by a tool: `.pre-commit-hooks.yaml`, `package.json`, `pyproject.toml`, `go.mod`, `Cargo.toml`, `src/main.rs`, lockfiles and dotfiles.

## Decisions

### 1. Separate package, same stack
`cli-setup/` has its own `package.json`, lockfile, `tsconfig.json` and tests, with commander, ink, react, tsx and yaml at the versions `cli-node/` uses, plus `@decimalturn/toml-patch`, and the same layers (`domain`, `infra`, `app`, `tui`), except that the commands fit in `main.ts` and `ui.ts` and need no `headless/`. It imports nothing from `cli-node/`. The bin is a launcher that runs the TypeScript sources through tsx.

*Alternative:* a second entry point in `cli-node/`. Less code, but it ties two products that may be split.

### 2. The catalog is read through Git, at a revision
`--catalog <url|path>` or `GIT_HOOKS_CATALOG` gives the address, and `--rev` the revision. Without `--rev`, the newest `vYYYY.MM.DD.N` tag from `git ls-remote` wins. The CLI fetches that revision shallowly into a temporary bare repository and reads `config/generated/hooks-catalog.json` with `git show`; a server that refuses to serve a commit id gets a full fetch. A path is made absolute and read directly. The same function reads the configured release during an update.

A symbolic revision such as `HEAD` is written as its commit id. In the configuration, the catalog is the entry whose `repo` equals the address, ignoring a trailing `/` or `.git`.

*Alternative:* bundling the catalog in the package. Every hook change would need a new CLI version. A default address can be added when the package is published.

### 3. One generated file for consumers, one hand-written source
`harness-tui build` joins what the hooks already say with what only people know:

```
 pre_commit_hooks/**            config/recommendations.yaml
 id, category, language,        profiles, approved stages, short texts,
 stages, entry, args, pins      coverage, relevant files
          |                              |
          +--------------+---------------+
                         v
        config/generated/hooks-catalog.json
```

The JSON has `format: 1`, `minimum_prek_version`, `hooks`, `categories` and `profiles`, with sorted, stable output. The CLI refuses a format it does not know and asks for its own update.

`config/recommendations.yaml` keeps the profiles of `profiles.yaml` and adds:

```yaml
minimum_prek_version: "0.6.1"

categories:                  # files that make a category relevant
  docker: [Dockerfile, "*.dockerfile"]
  sql: ["*.sql"]

hooks:                       # any hook: by alias, or id without an alias
  typescript:
    summary: Checks TypeScript types
    stages: [pre-commit, pre-push]
  uv-lock:
    summary: Keeps uv.lock in sync
    needs: [uv.lock]         # preselect only if one matches in the project
  biome-format:
    summary: Formats JavaScript and TypeScript
    unless: [".prettierrc*", "prettier.config.*"]

profiles:
  python:
    ask: {default: [...], strict: [...]}
    coverage:
      args:
        tests-python: --cov-fail-under={}
        diff-coverage-python: --fail-under={}
  go:
    coverage:
      file: .testcoverage.yml
```

A hook's text is its `summary`, else the upstream description. `{}` stands for the number and the template matches one whole argument. The Rust entry passes the number as a separate argument today and becomes `--fail-under-lines=80`. `args` and `file` can coexist (Maven, Gradle).

`needs` looks at the folder of the project, where the recipe runs, and `unless` also at its parents, because tools such as Prettier inherit their configuration. `categories` matches file names anywhere among the tracked files, because those hooks run per file.

*Alternative:* one hand-written file listing all hooks. It repeats the manifest 209 times and collides with the commit guard on every bump that adds a hook.

### 4. Stages
The suggested stage is the profile entry's `stages`, else the manifest's, else `pre-commit`. The stage in effect of a configured hook also considers the `default_stages` of its file, so a hook added where that is not `pre-commit` gets `stages` of its own. Alternatives come only from `hooks.<key>.stages`; without it the stage is fixed. Choosing one writes `stages: [<choice>]`, plus `manual` when the manifest declares it. `default_install_hook_types` gains the types a selection needs and never loses any.

*Alternative:* offering every stage with a warning. Rejected because the failure is silent: the hook passes without checking anything.

### 5. Edits keep the file, in both formats
A small interface (read the model, apply changes, return text) has one implementation per format:
- **TOML:** `@decimalturn/toml-patch`. In a trial with a commented `prek.toml`, changing `rev` and `args` and adding and removing hooks touched only the expected lines.
- **YAML:** the `yaml` package gives the source range of each node, and the CLI replaces only the ranges it changes. Re-emitting the document would alter spacing in untouched lines.

Both parse the result back and compare it with the intended model, ignoring key order; a mismatch refuses to write. Writes go to a temporary file followed by a rename.

New files are `prek.toml`, as `prek init` does; `init --format yaml` creates `.pre-commit-config.yaml`. With both present, the CLI follows `prek` and edits the TOML one.

### 6. No state besides the configuration
Adjusted means different from the recommendation at the configured release. New suggestions are the difference between two releases' profiles. A commit id has no order among releases, so the interface offers no update from one. A level change replaces profile entries and carries the user's differences over. No state file or marker comment is needed.

### 7. Own update instead of calling `prek update`
Resolving missing hooks and changed recommendations must happen in the same write as `rev`. The CLI uses `prek` only for `--version`, `validate-config` on the result when available, and `install`.

### 8. Environment checks
Runtimes come from the `language` of each selected hook, using the table in `docs/REGISTRIES.md`. Commands come from `entry` for `system` hooks and from the word after `--` for `task-run`. New configurations set `default_language_version` to `system` for the languages in use, so a missing runtime fails clearly instead of being downloaded.

### 9. Interface

```
  git-hooks                                  12 selected

  Before commit
  > [x] gitleaks         Finds secrets in the code
    [x] ruff-format      Formats Python            adjusted
    [ ] typos            Fixes spelling mistakes

  Before push
    [x] tests-python     Runs the project's tests

  Also for this project
    docker               1 hook, deploy/Dockerfile

  space select   e adjust   / search   l level   enter review
```

With more than one project, an index comes first, so the common path is still level, one list, review:

```
  git-hooks                                  3 projects

  > [x] whole repository                     8 hooks
    [x] api              Python              4 hooks
    [x] web              Node                4 hooks
    [ ] web/packages/ui  Node                covered by web

  space include   e hooks   l level   enter review
```

Screens are a stack: level, projects (only when there are several), hooks, settings, review. The review groups the difference by file. One column, no panels, one accent color, and state never shown by color alone. `NO_COLOR` is honored and long lists scroll inside the terminal height. Texts are in English, like the catalog.

### 10. Commands

| Command | Effect |
| :--- | :--- |
| `git-hooks` | the interface |
| `init [--level L] [--format toml\|yaml]` | detect and configure |
| `add <id...>`, `remove <key...>` | change the selection |
| `edit --level L [--project PATH]` | change the level, everywhere or in one project |
| `edit <key> [--stage S] [--min-coverage N] [--tool-version V] [--exclude RE] [--reset] [-- ARGS...]` | adjust one hook |
| `update [--rev REF] [--drop-missing]` | move to another release |
| `doctor` | environment report |

A hook of a project is written `api:tests-python`, the notation of `prek`; without a project it means the root. `init --project PATH`, repeatable, limits the projects.

Exit codes: 0 success, 1 failure, 2 usage error or refused confirmation.

### 11. Monorepos use one configuration per project
The recipes run unchanged inside each project, since `prek` starts them there. The `base` profile stays at the root, where it sees every file.

- The root always has a configuration, and its `default_install_hook_types` is the union of what every project needs.
- Projects are the folders where a profile's `detect` matches, among tracked files and new files that Git does not ignore, except under `.prekignore`.
- When a parent folder has the same stack, the project starts unselected: workspaces of npm, Cargo, Maven, Gradle and .NET are normally driven from their root, and configuring both would run the hooks twice.
- All files of an operation are planned together, verified, and then written; a failure restores the ones already written.
- `orphan` is not used: it would hide the project's files from the hygiene hooks of the root.

*Alternative:* everything in the root configuration with `--cwd` in each hook. Rejected because several hooks assume their folder: `uv-lock` only matches `^uv\.lock$`, so it would never run for `api/uv.lock`, and `tsc`, `clippy` and `go mod tidy` have no folder argument in the catalog.

### 12. `config/` for people, `config/generated/` for the tool

| From | To |
| :--- | :--- |
| `catalog.yaml`, `mirrors.yaml` | `config/` |
| `profiles.yaml` | `config/recommendations.yaml` |
| new | `config/generated/hooks-catalog.json` |

The rule is easy to remember: edit `config/`, never `config/generated/`. `harness-tui` and the legacy `runners/catalog.py` find the root by `config/catalog.yaml`. Generated Markdown stays in place, because people reach it by its usual location: `docs/HOOKS.md`, `THIRD_PARTY_NOTICES.md` and the mirrors' `README.md`.

The guard treats the whole `config/generated/` folder as generated and `config/recommendations.yaml` as global configuration. It reads the previous manifest from `config/mirrors.yaml` or, when absent, from the root. Without that, the move would look like a change to every mirror and be rejected.

## Risks / Trade-offs

- [Approved stages are a manual judgment] → Start with the recommended hooks only; without data the stage is fixed.
- [Edits on unusual files: YAML anchors and flow style, mixed TOML tables] → The parsed-back comparison refuses to write and names the entry to edit by hand.
- [A fixed tool version may not accept the catalog's arguments] → The settings say the hook stops following the catalog, and every update lists it.
- [A bump that removes a recommended hook fails verification, and the guard forbids fixing the recommendation in the same commit] → Same as today: change the recommendation first, in its own commit.
- [`toml-patch` is a small third-party library] → Pinned, behind the interface of decision 5, and its result is always verified.
- [Root and project with the same stack both selected run hooks twice on the same files] → Unselected by default, with the parent named.
- [`always_run` hooks such as `ty` run in every project on every commit] → Inherent to the hook; the user can move it to push.
- [Small duplication with `cli-node/`] → Accepted for independence.
- [System runtimes make hooks fail where `prek` would download them] → Intended for closed networks; the environment check names what is missing first.

## Migration Plan

1. Merge the open `feat/*` branches, then move the files, with the guard, the tools and the regenerated outputs in the same commit.
2. Replace `profiles.yaml` and generate the hooks catalog, before the next release.
3. Build the CLI on top of it. It runs from this repository until it is published.

Consumers need nothing. The move is undone by reverting its commit; the CLI, by deleting `cli-setup/` and its wiring.

## Real terminal trial

Tried on 2026-12-30 at 80x24 with a Python, a Node, a monorepo and an already configured repository. Friction found:

- Questions for the owner were cut at the edge of the review. Fixed: they continue on the next row.
- With an update offered, the keys did not fit one row and "esc quit" was cut. Fixed: a key stays with its action.
- After accepting an update, the message told the user to run `git-hooks add` while already in the interface. Fixed: new hooks are only marked in the list.
- The first push to an empty remote fails in `commitizen-branch`, which has no commit range. This is a known limit of the hook, now explained in `cli-setup/README.md`.
- `prek run --all-files --hook-stage pre-push` fails in `commitizen-branch` for the same reason. Real pushes of later commits and new branches pass.
