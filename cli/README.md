# harness-tui

The native tooling for this repository. One Rust binary that owns the whole
catalog workflow: the mirror catalog ([`mirrors.yaml`](../mirrors.yaml)),
the per-mirror locks (`sync.lock.yaml`), the generated files, their
verification, upstream update checks and an interactive interface.

Written for the environment this repository lives in: GitHub is reachable
only through its API, repositories are downloaded from an internal mirror
(Artifactory or alike), and machines run Windows, Linux and macOS.

---

## Requirements

| what | why | when |
| :--- | :--- | :--- |
| Rust ≥ 1.89 (`rustup`) | build and run | always |
| `gh` (GitHub CLI), authenticated | `check`, `update`, `sync` commit/branch resolution, `diff`, `doctor` | only when talking to the GitHub API |
| an `EDITOR`/`VISUAL` | the `e` key of the interface | only for that key |

Rust installs from [rustup.rs](https://rustup.rs). `gh` authenticates once
with `gh auth login`; the tool calls `gh api` underneath, so it inherits
your `GH_HOST` and token. Downloads go through the configured mirror, not
through GitHub, and honor `HTTPS_PROXY`/`NO_PROXY`. TLS trusts the
operating system's certificate store, so a corporate Artifactory with a
private CA works without extra setup.

## Building

```bash
# from the repository root
cargo build --release --manifest-path cli/Cargo.toml
# the binary lands in cli/target/release/harness-tui
```

To have it on `PATH` everywhere:

```bash
cargo install --path cli          # installs as ~/.cargo/bin/harness-tui
cargo install --path cli --force  # upgrade in place
```

`cargo run --manifest-path cli/Cargo.toml -- <args>` works too, and is what
the repository's own pre-commit hook does. That hook (and the pre-push
`fmt`/`clippy`/`test` gates) source `~/.cargo/env` when `cargo` is not yet
on `PATH`, so non-interactive shells work.

## Quick start

```bash
harness-tui                 # the interface (see below)
harness-tui list            # every mirror, one row each
harness-tui verify          # rules + checksums + generated files (offline)
harness-tui check           # ask GitHub which mirrors have updates
harness-tui update ruff-pre-commit          # move one mirror, preview first
harness-tui update --yes                    # update every outdated mirror
harness-tui build                           # regenerate the catalog files
```

## How the pieces fit

```
mirrors.yaml          your decisions: which upstream, which ref, pins, drops
   │  sync             download through github_mirror_url, detect the license
   ▼
sync.lock.yaml        what the decision resolved to: commit, sha256s, dates
   │  build           splice the mirrored files, apply pins/drops/overrides
   ▼
.pre-commit-hooks.yaml, docs/HOOKS.md, THIRD_PARTY_NOTICES.md, README.md
   │  verify          everything a pre-commit hook needs to trust the tree
   ▼
green
```

`mirrors.yaml` is the only file you edit by hand. Locks and generated
files are tool-owned; `verify` refuses to pass when they are stale.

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

- `mirrors.yaml` is valid (categories are directory names, dropped hooks
  are not pinned, ...);
- every mirror has its directory, hooks file and lock, and the lock's `ref`
  matches the manifest (a stale lock is an error);
- every mirrored file's sha256 matches the lock — mirrors are verbatim, a
  tampered file is an error with the fix in the hint;
- no hook ids are duplicated across the catalog, `pins`/`drop`/`overrides`
  name hooks that exist, every hook that builds an environment installs
  exactly pinned dependencies, no `language: docker/script` mirrors, no
  strong-copyleft licenses;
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
unreachable. This is what makes it scriptable:

```bash
harness-tui check || test $? -eq 3 && harness-tui update --yes
```

### `update` — move a mirror forward

```bash
harness-tui update [SEL...] [--to REF] [--dry-run] [--skip-pins] [--yes]
```

1. computes the target (or takes `--to`);
2. proposes every pin that mentions the old version (`ruff==0.17.6` →
   `ruff==0.18.0`, `cli:typos-cli:1.52.2` → `cli:typos-cli:1.53.0`); pins
   that do not track the ref are left alone;
3. prints the plan and a diff of `mirrors.yaml` — `--dry-run` stops here;
4. applies: one verified edit of `mirrors.yaml` (either every line lands or
   nothing is written), `sync` at the new ref, `build`, `verify`.

Exit `0` clean; `1` when a step failed (for example upstream added a hook
that has no pin yet — add it under `pins:` and run `build`, which is the
intended human step).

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
tag, declares the mirror in `mirrors.yaml`, syncs it and writes the lock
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
provenance banner per source), `docs/HOOKS.md` plus its copy inside the
skill, `THIRD_PARTY_NOTICES.md`, and one `README.md` per mirror. Before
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
mirrors), placeholder values in `catalog.yaml`, `gh` availability, and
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

Run without a subcommand. Three tabs, `1`/`2`/`3` or `Tab`:

- **Mirrors** — alphabetical, with a filter (`/`), status symbols and a
  details pane (upstream, pinned ref and target, commit, sync date,
  license, pins with the proposed bump, dropped hooks). `u` opens the
  update wizard (choose the target, review the diff, toggle the pin bumps,
  confirm); `U` updates every outdated mirror in one verified edit; `d`
  shows the upstream compare in a scrollable reader; `r`/`R` check one or
  all; `s` re-syncs; `a` adds a mirror (slug, category, ref); `p` edits the
  mirror in place — ref, license and pins, then sync + rebuild; `x` removes
  after confirmation; `o` opens the upstream in a browser; `y` copies the
  slug; `e` opens `mirrors.yaml` in `$EDITOR`; `g` builds.
- **Hooks** — a tree: category → source → hooks, with `h`/`l` (or `enter`
  on a group) folding and unfolding and search over id, name, description
  and language. The detail pane shows what pre-commit will run; `y` copies
  the consumer snippet (`      - id: ...`).
- **Doctor** — the findings from `doctor`, `r`/`R` re-runs them, `enter`
  opens the full detail of a finding, `f` applies the available fix and
  `g` rebuilds.

Global keys: `?` help (grouped, with the symbol legend), `:` command
palette (searchable, runs any action), `t` theme picker with live preview
(`Enter` persists to `config.toml`), `g` builds from any tab, `j`/`k` or
arrows move, `home`/`G` jump, `Ctrl-d`/`Ctrl-u` half page, `q` quits, `Esc`
closes whatever is open. Nothing is written without a preview and a
confirmation; every long operation shows a spinner, streams its progress
into the log line and can fail without losing the interface.

The interface holds one lock on operations: while something runs, other
actions wait.

---

## Configuration

### `mirrors.yaml` (repository root, hand-edited)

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
| `EDITOR` / `VISUAL` | used by the interface's `e` key |
| `HTTPS_PROXY`, `NO_PROXY`, ... | honored for mirror downloads |
| `GH_HOST`, `gh auth` | the GitHub API goes through the `gh` CLI |

---

## Development

```bash
cargo test --manifest-path cli/Cargo.toml                      # the suite
cargo test  --manifest-path cli/Cargo.toml policy              # one module
cargo clippy --manifest-path cli/Cargo.toml --all-targets -- -D warnings
cargo fmt --manifest-path cli/Cargo.toml
harness-tui --dump-frame /tmp/frame.txt [--theme light]        # no terminal
```

- **Layering**: `domain/` is pure (types, rules, license detection, ref
  math); `infra/` is effects (fs, YAML, `gh`, HTTP, zip); `app/` composes
  use cases that return values and never print; `headless/` and `tui/` are
  the two front ends. Tests instantiate use cases against `FakeGitHub` and
  in-memory zip fakes — the suite never touches the network.
- **Plans before effects**: every mutation (update, manifest edit) is a
  plain value first; `--dry-run`, the interface preview and the tests all
  consume the same plan.
- **Verified writes**: manifest edits are applied by an indentation-aware
  editor that preserves comments, then parsed back and compared with the
  intended model; a mismatch refuses to write. Generated outputs are
  parsed/compared before being written too.
- **The interface** follows a small Elm loop (`state`, `Message`, `update`),
  with views as pure functions; `--dump-frame` renders a frame through
  `TestBackend` for layout checks in development.
- The gates for this crate run in the repository's pre-push hook
  (`cargo-fmt`, `cargo-clippy`, `cargo-test`), so a push compiles, lints
  and tests it.

MSRV is 1.89. Notable dependencies: `ratatui` 0.30, `tokio`-free by design
(threads over async), `ureq` with the platform TLS verifier, `serde-saphyr`
for YAML, `clap` for the CLI.

## Troubleshooting

| symptom | cause and fix |
| :--- | :--- |
| `Executable cargo not found` in a hook | the hook already sources `~/.cargo/env`; check it exists (`rustup` installs it) or put `cargo` on `PATH` |
| `check`/`update` fail with a `gh` error | run `gh auth login`; the tool inherits `gh`'s host and token |
| `401/403` downloading an archive | the mirror needs credentials: `export HARNESS_MIRROR_TOKEN=...` |
| `404` on an archive URL | the pinned `ref` does not exist upstream; fix `ref` in `mirrors.yaml` and `sync` |
| `build` refuses with `X has no pinned dependency` | upstream added a hook; add it under `pins:` in `mirrors.yaml` (the doctor names it), then build |
| `lock is stale` | `mirrors.yaml` changed but the mirror was not re-downloaded: run `harness-tui sync <slug>` |
| generated files "out of date" | run `harness-tui build` and commit the result |
| interface colors look wrong over SSH/tmux | try `--no-color`, or set `symbols = "ascii"` in the config |

## Relation to the legacy Python tool

`runners/catalog.py` (`harness-catalog`) predates this binary. It does not
understand `mirrors.yaml` + `sync.lock.yaml` and is no longer wired into
any gate; the Python hook runners themselves are untouched and still
tested by `uv run pytest`.
