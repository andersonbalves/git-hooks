# Registries and mirrors

How the tools behind these hooks reach the package registries in an
environment where only internal mirrors (Artifactory, Nexus, ...) are
reachable, and which runtimes every hook needs on the machines that enable it.

## Runtime requirement per hook

prek builds the hook environments on every machine that runs the hooks — dev
or CI — and caches them in `~/.cache/prek` (`PREK_HOME` moves it). Two
consequences:

1. **Every enabled hook needs its runtime**, even in a repository where that
   language barely appears. Enabling the JS hooks on a Go service still
   requires Node on the machine.
2. A hook only downloads anything on **first use** (or when its pinned
   dependencies change). Disk usage grows with the number of enabled hooks;
   `prek cache gc` cleans unused environments.

| `language` | Needs | Installs the tool from | Without the runtime, prek… |
| :--- | :--- | :--- | :--- |
| `python` | `uv` + Python | PyPI through `uv` | downloads `uv` and Python |
| `node` | Node + npm | npm | downloads Node |
| `golang` | Go | Go module proxy | downloads Go |
| `rust` | Rust (cargo) | crates.io | downloads Rust through `rustup` |
| `system` / `unsupported` | the binary on `PATH` | nothing | fails |
| `script` / `unsupported_script` | the script inside the hook repository | nothing | — |
| `pygrep`, `fail` | nothing (pure Python) | nothing | — |
| `docker_image` | Docker | the image registry | fails |
| `coursier` | the `cs` binary + a JVM | Maven Central | fails |
| `dotnet` | the .NET SDK | NuGet (`dotnet tool install`) | fails |

The `pygrep` and `fail` hooks never install anything — prefer them when they
cover the need (e.g. `pygrep-hooks`).

## Mirror configuration per registry

All environment variables below pass through to the hook environments; set
them machine-wide (or in CI) once. Nothing in this repository hardcodes any
registry URL.

### PyPI (all `language: python` hooks)

```bash
export UV_DEFAULT_INDEX=https://artifactory.example.com/pypi/simple
```

prek installs Python hooks with `uv`, which ignores `PIP_INDEX_URL`. That
variable is only for repositories that still run the hooks with pre-commit.

### npm (all `language: node` hooks)

```bash
export NPM_CONFIG_REGISTRY=https://artifactory.example.com/npm
```

The hook environment gets its own `NPM_CONFIG_PREFIX`; `NPM_CONFIG_REGISTRY`
passes through untouched.

### Go module proxy (`language: golang` hooks)

```bash
export GOPROXY=https://artifactory.example.com/go
export GOSUMDB=off          # or GONOSUMCHECK, per your proxy's policy
export GOTOOLCHAIN=local    # never download a different toolchain
```

### crates.io (`language: rust` hooks)

`~/.cargo/config.toml` (user-level, outside this repository):

```toml
[source.crates-io]
replace-with = "internal"

[source.internal]
registry = "sparse+https://artifactory.example.com/crates/index/"
```

### GitHub archives (`harness-catalog sync`)

`config/catalog.yaml` → `github_mirror` must serve the same path layout as github.com:

```yaml
github_mirror: https://github.example.com     # or https://github.com
archive_url: "{github_mirror}/{owner}/{repo}/archive/{ref}.zip"
github_api: null                              # optional REST API for commit SHAs
```

## Runtimes that download from the internet when absent

prek downloads a missing runtime from the internet, which fails or bypasses
the mirrors in a closed environment. Turn that off in the consumer config, so
a missing runtime is a clear error instead:

```yaml
default_language_version:
  python: system
  node: system
  golang: system
  rust: system
```

Install `uv` beforehand and set `PREK_UV_SOURCE=none` so prek does not
download it either. Enable only hooks whose runtimes exist on every machine
that runs them.

## Versions and overrides

Every hook's tool version is pinned in this repository (`additional_dependencies`),
reviewed and bumped here — consumer repositories get reproducible checks
without pinning anything. A repository that needs a different version
overrides wholesale:

```yaml
- id: mypy
  additional_dependencies: [mypy==2.4.1, pandas==2.2.0]
```

Overrides **replace** the manifest value (they do not append), the same for
`args`: repeat the defaults you want to keep.

## Known registry gaps in the catalog

- `hadolint` runs through `hadolint-py` (wheel with the binary inside;
  Linux needs glibc ≥ 2.17 — no musl/Alpine wheel).
- `editorconfig-checker` runs through its npm distribution (binaries shipped
  in the package); the PyPI wrapper downloads from GitHub at install time and
  was rejected for that reason.
- `shfmt` uses the `shfmt-src` variant (`language: golang`); the PyPI
  wrapper's binary provenance is not verifiable.
- `shellcheck-py` and `taplo` ship platform wheels with the binary inside.
- `pip-audit`, `govulncheck` and `cargo-audit` query vulnerability databases
  (OSV, PyPI advisory API, GitHub advisory, RustSec) at run time — see
  BACKLOG.md for the offline story.
