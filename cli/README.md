# harness-tui

The native tooling for this repository: the mirror catalog
([`mirrors.yaml`](../mirrors.yaml)), the per-mirror locks
(`sync.lock.yaml`), the generated files, their verification and an
interactive interface. Single binary, no Python required.

```bash
cargo build --release --manifest-path cli/Cargo.toml   # one-time
alias harness-tui='target/release/harness-tui'          # or copy the binary
```

The repository's pre-commit gate (`catalog-build-check`) runs
`cargo run --manifest-path cli/Cargo.toml -- verify`, so a toolchain is
needed where commits happen; the hook sources `~/.cargo/env` when `cargo`
is not yet on `PATH`.

## Layout

```
src/domain/    types, catalog rules, license detection, ref math (pure)
src/infra/     effects: files, YAML, GitHub (gh api), downloads, zip
src/app/       use cases: build, verify, sync, check, update, add/remove, doctor
src/app/render the four generated outputs
src/headless/  output of the subcommands (tables, JSON, exit codes)
src/tui/       the interactive interface
```

The rule of thumb is the same one the repo already followed: decisions live
in `mirrors.yaml`, resolved state lives in locks, generated files are never
hand-edited, and `verify` is what a pre-commit hook runs.

## Commands

| command | what it does | exit |
| :--- | :--- | :--- |
| *(none)* | the interactive interface | |
| `list [SEL] [--outdated] [--json|--yaml|--toml]` | mirrors and their sync state | 0 |
| `verify [--strict] [--skip-generated]` | rules + checksums + generated files (offline) | 1 on error |
| `check [SEL]` | ask GitHub which mirrors have updates | **3** when updates exist |
| `diff SLUG [--to REF]` | what changed upstream since the pinned commit | 0 |
| `update [SEL] [--to REF] [--dry-run] [--skip-pins] [--yes]` | move refs + tracking pins, sync, rebuild | 0 |
| `sync [SEL] [--commit SLUG=SHA] [--branch SLUG=NAME] [--no-resolve]` | re-download verbatim files | 1 on failure |
| `add ORG/REPO --category CAT [--ref REF] [--license SPDX]` | mirror a new upstream | 0 |
| `remove SLUG` | drop a mirror (entry + directory) | 0 |
| `build [--check]` | regenerate manifest, docs, notices, READMEs | 1 when stale |
| `doctor [--fix] [--json]` | verify + environment + freshness | 1 on error |
| `theme list\|show\|dump\|path` | inspect and export the color themes | 0 |

`SEL` is zero or more slugs (`astral-sh/ruff-pre-commit`) or unique
repository names (`ruff-pre-commit`); empty means every mirror. stdout
carries results, stderr progress, so `--json | jq` works.

### The update flow

`check` proposes targets: the newest tag of the pinned family (semver order,
with a dash-suffix rule so `v4.0.0-alpha.3-1` never beats `alpha.8`), the
branch head for branch followers, or the newest stable release for mirrors
pinned by commit. `update` then edits `mirrors.yaml` (ref + every pin that
tracks the old version), re-downloads through `github_mirror_url`, records
commit/branch/license in the lock, and rebuilds. Hooks added upstream
surface as findings for a human to pin — the build refuses to ship them
unpinned, and `doctor` names them.

## The interface

Three tabs: **Mirrors** (list + details, `u` opens the update wizard, `d`
shows the upstream compare), **Hooks** (the 205 exported hooks, `y` copies
the consumer snippet), **Doctor** (findings, `f` applies the available
fix). `?` shows every key, `:` is a command palette, `t` previews themes
live, `e` opens `mirrors.yaml` in `$EDITOR`. Nothing is written without a
preview and a confirmation.

Colors come from one theme file: 25 roles (`theme dump` prints the TOML,
`theme list` shows what each is for), `dark` and `light` built in, user
themes in `~/.config/harness-tui/themes/`, overrides in `config.toml`.

## Development

```bash
cargo test --manifest-path cli/Cargo.toml        # the suite (offline, fakes)
cargo clippy --manifest-path cli/Cargo.toml --all-targets -- -D warnings
cargo fmt --manifest-path cli/Cargo.toml -- --check
harness-tui --dump-frame /tmp/frame.txt          # one frame, no terminal
```

The generator is validated against the catalog it produces: the manifest is
parsed back and must equal the rules' hooks; `docs/HOOKS.md` and
`THIRD_PARTY_NOTICES.md` are byte-compared in the test suite's fixtures.

The legacy Python tool (`harness-catalog`) still exists for the hook
runners; it does not know the manifest + locks layout and is not used by
the gates anymore.
