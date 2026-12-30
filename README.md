# git-hooks

A catalog of Git hooks that other repositories import as a single hook
repository, run with [prek](https://prek.j178.dev). It is built for
environments where public repositories cannot be cloned, packages come from
internal mirrors, and machines run Windows, Linux and macOS.

- **Using the hooks in your repository:** [Quick start](#quick-start)
- **Finding a hook:** [docs/HOOKS.md](docs/HOOKS.md)
- **Updating or adding hooks here:** [Maintaining the catalog](#maintaining-the-catalog)

## Quick start

1. Create `.pre-commit-config.yaml` in your repository:

   ```yaml
   default_stages: [pre-commit]

   repos:
     - repo: builtin              # native to prek, installs nothing
       hooks:
         - id: trailing-whitespace
         - id: end-of-file-fixer
         - id: check-yaml

     - repo: https://github.example.com/<your-org>/git-hooks
       rev: vYYYY.MM.DD.N         # a release tag of this repository
       hooks:
         - id: gitleaks
         - id: ruff-check
   ```

2. Install the Git hooks and run them once on everything:

   ```bash
   prek install
   prek run --all-files
   ```

Each hook needs its language's runtime (Python, Node, Go, ...) on the machine.
Behind a corporate mirror, read [docs/REGISTRIES.md](docs/REGISTRIES.md) first.

Tool versions are pinned here. You can override any hook property, but an
override **replaces** the catalog's value: when changing `args`, repeat the
defaults you want to keep.

**Using [pre-commit](https://pre-commit.com) instead of prek?** The catalog
works there too, but `repo: builtin` does not: take the hygiene hooks from this
repository as well.

### Which hooks to pick

[`profiles.yaml`](profiles.yaml) recommends hooks per stack. Combine `base` with
the languages of your repository (`python`, `node`, `go`, `rust`, `maven`,
`gradle`, `dotnet`) and pick one level:

| Level | What you get |
| :--- | :--- |
| `light` | hygiene, secrets and formatting |
| `default` | `light` + linting, commit messages, and tests on push |
| `strict` | `default` + types, coverage thresholds, vulnerable dependencies, and no direct push to the main branch |

It is a recipe to copy from, not a config you can reference. The file's header
explains how to assemble it, and `ask` lists what to settle with the
repository's owner.

## Documentation

| Document | Read it to |
| :--- | :--- |
| [docs/HOOKS.md](docs/HOOKS.md) | look up every hook: id, language, stages and default command |
| [docs/REGISTRIES.md](docs/REGISTRIES.md) | see the runtimes hooks need and point them at internal mirrors |
| [docs/COVERAGE.md](docs/COVERAGE.md) | set up tests and coverage per stack |
| [cli-node/README.md](cli-node/README.md) | use `harness-tui`, the tool that maintains the catalog |
| [docs/BACKLOG.md](docs/BACKLOG.md) | see known gaps and deferred work |
| [CHANGELOG.md](CHANGELOG.md) | see what changed in each release |

## Maintaining the catalog

### Setup

Needs Node 24+, Python 3.11+ and [uv](https://docs.astral.sh/uv/). Commands that
talk to GitHub also need an authenticated `gh`.

```bash
uv sync --extra dev                   # or: poetry install --extras dev
npm ci --prefix cli-node              # harness-tui, used by the gates
uv run prek install                   # the Git hooks of this clone
```

### Everyday commands

With [Task](https://taskfile.dev), `task` alone opens the interface, and
arguments go after `--`:

```bash
task list                       # mirrors and their sync state
task check                      # which mirrors have updates upstream
task bump -- <org>/<repo>       # update one mirror and commit it
task commit                     # build, verify and commit an originals/pins edit
task pr                         # push the branch and open or update its PR
task release                    # merge the PR, update the changelog, tag and publish
```

Without Task, run `node cli-node/bin/harness-tui.mjs <command>`. Commits go to a
`feat/YYYYMMDD` branch, one mirror or `originals` category each.

Before pushing:

```bash
uv run pytest                   # runners and catalog tests
task test                       # typecheck and tests of cli-node/
uv run prek run --all-files     # this repository's own gates
```

### How it works

Hooks come from two places: **mirrors**, byte-exact copies of an upstream's
`.pre-commit-hooks.yaml` and license files, and **originals**, written here.
`harness-tui` combines both into the root
[`.pre-commit-hooks.yaml`](.pre-commit-hooks.yaml), the file consumers read.

| Path | Contents | Edit by hand? |
| :--- | :--- | :--- |
| `mirrors.yaml` | each mirror's upstream, `ref`, `pins`, `drop` and `overrides` | yes |
| `profiles.yaml` | recommended hooks | yes |
| `catalog.yaml` | owner and URL of this repository | yes |
| `pre_commit_hooks/<category>/originals/` | hooks written here | yes |
| `runners/`, `tests/` | the Python package behind the hooks, and its tests | yes |
| `cli-node/` | `harness-tui` | yes |
| `pre_commit_hooks/<category>/<org>/<repo>/` | a mirror, with its `sync.lock.yaml` | no: `bump` or `sync` |
| `.pre-commit-hooks.yaml`, `docs/HOOKS.md`, `THIRD_PARTY_NOTICES.md` | generated files | no: `build` |

### Policies

The pre-commit gate runs `harness-tui verify`, which rejects:

- mirrored files that differ from their recorded checksums;
- mirrors without an identified license or under strong copyleft (GPL, AGPL,
  LGPL): write those as hooks in `originals/` instead;
- duplicate hook ids, because pre-commit silently keeps the last one;
- hooks that install dependencies without exact pins, and mirrored hooks with
  `language: docker` or `script`.

A separate guard, `runners/catalog_commit_guard.py`, enforces the commit
boundaries and the commit message format.

### Replicating to another organization

Set `owner` and `repository_url` in `catalog.yaml` and `github_mirror_url` in
`mirrors.yaml`, then run `task build`.

## License

MIT for everything written here. Mirrored files keep their upstream licenses:
see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
