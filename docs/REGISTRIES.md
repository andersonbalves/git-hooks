# Registries and mirrors

How the tools behind these hooks reach the package registries in an
environment where only internal mirrors (Artifactory, Nexus, ...) are
reachable, and which runtimes every hook needs on the machines that enable it.

## Runtime requirement per hook

pre-commit builds one environment per hook (`language` × `language_version`)
on every machine that runs the hook — dev or CI — and caches it in
`~/.cache/pre-commit`. Two consequences:

1. **Every enabled hook needs its runtime**, even in a repository where that
   language barely appears. Enabling the JS hooks on a Go service still
   requires Node on the machine.
2. A hook only downloads anything on **first use** (or when its pinned
   dependencies change). Disk usage grows with the number of enabled hooks;
   `pre-commit gc` cleans unused environments.

| `language` | Needs | Installs the tool from | Without the runtime, pre-commit… |
| :--- | :--- | :--- | :--- |
| `python` | Python (the one running pre-commit) | PyPI through the hook's own `pip` | — |
| `node` | Node + npm | npm | downloads Node from **nodejs.org** (nodeenv) |
| `golang` | Go | Go module proxy | downloads Go from **go.dev** |
| `rust` | Rust (cargo) | crates.io | bootstraps from **sh.rustup.rs** |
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
export PIP_INDEX_URL=https://artifactory.example.com/pypi/simple
```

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

pre-commit does not touch `GOPROXY`/`GOSUMDB`/`GOTOOLCHAIN` when the system Go
is on `PATH`.

### crates.io (`language: rust` hooks)

`~/.cargo/config.toml` (user-level, outside this repository):

```toml
[source.crates-io]
replace-with = "internal"

[source.internal]
registry = "sparse+https://artifactory.example.com/crates/index/"
```

pre-commit does not override cargo's sources when the system cargo exists.

### GitHub archives (`harness-catalog sync`)

`catalog.yaml` → `github_mirror` must serve the same path layout as github.com:

```yaml
github_mirror: https://github.example.com     # or https://github.com
archive_url: "{github_mirror}/{owner}/{repo}/archive/{ref}.zip"
github_api: null                              # optional REST API for commit SHAs
```

## Runtimes that download from the internet when absent

The one gap in a mirrored environment: `language: node`, `golang` and `rust`
hooks **bootstrap their toolchain** from nodejs.org / go.dev / sh.rustup.rs
when the runtime is not on `PATH`. nodeenv has no documented mirror variable,
and pre-commit passes no mirror flag. Therefore the skill's setup checklist
verifies `node`, `go` and `cargo` up front and the repository enables hooks
whose runtimes actually exist on every machine that runs the hooks.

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
