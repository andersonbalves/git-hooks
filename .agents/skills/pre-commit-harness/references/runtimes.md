# Runtimes per `language`

pre-commit builds and caches one environment per hook on every machine
(dev/CI) that enables it. Consequences and mirror variables; the catalog's
own hooks never hardcode registry URLs.

| `language` | Needs | Tool installed from | Absent runtime behaviour |
| :--- | :--- | :--- | :--- |
| `python` | the Python running pre-commit | PyPI | — |
| `node` | Node + npm | npm | **downloads Node from nodejs.org** (nodeenv) |
| `golang` | Go | Go module proxy | **downloads Go from go.dev** |
| `rust` | cargo | crates.io | **bootstraps from sh.rustup.rs** |
| `system` / `unsupported` | binary on PATH | — | fails |
| `pygrep` / `fail` | nothing | — | — |
| `docker_image` | Docker | image registry | fails |
| `coursier` | `cs` + JVM | Maven Central | fails |
| `dotnet` | .NET SDK | NuGet | fails |

## Mirror variables (set machine-wide or in CI)

```bash
# PyPI (all python hooks)
export PIP_INDEX_URL=https://artifactory.example.com/pypi/simple
# npm (all node hooks)
export NPM_CONFIG_REGISTRY=https://artifactory.example.com/npm
# Go proxy
export GOPROXY=https://artifactory.example.com/go
export GOSUMDB=off
export GOTOOLCHAIN=local
```

Rust mirrors live in `~/.cargo/config.toml`
(`[source.crates-io] replace-with = "internal"`). pre-commit passes
`GOPROXY`/`GOSUMDB`/`GOTOOLCHAIN` and cargo's sources through untouched.

## The download gap

When `node`, `go` or `cargo` is missing, pre-commit fetches the toolchain
from the public internet; nodeenv has no documented mirror variable and
pre-commit passes no mirror flag. So:

1. Run the stack-detection script and check which runtimes exist.
2. Enable only hooks whose runtimes exist everywhere the config runs.
3. Offer internet-dependent hooks only with explicit confirmation.
4. Prefer `pygrep`/`fail` hooks when they cover the need (no environment).

## Cache hygiene

- Environments live in `~/.cache/pre-commit` (`PRE_COMMIT_HOME` to relocate).
- Rebuilt only when pins change; `pre-commit gc` removes unused ones.
- Each `language: node` hook pins its npm package (`additional_dependencies`),
  so npm resolution is deterministic through the mirror.
