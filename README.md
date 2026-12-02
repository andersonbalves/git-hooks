# git-hooks

Internal catalog of [pre-commit](https://pre-commit.com) hooks plus a skill
that sets repositories up with them. Built for an environment where public
repositories cannot be cloned, packages come from internal mirrors, and
machines run Windows, Linux and macOS.

Other repositories import it as a single hook repository:

```yaml
repos:
  - repo: https://github.example.com/<your-org>/git-hooks
    rev: vX.Y.Z              # a tag of this repository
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
pre_commit_hooks/<category>/originals/    hooks authored here (proprietary)
pre_commit_hooks/<category>/<org>/<repo>/ verbatim upstream mirrors + sync.yaml + README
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
`.pre-commit-hooks.yaml` and license files, checksummed in `sync.yaml`. The
tool [`harness-catalog`](runners/catalog.py) maintains it:

```bash
uv run harness-catalog build          # consolidate sources -> .pre-commit-hooks.yaml + docs
uv run harness-catalog build --check  # fail when generated outputs are stale
uv run harness-catalog sync           # refresh mirrors (zip through github_mirror)
uv run harness-catalog add <org>/<repo> --category <cat> --ref <tag>
uv run harness-catalog list           # status of every source
```

`sync.yaml` per mirror records upstream, ref, commit, license and checksums,
plus the adaptations the build injects when consolidating: `pins` (pinned
tool dependencies — required, because the upstream repo's own package is not
mirrored), `drop` (hooks that cannot work here, with the reason) and
`overrides`. The generated root manifest carries a provenance banner per
source; `THIRD_PARTY_NOTICES.md` aggregates the license texts.

Policies enforced by `build --check`:

- mirrored files must match the recorded checksums (verbatim, never edited);
- mirrors need an identified permissive license — strong copyleft (GPL/AGPL/
  LGPL) or no-license upstreams become hooks in `originals/` instead;
- duplicate hook ids fail the build (pre-commit would silently keep the last);
- every hook that installs an environment must install exactly pinned
  dependencies; `language: docker`/`script` hooks cannot be mirrored.

## Maintaining

```bash
uv sync --extra dev                   # or: poetry install --extras dev
uv run pytest                         # the tooling's own tests
uv run pre-commit run --all-files     # this repo's own gates (dogfood)
```

Update a mirror: change `ref` in its `sync.yaml` (or run `harness-catalog sync`),
adjust its `pins`, run `harness-catalog build`, commit. When replicating to
another GitHub Enterprise org, edit `catalog.yaml` (`owner`,
`repository_url`, `github_mirror`, `github_api`) and the `module` line in
`go.mod`.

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
per-mirror `README.md`/`sync.yaml`.
