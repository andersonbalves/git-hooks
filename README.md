# git-hooks

Internal catalog of [pre-commit](https://pre-commit.com) hooks plus a skill
that sets repositories up with them. Built for an environment where public
repositories cannot be cloned, packages come from internal mirrors, and
machines run Windows, Linux and macOS.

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

Every tool version is pinned here; consumers override anything they need
(overrides replace manifest values — see docs/HOOKS.md). The full catalog is
generated in [`.pre-commit-hooks.yaml`](.pre-commit-hooks.yaml) and documented
in [docs/HOOKS.md](docs/HOOKS.md).

## Layout

```
mirrors.yaml                              the hand-maintained mirror catalog
pre_commit_hooks/<category>/originals/    hooks authored here (proprietary)
pre_commit_hooks/<category>/<org>/<repo>/ verbatim upstream mirrors + sync.lock.yaml + README
cli/                                      harness-tui: the Rust tooling (manifest, locks, TUI)
runners/                                  the Python package behind the hooks
tests/                                    pytest suite of runners and tooling
docs/                                     HOOKS, REGISTRIES, COVERAGE, BACKLOG
.agents/skills/pre-commit-harness/        the skill (self-contained directory)
```

Categories: `commons`, `python`, `javascript`, `golang`, `rust`, `config`
(json/yaml/toml/xml/ini/properties/CI), `markdown`, `html`, `shell`,
`docker`, `sql`, `notebooks`, `iac`.

## How the catalog works

Every mirror directory is a byte-exact copy of the upstream
`.pre-commit-hooks.yaml` and license files, checksummed in `sync.lock.yaml`.
The catalog of mirrors lives in [`mirrors.yaml`](mirrors.yaml); the tool
[`harness-tui`](cli/) maintains everything:

```bash
cargo run --manifest-path cli/Cargo.toml -- list        # mirrors and their sync state
cargo run --manifest-path cli/Cargo.toml -- verify      # rules + checksums + generated files (offline)
cargo run --manifest-path cli/Cargo.toml -- build       # consolidate sources -> manifest + docs
cargo run --manifest-path cli/Cargo.toml -- bump <org>/<repo>   # branch feat/YYYYMMDD, bump, rebuild, commit
cargo run --manifest-path cli/Cargo.toml -- commit      # build, verify and commit an originals/pins edit
cargo run --manifest-path cli/Cargo.toml -- pr          # push feat/* and open/update PR to main
cargo run --manifest-path cli/Cargo.toml -- release     # merge PR, update CHANGELOG.md, tag CalVer + release
cargo run --manifest-path cli/Cargo.toml                # the TUI
```

The full reference for the tool — building, installing, every command, the
interface, themes and troubleshooting — is in
[`cli/README.md`](cli/README.md).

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
- duplicate hook ids fail the build (pre-commit would silently keep the last);
- every hook that installs an environment must install exactly pinned
  dependencies; `language: docker`/`script` hooks cannot be mirrored;
- the independent Python commit guard (`catalog-commit-guard` /
  `catalog-commit-msg`) enforces at most one mirror or `originals` category per
  commit and standardized commit messages without invoking `harness-tui`.

## Maintaining

```bash
uv sync --extra dev                   # or: poetry install --extras dev
uv run pytest                         # the runners' own tests
uv run pre-commit run --all-files     # this repo's own gates (dogfood)
```

The pre-commit gate `catalog-build-check` runs `harness-tui verify` through
`cargo run --manifest-path cli/Cargo.toml`, so `cargo` must be on PATH; the
first run compiles `cli/` (~1 min), after that it is instant.

Update a mirror: run `harness-tui bump <org>/<repo>` (or press `ctrl-b` in the
TUI) — it ensures a `feat/YYYYMMDD` branch, bumps `ref` and tracked `pins` in
`mirrors.yaml`, syncs verbatim files, rebuilds outputs, verifies the catalog,
and creates a standardized commit. For `originals/` edits or manual `pins`
adjustments, finish with `harness-tui commit`. Finalize a work branch into a PR
with `harness-tui pr`, and cut a CalVer `vYYYY.MM.DD.N` release with
`harness-tui release`. When replicating to another GitHub Enterprise org, edit
`catalog.yaml` (`owner`, `repository_url`) and set `github_mirror_url` in
`mirrors.yaml`.

## The skill

`.agents/skills/pre-commit-harness/` instructs coding agents to configure
consumer repositories with this catalog: detect the stacks and available
runtimes, propose hooks, generate the consumer `.pre-commit-config.yaml`,
wire the native coverage thresholds (80/80 by default, always owned by the
repository) and verify the setup. The directory is self-contained so it can
move to the corporate skills repository unchanged.

## License

MIT for everything authored here. Mirrored files remain under their upstream
licenses — see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) and the
per-mirror `README.md`/`sync.lock.yaml`.
