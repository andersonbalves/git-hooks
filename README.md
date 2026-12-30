# git-hooks

Internal catalog of Git hooks, run with [prek](https://prek.j178.dev). Built
for an environment where public repositories cannot be cloned, packages come
from internal mirrors, and machines run Windows, Linux and macOS.

Other repositories import it as a single hook repository:

```yaml
repos:
  - repo: https://github.example.com/<your-org>/git-hooks
    rev: vYYYY.MM.DD.N       # a CalVer release tag of this repository
    hooks:
      - id: trailing-whitespace
      - id: ruff-check
      - id: gitleaks
```

The manifest keeps the pre-commit format, so repositories that still use
[pre-commit](https://pre-commit.com) can import it too.

In prek, take the basic hygiene hooks (`trailing-whitespace`, `check-yaml`,
...) from `repo: builtin` instead: they are native and install nothing.

Every tool version is pinned here; consumers override anything they need
(overrides replace manifest values — see docs/HOOKS.md). The full catalog is
generated in [`.pre-commit-hooks.yaml`](.pre-commit-hooks.yaml) and documented
in [docs/HOOKS.md](docs/HOOKS.md).

## Layout

```
mirrors.yaml                              the hand-maintained mirror catalog
profiles.yaml                             recommended hooks per language and strictness
pre_commit_hooks/<category>/originals/    hooks authored here (proprietary)
pre_commit_hooks/<category>/<org>/<repo>/ verbatim upstream mirrors + sync.lock.yaml + README
cli-node/                                 harness-tui: the Node tooling (manifest, locks, TUI)
runners/                                  the Python package behind the hooks
tests/                                    pytest suite of runners and tooling
docs/                                     HOOKS, REGISTRIES, COVERAGE, BACKLOG
```

Categories: `commons`, `python`, `javascript`, `golang`, `rust`, `config`
(json/yaml/toml/xml/ini/properties/CI), `markdown`, `html`, `shell`,
`docker`, `sql`, `notebooks`, `iac`.

## Which hooks to pick

[`profiles.yaml`](profiles.yaml) recommends hooks for `base`, `python`,
`node`, `go`, `rust`, `maven`, `gradle` (Java and Kotlin) and `dotnet` at
three levels: `light`, `default` and `strict`. Combine `base` with the
languages of the repository; the file's header says
how to turn that into a prek config, and `ask` lists what to settle with the
owner first.

## How the catalog works

Every mirror directory is a byte-exact copy of the upstream
`.pre-commit-hooks.yaml` and license files, checksummed in `sync.lock.yaml`.
The catalog of mirrors lives in [`mirrors.yaml`](mirrors.yaml); the tool
[`harness-tui`](cli-node/) maintains everything:

```bash
npm ci --prefix cli-node                      # once, and after its lock file changes
node cli-node/bin/harness-tui.mjs list        # mirrors and their sync state
node cli-node/bin/harness-tui.mjs verify      # rules + checksums + generated files (offline)
node cli-node/bin/harness-tui.mjs build       # consolidate sources -> manifest + docs
node cli-node/bin/harness-tui.mjs bump <org>/<repo>   # branch feat/YYYYMMDD, bump, rebuild, commit
node cli-node/bin/harness-tui.mjs commit      # build, verify and commit an originals/pins edit
node cli-node/bin/harness-tui.mjs pr          # push feat/* and open/update PR to main
node cli-node/bin/harness-tui.mjs release     # merge PR, update CHANGELOG.md, tag CalVer + release
node cli-node/bin/harness-tui.mjs             # the TUI
```

With [Task](https://taskfile.dev) installed, `task` opens the interface and
`task <command> -- <arguments>` runs any command, installing the packages first
when needed.

The full reference for the tool — installing, every command, the interface,
themes and troubleshooting — is in
[`cli-node/README.md`](cli-node/README.md).

`mirrors.yaml` states the intent per mirror: upstream, category, `ref`
(omitting it follows `default_ref`), license override, `pins`, `drop` and
`overrides`. What that intent resolved to on the last sync lives in each
mirror's `sync.lock.yaml` (commit, checksums, detected license) and is
written only by `harness-tui sync`. The generated root manifest carries a
provenance banner per source; `THIRD_PARTY_NOTICES.md` aggregates the
license texts.

Policies enforced by `harness-tui verify` (the pre-commit gate):

- mirrored files must match the recorded checksums (verbatim, never edited);
- mirrors need an identified permissive license — strong copyleft (GPL/AGPL/
  LGPL) or no-license upstreams become hooks in `originals/` instead;
- duplicate hook ids fail the build (pre-commit silently keeps the last);
- every hook that installs an environment must install exactly pinned
  dependencies; `language: docker`/`script` hooks cannot be mirrored;
- the independent Python commit guard (`catalog-commit-guard` /
  `catalog-commit-msg`) enforces at most one mirror or `originals` category per
  commit and standardized commit messages without invoking `harness-tui`.

## Maintaining

```bash
uv sync --extra dev                   # or: poetry install --extras dev
npm ci --prefix cli-node              # harness-tui, used by the gates
uv run pytest                         # the runners' own tests
uv run prek install                   # the Git hooks of this clone
uv run prek run --all-files           # this repo's own gates (dogfood)
```

The pre-commit gate `catalog-build-check` runs `harness-tui verify` with Node
(24 or newer), so `cli-node/` must have its packages installed.

Update a mirror: run `harness-tui bump <org>/<repo>` (or press `ctrl-b` in the
TUI) — it ensures a `feat/YYYYMMDD` branch, bumps `ref` and tracked `pins` in
`mirrors.yaml`, syncs verbatim files, rebuilds outputs, verifies the catalog,
and creates a standardized commit. For `originals/` edits or manual `pins`
adjustments, finish with `harness-tui commit`. Finalize a work branch into a PR
with `harness-tui pr`, and cut a CalVer `vYYYY.MM.DD.N` release with
`harness-tui release`. When replicating to another GitHub Enterprise org, edit
`catalog.yaml` (`owner`, `repository_url`) and set `github_mirror_url` in
`mirrors.yaml`.

## License

MIT for everything authored here. Mirrored files remain under their upstream
licenses — see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) and the
per-mirror `README.md`/`sync.lock.yaml`.
