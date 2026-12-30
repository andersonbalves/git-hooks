# git-hooks

Catalog of Git hooks that other repositories import, plus `harness-tui`, the
Node tool that maintains it. Layout and policies: `README.md`. Every command
and the layers of the tool: `cli-node/README.md`. `cli-setup/` is `git-hooks`,
the CLI that configures other repositories: `cli-setup/README.md`.

## Commands

```bash
uv sync --extra dev && npm ci --prefix cli-node && npm ci --prefix cli-setup   # setup (Node 24+)
uv run pytest                      # runners/ and catalog tests
task test                          # typecheck + vitest of cli-node/ and cli-setup/
task verify                        # catalog gate, offline
task build                         # regenerate the outputs
task bump -- <org>/<repo> --yes    # any harness-tui command; arguments after `--`
uv run prek run --all-files        # all pre-commit gates
```

Without Task: `node cli-node/bin/harness-tui.mjs <command>`. Commands that
mutate need `--yes` when there is no terminal; preview with `--dry-run`.

## Never edit by hand

- Generated: `config/generated/`, `.pre-commit-hooks.yaml`, `docs/HOOKS.md`,
  `THIRD_PARTY_NOTICES.md`, mirror `README.md`s. Change the source, then `build`.
- `pre_commit_hooks/<category>/<org>/<repo>/`: verbatim and checksummed. Adapt
  a mirror with `pins`/`drop`/`overrides` in `config/mirrors.yaml`.
- `sync.lock.yaml`: written by `sync`.

Hooks authored here live in `pre_commit_hooks/<category>/originals/`.

`cli-setup/` reads only `config/generated/hooks-catalog.json`, at a revision of the
catalog. It imports nothing from `cli-node/`.

## Commits

`runners/catalog_commit_guard.py` rejects commits that break these rules:

- One mirror or one `originals` category per commit, without unrelated files.
- Catalog subjects have fixed formats. Let `bump`, `add`, `remove` or `commit`
  write them; they also create the `feat/YYYYMMDD` branch.
- A runner used by an `originals` hook counts as that category; its tests may
  go in the same commit.
- `CHANGELOG.md` is committed alone, by `release`.
- Other changes use Conventional Commits, never the `(mirror)` or
  `(originals)` scope.

## Gotchas

- `harness-catalog` (`runners/catalog.py`) is legacy, although some generated
  headers still name it. Use `harness-tui`.
- Root `Cargo.toml`, `src/main.rs`, `go.mod` and `package.json` look unused, but
  consumers' Rust, Go and Node hooks need them to install.
- `runners/` is stdlib only: consumers install it with no dependencies.
