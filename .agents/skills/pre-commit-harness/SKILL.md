---
name: pre-commit-harness
description: Set up the internal pre-commit hook catalog in a repository - detect stacks, select hooks, generate .pre-commit-config.yaml, wire native test/coverage thresholds and verify the harness. Use whenever a repository should adopt the git-hooks catalog, when asked to "configure pre-commit", "set up hooks", "add linting/formatting gates", or to prepare a repository for safe AI-agent work with tests and coverage thresholds.
---

# pre-commit-harness

Configure the internal pre-commit catalog in a consumer repository. The
catalog lives in the `git-hooks` repository; this skill drives its adoption.
The role is **enabler, not enforcer**: propose and wire, but policy decisions
(branch names, message length limits, thresholds above the default) belong to
the repository owner — always present them as choices.

## Step 0 — prerequisites

1. Check `pre-commit --version`. Missing? Install it (prefer an existing
   package manager, ask which when unclear):
   - `uv tool install pre-commit` / `uvx pre-commit`
   - `pipx install pre-commit`
   - `pip install pre-commit` (project dev dependencies)
2. Read `references/catalog.md` — the hook catalog of the current catalog
   version (generated; do not edit).
3. Read `references/runtimes.md` for the runtime requirement of each `language`.

## Step 1 — detect the repository

Run the bundled script from the repository root:

```bash
python3 <skill_dir>/scripts/detect_stack.py
```

It reports detected stacks (by manifest markers), project roots and the
available runtimes. Then:

- **Runtimes decide availability**: enable only hooks whose runtime exists
  (`node`/`go`/`cargo` absent means pre-commit would download toolchains from
  the internet — see references/runtimes.md; offer those hooks but require
  explicit confirmation).
- **Monorepos**: one test/coverage entry per project root, each with a
  distinct `alias` and `files: ^<subdir>/`, running in its own `--cwd`.
- **JVM/dotnet detected**: the catalog has no hooks for them yet — say so
  and point to docs/BACKLOG.md; do not invent hooks.

## Step 2 — propose the selection

Default posture (fast commits, thorough push gate):

- **pre-commit** (fast, must not change runtime cost): hygiene
  (`trailing-whitespace`, `end-of-file-fixer`, `check-merge-conflict`,
  `check-case-conflict`, `check-added-large-files`,
  `check-illegal-windows-names`), secrets (`gitleaks`), plus per-stack
  formatters/linters for the detected stacks, plus `config` hooks
  (`yamllint`, `check-jsonschema` variants for the CI files in use).
- **commit-msg**: one validator — `commitizen` by default; `commitlint` when
  the repository wants full conventional-commit linting with its own config
  (see references/commits.md). Both are proposed; the owner picks.
- **pre-push**: `task-run` entries for tests (with the native coverage
  threshold wired, 80/80 suggested), `diff-coverage` where a coverage report
  exists, `commitizen-branch` (or `commitlint-range`), optionally
  `no-push-to-branch` (owner defines the branches).
- **manual**: expensive tools (e.g. `pip-audit`, link checkers) — run on
  demand, never silently.

Present the proposal as a table grouped by stage and let the owner trim it.
Every hook the owner keeps stays open: they can override `args`, `stages`,
`files`, `exclude` — an override **replaces** the manifest value (repeat
defaults you keep).

## Step 3 — generate `.pre-commit-config.yaml`

Write the config with this shape (fill from the actual selection):

```yaml
default_install_hook_types: [pre-commit, commit-msg, pre-push]
default_language_version:
  python: python3
repos:
  - repo: <REPO_URL>          # from catalog.yaml / the catalog's README
    rev: <LATEST_TAG>
    hooks:
      - id: trailing-whitespace
      - id: gitleaks
      - id: ruff-check
        args: [--fix, --exit-non-zero-on-fix]
      - id: task-run
        alias: tests
        args: [--cwd, ., --require-clean-tree, --, uv, run, --no-sync,
               pytest, --cov=<pkg>, --cov-branch,
               --cov-report=xml:coverage.xml, --cov-fail-under=80]
      - id: diff-coverage
        args: [coverage.xml, --fail-under=80]
      - id: commitizen
      - id: commitizen-branch
```

Rules:

- One `task-run` per project root (`alias` unique, `files: ^<subdir>/`,
  `args: [--cwd, <subdir>, ...]`).
- Test commands and thresholds are the **project's own native tooling** —
  see references/coverage-recipes.md for each stack's exact flags
  (JaCoCo/Kover, coverlet.msbuild, go-test-coverage, cargo llvm-cov,
  jest/vitest/c8). Never wrap thresholds in invented scripts.
- Go coverage: use `go-test-coverage` with a `.testcoverage.yml`
  (`threshold.total`, `diff.threshold`) — `diff-cover` cannot read Go
  profiles.
- GitLab CI / GitHub workflows present? Add the matching `check-jsonschema`
  ids. Dockerfiles? `hadolint`. Shell? `shellcheck` (+`shfmt-src`).
  Terraform? `terraform-fmt`, `terraform-validate`.

## Step 4 — wire the native thresholds

Adjust the project's own config so the threshold is enforced by the tool the
project already uses (80 is the suggested starting point, never a hard rule —
the owner decides, and ratcheting up from the current measured coverage is a
valid alternative):

- pytest: `--cov-fail-under` (or `[tool.coverage.report] fail_under`).
- jest/vitest: `coverageThreshold` / `coverage.thresholds`.
- Maven: JaCoCo `check` goal BUNDLE rule. Gradle: `jacocoTestCoverageVerification`.
- Go: `.testcoverage.yml`. Rust: `cargo llvm-cov --fail-under-lines`.
- .NET: coverlet.msbuild `Threshold`/`ThresholdStat=total`.

Commit the generated report files to `.gitignore` (`coverage.xml`,
`coverage/`, `lcov.info`, `target/site/jacoco`, `.coverage`) — hooks must not
lint generated reports.

## Step 5 — install and run

```bash
pre-commit install           # honors default_install_hook_types
pre-commit run --all-files   # first full pass
```

Fix what the first pass finds together with the owner (or add `exclude`
patterns for generated/vendored paths). `SKIP=<hook-id>` exists for one-off
runs; it is not part of the policy.

## Step 6 — leave the guardrails visible

Append a short section to the repository's `AGENTS.md` (or `CLAUDE.md`):

```markdown
## Commit/push gates (pre-commit)
- `pre-commit run --all-files` must pass before every commit.
- Never bypass the gates: no `--no-verify`, no `SKIP=`, no `core.hooksPath`
  changes. If a hook fails, fix the cause or update the hook config
  deliberately (that change is reviewable).
- Tests + coverage run on push (`task-run`); keep the working tree clean
  (`--require-clean-tree`).
```

Note the layering honestly: instructions guide, `commitizen-branch`
re-validates every commit in a push range (catching `--no-verify` commits),
and CI mirrors `pre-commit run --all-files` as the authoritative gate.

## Step 7 — verify the harness

1. `pre-commit validate-config`; `pre-commit run --all-files` green.
2. `meta` hooks (`check-hooks-apply`, `check-useless-excludes`) — offered in
   the consumer config.
3. Deliberate violation on a scratch branch: a trailing-whitespace file, a
   fake secret, a bad commit message → hooks fail; fix → pass.
4. Push to a scratch remote: `commitizen-branch` validates the range; a
   GitHub-style merge message is ignored.
5. Delete the scratch branch; keep the config and the AGENTS.md section.

## References (read on demand)

- `references/catalog.md` — full hook catalog (generated from the source
  manifest; authoritative).
- `references/runtimes.md` — runtime per `language`, mirror environment
  variables, the toolchain-download caveat.
- `references/coverage-recipes.md` — native test/coverage commands per stack.
- `references/commits.md` — commitizen vs commitlint, range validation,
  merge-commit ignores, the "no column limit" preset.
