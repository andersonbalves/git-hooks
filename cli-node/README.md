# harness-tui

The tooling for this repository. One Node program that owns the whole
catalog workflow: the mirror catalog ([`config/mirrors.yaml`](../config/mirrors.yaml)),
the per-mirror locks (`sync.lock.yaml`), the generated files, their
verification, upstream update checks and an interactive interface.

Written for the environment this repository lives in: GitHub is reachable
only through its API, repositories are downloaded from an internal mirror
(Artifactory or alike), and machines run Windows, Linux and macOS.

---

## Requirements

| what | why | when |
| :--- | :--- | :--- |
| Node ≥ 24, with npm | install and run | always |
| `gh` (GitHub CLI), authenticated | `check`, `bump`, `sync` commit/branch resolution, `diff`, `pr`, `release`, `doctor` | when talking to GitHub |
| `git` | `bump`, `add`, `remove`, `enable`, `disable`, `commit`, `undo`, `pr`, `release` | for branch, commit and release orchestration |
| an `EDITOR`/`VISUAL` | the `ctrl-e` key of the interface | only for that key |

`gh` authenticates once
with `gh auth login`; the tool calls `gh api` underneath, so it inherits
your `GH_HOST` and token. Downloads go through the configured mirror, not
through GitHub, and honor `HTTPS_PROXY`/`NO_PROXY`. TLS trusts the
operating system's certificate store, so a corporate Artifactory with a
private CA works (see the note on Node 24.14 below).

## Installing

```bash
npm ci --prefix cli-node                  # from the repository root
node cli-node/bin/harness-tui.mjs         # the interface
node cli-node/bin/harness-tui.mjs --help  # every command
```

To have `harness-tui` on `PATH`: `npm link` inside `cli-node/`.

There is no build step: `tsx` runs the TypeScript sources, so an edit is live
on the next run. npm takes its registry from your own `.npmrc`. The registry
must also serve the platform packages of `tsx`, `vitest` and `typescript`
(`@esbuild/*`, `@rolldown/*`, `@typescript/*`).

Archives are downloaded with the operating system's certificates and
`HTTPS_PROXY`/`NO_PROXY`. That needs Node 24.14; on an older 24, set
`NODE_USE_ENV_PROXY=1` and `NODE_OPTIONS=--use-system-ca`.

## Quick start

```bash
harness-tui                 # the interface (see below)
harness-tui list            # every mirror, one row each
harness-tui verify          # rules + checksums + generated files (offline)
harness-tui check           # ask GitHub which mirrors have updates
harness-tui bump ruff-pre-commit    # branch feat/YYYYMMDD, bump 1 mirror, rebuild & commit
harness-tui commit                  # build, verify & commit an originals or pins edit
harness-tui pr                      # push feat/* and open/update PR targeting main
harness-tui release                 # merge PR, update CHANGELOG.md, tag CalVer + release
harness-tui build                   # regenerate the catalog files
```

## Trunk-based release workflow (no CI/CD server)

Everything runs locally through `harness-tui`, `git`, `gh`, and `prek`:

1. **Atomic per-unit commits on `feat/YYYYMMDD`**: every catalog mutation (`bump`, `add`, `remove`, `enable`, `disable`, `edit`, hook toggle, or `commit` for `originals/`) ensures you are on a `feat/*` branch (creating `feat/YYYYMMDD` from `main` automatically when starting on `main`, or reusing the active `feat/*` branch) and creates one standardized commit per mirror or `originals` category (`feat(mirror): ...`, `fix(mirror): ...`, `feat(originals): ...`, `fix(originals): ...`). An independent Python pre-commit guard (`runners/catalog_commit_guard.py`) enforces this invariant separately from this tool.
2. **Finalize branch (`pr` / palette `Finalize branch`)**: pushes the active `feat/*` branch and opens (or idempotently updates via `gh pr edit`) a standardized Pull Request targeting `main` without modifying `CHANGELOG.md` yet—avoiding conflicts across open PRs.
3. **Generate Release (`release` / palette `Generate Release`)**: lists open PRs targeting `main`, checks conflict-free mergeability, computes the next CalVer tag `vYYYY.MM.DD.N` (`N` starting at `1`) from `main`, commits `CHANGELOG.md` (`chore(release): vYYYY.MM.DD.N`) onto the PR branch, approves the PR when authored by another user, merges via merge commit (`--merge --delete-branch --match-head-commit`), tags `main`, and publishes GitHub Release Notes.

> **Branch protection note**: Mode 4B pushes `chore(release): vYYYY.MM.DD.N` to the PR branch right before `gh pr merge`, so no direct push to `main` is required. If your GitHub organization enables *"Dismiss stale pull request approvals when new commits are pushed"* alongside mandatory peer review, run `harness-tui release` as the approving reviewer (the tool approves *after* pushing the changelog commit when `author != viewer`).

## How the pieces fit

```
config/mirrors.yaml   your decisions: which upstream, which ref, pins, drops
   │  sync             download through github_mirror_url, detect the license
   ▼
sync.lock.yaml        what the decision resolved to: commit, sha256s, dates
   │  build           splice the mirrored files, apply pins/drops/overrides
   ▼
.pre-commit-hooks.yaml, config/generated/hooks-catalog.json, docs/HOOKS.md, ...
   │  verify          everything a pre-commit hook needs to trust the tree
   ▼
green
```

You edit only `config/`: `mirrors.yaml` for the mirrors,
[`recommendations.yaml`](../config/recommendations.yaml) for what consumers are
advised to use, `catalog.yaml` for the identity of the repository. Locks and
generated files, `config/generated/` included, are tool-owned; `verify` refuses
to pass when they are stale.

---

## Commands

`SEL` selects mirrors: zero or more full slugs (`astral-sh/ruff-pre-commit`)
or unique repository names (`ruff-pre-commit`); absent means all of them.
Results go to stdout, progress and diagnostics to stderr, so
`harness-tui list --json | jq .` works. Every command accepts the global
flags `--root <DIR>`, `--theme`, `--no-color`, `--quiet` and the
development flag `--dump-frame <FILE>`.

### `verify` — the pre-commit gate

```bash
harness-tui verify [--strict] [--skip-generated] [--json]
```

Checks, all offline:

- `config/mirrors.yaml` is valid (categories are directory names, dropped hooks
  are not pinned, ...);
- every mirror has its directory, hooks file and lock, and the lock's `ref`
  matches the manifest (a stale lock is an error);
- every mirrored file's sha256 matches the lock — mirrors are verbatim, a
  tampered file is an error with the fix in the hint;
- no hook ids are duplicated across the catalog, `pins`/`drop`/`overrides`
  name hooks that exist, every hook that builds an environment installs
  exactly pinned dependencies, no `language: docker/script` mirrors, no
  strong-copyleft licenses;
- `config/recommendations.yaml` only names hooks and categories the catalog
  has, recommends each hook in a stage approved for it, and points the coverage
  at arguments that exist; every exported hook has a description;
- the generated files are current (`--skip-generated` skips this).

`--strict` fails on warnings too. Exit `1` when anything errors; findings
render as `error: <slug|path>: <message>` with a `hint:` line.

### `check` — is there an update upstream?

```bash
harness-tui check [SEL...] [--json]
```

Reads tags and branch heads from the GitHub API (`gh api`), six mirrors in
parallel, and decides per mirror:

- **tag ref** → the newest tag of the same family (`v` and no-`v` are
  different families), in semver order with one correction: a numeric
  pre-release identifier compares against the leading digits of an
  alphanumeric one, so `v4.0.0-alpha.3-1` (a rebuilt `alpha.3`) never beats
  `alpha.8`;
- **branch ref** → the branch head versus the locked commit;
- **commit ref** → the newest stable release, so SHA-pinned mirrors are not
  frozen out of the conversation.

Exit codes: `0` everything up to date, **`3` updates available**, `1`
unreachable.

### `bump` — move one mirror forward and commit

```bash
harness-tui bump <SEL> [--to REF] [--dry-run] [--skip-pins] [--yes]
```

1. computes the target for `<SEL>` (or takes `--to`);
2. proposes every pin that mentions the old version (`ruff==0.17.6` →
   `ruff==0.18.0`, `cli:typos-cli:1.52.2` → `cli:typos-cli:1.53.0`); pins
   that do not track the ref are left alone;
3. prints the plan, the standardized commit subject, and a diff of
   `config/mirrors.yaml` — `--dry-run` stops here;
4. ensures `feat/YYYYMMDD`, created from the current `origin/main` (refusing if
   the working tree is already dirty, and asking for a new review when `main`
   was behind),
   edits `config/mirrors.yaml`, `sync`s at the new ref, `build`s, `verify`s, and
   commits `feat(mirror): bump <slug> from <old> to <new>`.

Every commit tracks a single mirror. To move several at once, use the bump
queue of the interface (`ctrl-a`): it still creates one commit per mirror. A bump whose
download or sync fails is undone. If upstream added a new hook without a pin yet, `bump`
leaves the synced files on `feat/YYYYMMDD` so you can set `pins:` and finish
with `harness-tui commit`.

### `commit` and `undo`

```bash
harness-tui commit [-m SUMMARY] [--dry-run] [--yes]
harness-tui undo [--yes]
```

`commit` runs `build` and `verify`, ensures `feat/YYYYMMDD`, inspects the diff
against `HEAD` to verify exactly one mirror or `originals` category changed,
generates the canonical commit message (`-m` sets a custom summary for
`fix(originals): <category> - <summary>`), and commits. `undo` resets `HEAD~1`
on `feat/*` only when the latest commit has not yet been pushed to `origin`.

### `pr` and `release`

```bash
harness-tui pr [--dry-run] [--yes]
harness-tui release [--pr NUMBER] [--dry-run] [--yes]
```

`pr` previews the standardized PR title and categorized commit summary, pushes
the `feat/*` branch, and creates (or updates) the open PR targeting `main`.
`release` selects an open PR targeting `main`, verifies it has no merge
conflicts, computes `vYYYY.MM.DD.N`, commits `CHANGELOG.md` onto the PR branch,
merges with `--merge --delete-branch --match-head-commit`, creates the tag and
GitHub Release on `main`, and returns the local checkout to `main`.

`release` refuses to run when the local PR branch has commits that are not on
`origin`, or when GitHub still has not said, after a few retries, whether the PR
conflicts. If a step fails, run it again: the version and changelog commit
already on the branch are reused, and a PR that was merged but never tagged is
offered first, publishing only the missing tag and GitHub Release.

### `sync` — re-download at the pinned ref

```bash
harness-tui sync [SEL...] [--commit SLUG=SHA] [--branch SLUG=NAME] [--no-resolve]
```

Downloads `{github_mirror_url}/{owner}/{repo}/archive/{ref}.zip`, keeps only
the whitelisted top-level files (hooks file, `LICENSE*`/`NOTICE`/`COPYING*`
plus `extra_files`), removes files upstream no longer ships, records
sha256/commit/branch/detected license in the lock. The archive is untrusted
input: read in memory, no symlinks, no path traversal, size-capped.
`--commit`/`--branch` record values without contacting the API; `--no-resolve`
skips the API entirely.

### `add` and `remove`

```bash
harness-tui add <owner>/<repo> --category <cat> [--ref REF] [--license SPDX] [--yes]
harness-tui remove <slug> [--yes]
```

`add` resolves a missing `--ref` (or `--ref latest`) to the newest stable
tag, declares the mirror in `config/mirrors.yaml`, syncs it and writes the lock
with the detected license. `remove` is the mirror image: entry out of the
manifest, directory deleted, empty parent org directory deleted. Hand
written hooks in `originals/` are never touched. `--license` overrides
detection for the first sync; without it the detected value lands in the
lock and the build validates the policy (strong copyleft refuses to mirror).

### `build` — generate the outputs

```bash
harness-tui build [--check]
```

Writes `.pre-commit-hooks.yaml` (upstream text spliced verbatim, with the
provenance banner per source), `docs/HOOKS.md`,
`THIRD_PARTY_NOTICES.md`, and one `README.md` per mirror. Before
writing anything it parses the finished manifest back and requires it to
hold exactly the hooks the rules produced, so a text splice can never ship
something else. `--check` compares bytes on disk and is the fail-fast
version used by automation.

### `diff` — what changed upstream

```bash
harness-tui diff <slug> [--to REF]
```

Commits and touched files between the pinned commit and the target, via the
GitHub compare API. `--to` is required for tag- and commit-pinned mirrors;
branch followers compare against their own branch head.

### `doctor` — the full report

```bash
harness-tui doctor [--fix] [--json]
```

Everything `verify` checks, plus: empty directories (leftovers of removed
mirrors), placeholder values in `config/catalog.yaml`, `gh` availability, and
mirrors last synced more than 90 days ago. `--fix` fills missing default
branches through the API (the one fix that is safe on its own) — after it,
run `build` so the regenerated READMEs pick up the new compare links.

### `list` and `theme`

```bash
harness-tui list [SEL...] [--json|--yaml|--toml]
harness-tui theme list | show [NAME] | dump [NAME] | path
```

`list` shows per-mirror status (`ok`, `unsynced`, `stale lock`,
`no hooks file`, `error`), pinned ref, short commit, license, exported hook
count. `theme list` prints every color role with a swatch and its purpose;
`theme dump` writes a complete, commented TOML theme ready to edit.

### Exit codes

| code | meaning |
| :--- | :--- |
| 0 | success |
| 1 | error, violation or stale outputs |
| 2 | usage error or a refused confirmation (non-interactive without `--yes`) |
| 3 | `check` only: updates are available |

---

## The interface

Run without a subcommand. The title bar displays the active branch and, while on
a `feat/*` work branch, the live commit count ahead of `main` (`feat/20261202
(+3 commits)`) plus any open PR badge. Four tabs,
`alt-1`/`alt-2`/`alt-3`/`alt-4` or `Tab`:

- **Mirrors** — outdated first (`v1.2 → v1.3`), then alphabetical, with
  type-to-filter, status symbols and a details pane (upstream, pinned ref and target, commit, sync date, license, pins with
  the proposed bump, dropped hooks). `ctrl-b` opens the fast-path bump preview
  for the selected mirror (auto-checking upstream when unchecked, showing pin
  changes and the exact commit message, with `v` to pick another tag, and
  committing on `feat/YYYYMMDD` upon confirmation); `ctrl-a` opens the **bump
  queue**: every outdated mirror in one review, `space` leaves one out, `ctrl-d`
  shows its diff, jumps that may break users are marked, and `enter`
  bumps them in sequence with one commit each, stopping at the first failure
  (what was committed stays) or, with `esc`, after the current mirror;
  `ctrl-d` shows the upstream compare in a scrollable reader; `ctrl-f`/`ctrl-r` check one or all; `ctrl-s`
  re-syncs; `ctrl-n` installs a mirror; `enter` edits ref, license and pins in
  place (then syncs, rebuilds and commits); `space` enables, or disables after confirmation; `ctrl-x`
  uninstalls after confirmation; `ctrl-o` opens the upstream URL; `ctrl-y`
  copies the slug; `ctrl-e` opens `config/mirrors.yaml` in `$EDITOR`; `ctrl-g` builds.
- **Hooks** — a tree that starts folded by category: category → source → hooks, with `←`/`→` (or `enter` on a
  group) folding and unfolding and type-to-filter over id, name, description and
  language. `space` toggles a hook or a single source group and commits on
  `feat/YYYYMMDD`; `ctrl-y` copies the consumer snippet (`      - id: ...`).
- **Doctor** — the findings from `doctor`, `ctrl-r` re-runs them, `enter` opens
  the full detail of a finding, `ctrl-f` applies the available fix and `ctrl-g`
  rebuilds.
- **Release** — the state of the batch: commits and which are not pushed yet, open
  PRs, next CalVer version and changelog preview. The first line names the next
  step (commit, open or update the PR, release, or publish an unfinished
  release) and `enter` runs it, always with a preview; `ctrl-r` refreshes.

Upstream checks are remembered per repository in the user cache directory, with
their age, and dropped when the mirror's ref or locked commit changes.

Global keys: `f1` help (grouped, with the symbol legend), `ctrl-p` command
palette (searchable, runs any action — including palette-only release workflow
commands: **Commit catalog change**, **Undo last catalog commit**, **Finalize
branch**, and **Generate Release**), `ctrl-t` theme picker with live preview
(`Enter` persists to `config.toml`), `ctrl-g` builds from any tab, arrows move,
`home`/`end` jump, `pgdn`/`pgup` half page, `ctrl-q` quits, `esc` steps back or
clears the filter. Errors that do not fit the title bar open in full. Every long operation shows a spinner, streams its progress into the log
line, and previews changes in a confirmation modal before mutating Git/GitHub.

The interface holds one lock on operations: while something runs, other
actions wait.

---

## Configuration

### `config/mirrors.yaml` (hand-edited)

```yaml
# Where repositories are downloaded from; per-entry override possible.
github_mirror_url: https://artifactory.example.com/github
# Ref followed by entries that declare none (default: main).
default_ref: main

mirrors:
  astral-sh/ruff-pre-commit:
    category: python            # required; also the directory name
    ref: v0.17.6                # tag, branch or commit; omit to follow default_ref
    license: Apache-2.0 OR MIT  # optional; overrides detection
    pins:                       # replaces additional_dependencies on build
      ruff-check: ruff==0.17.6
      ruff: [ruff==0.17.6, ruff-lsp==0.2.0]   # a list is fine too
    drop:                       # hooks not exported, with the reason
      - id: ruff
        reason: legacy alias
    overrides:                  # any other hook key, replaced on build
      ruff-check:
        args: [--fix]
    extra_files: [setup.py]     # extra top-level files to mirror
```

`upstream` defaults to `https://github.com/<slug>` and only needs setting
when the canonical repository lives elsewhere.

### `sync.lock.yaml` (per mirror, tool-owned)

```yaml
ref: v0.17.6
commit: 9026c9127e153371d7a78dfcb0c45ae2046a3d10
synced: "2026-11-30"
branch: main
license: Apache-2.0 OR MIT
files:
  .pre-commit-hooks.yaml: de4d...
  LICENSE-MIT: 5df3...
```

### User configuration

`~/.config/harness-tui/config.toml` (paths follow `XDG_CONFIG_HOME`):

```toml
theme = "dark"        # built-in name or a file in themes/
symbols = "unicode"   # or "ascii" for plain terminals

[colors]              # overrides on top of the theme
error = "red"
```

Themes are 25 named roles (`base`, `success`, `diff_add`, `key`, ...).
`harness-tui theme dump > ~/.config/harness-tui/themes/mine.toml` writes a
commented starting point; a theme file may inherit with `based_on = "light"`
and override only the roles it cares about. Values are `"#rrggbb"`, color
names or `"none"`. Headless output uses the same palette; `--no-color` and
`NO_COLOR` turn all of it off.

### Environment variables

| variable | effect |
| :--- | :--- |
| `HARNESS_MIRROR_TOKEN` | bearer token for the download mirror |
| `NO_COLOR` | disables every color |
| `EDITOR` / `VISUAL` | used by the interface's `ctrl-e` key |
| `HTTPS_PROXY`, `NO_PROXY`, ... | honored for mirror downloads |
| `GH_HOST`, `gh auth` | the GitHub API goes through the `gh` CLI |

---

## Development

```bash
npm --prefix cli-node test                # vitest, never touches the network
npm --prefix cli-node run typecheck
```

Both run on push when `cli-node/` changes. The layers:

| folder | what it holds |
| :--- | :--- |
| `src/domain/` | types and rules, without effects |
| `src/infra/` | files, YAML, `git`, `gh`, downloads |
| `src/app/` | the use cases, which return values and never print |
| `src/headless/`, `src/main.ts` | the command line |
| `src/tui/` | the interface: `keys` (bindings), `state`, `session` (actions), `views` (Ink) |
| `tests/` | the suite; `support.ts` has the fakes for Git, GitHub and downloads |

`node cli-node/bin/harness-tui.mjs --dump-frame frame.txt [--dump-tab hooks]`
renders one frame of the interface without a terminal, for layout checks.

- **Plans before effects**: every mutation (update, manifest edit) is a
  plain value first; `--dry-run`, the interface preview and the tests all
  consume the same plan.
- **Verified writes**: manifest edits are applied by an indentation-aware
  editor that preserves comments, then parsed back and compared with the
  intended model; a mismatch refuses to write. Generated outputs are
  parsed/compared before being written too.

## Troubleshooting

| symptom | cause and fix |
| :--- | :--- |
| `dependencies are missing` in a hook | run `npm ci --prefix cli-node` |
| `check`/`update` fail with a `gh` error | run `gh auth login`; the tool inherits `gh`'s host and token |
| `401/403` downloading an archive | the mirror needs credentials: `export HARNESS_MIRROR_TOKEN=...` |
| `404` on an archive URL | the pinned `ref` does not exist upstream; fix `ref` in `config/mirrors.yaml` and `sync` |
| `build` refuses with `X has no pinned dependency` | upstream added a hook; add it under `pins:` in `config/mirrors.yaml` (the doctor names it), then build |
| `lock is stale` | `config/mirrors.yaml` changed but the mirror was not re-downloaded: run `harness-tui sync <slug>` |
| generated files "out of date" | run `harness-tui build` and commit the result |
| interface colors look wrong over SSH/tmux | try `--no-color`, or set `symbols = "ascii"` in the config |

## Relation to the legacy Python tool

`runners/catalog.py` (`harness-catalog`) predates this tool. It does not
understand `config/mirrors.yaml` + `sync.lock.yaml` and is no longer wired into
any gate; the Python hook runners themselves are untouched and still
tested by `uv run pytest`.
