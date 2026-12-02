# Consumer configuration — a complete example

Fragments for a polyglot monorepo; trim per repository. `<REPO_URL>` /
`<LATEST_TAG>` come from the catalog repository (catalog.yaml / its README).

```yaml
default_install_hook_types: [pre-commit, commit-msg, pre-push]
default_language_version:
  python: python3

repos:
  - repo: <REPO_URL>
    rev: <LATEST_TAG>
    hooks:
      # ---- hygiene (all repositories) ----
      - id: trailing-whitespace
      - id: end-of-file-fixer
      - id: check-merge-conflict
      - id: check-case-conflict
      - id: check-added-large-files
        args: [--maxkb=1024]
      - id: check-illegal-windows-names
      - id: check-yaml
      - id: check-json
      - id: check-toml
      - id: no-commit-to-branch          # commit gate for protected branches
        args: [--branch, main]

      # ---- secrets ----
      - id: gitleaks

      # ---- config / CI ----
      - id: yamllint
      - id: check-github-workflows
      - id: check-github-workflows-require-timeout

      # ---- python project ----
      - id: ruff-check
        args: [--fix, --exit-non-zero-on-fix]
        files: ^py-service/
      - id: ruff-format
        files: ^py-service/
      - id: mypy
        args: [--ignore-missing-imports]
        files: ^py-service/
      - id: task-run
        alias: py-tests
        files: ^py-service/
        args: [--cwd, py-service, --require-clean-tree, --,
               uv, run, --no-sync, pytest, --cov=service, --cov-branch,
               --cov-report=xml:coverage.xml, --cov-fail-under=80]
      - id: diff-coverage
        alias: py-diff-cov
        files: ^py-service/
        args: [coverage.xml, --fail-under=80]

      # ---- node project ----
      - id: biome-check
        files: ^web-app/
      - id: oxlint
        files: ^web-app/
      - id: task-run
        alias: web-tests
        files: ^web-app/
        args: [--cwd, web-app, --require-clean-tree, --,
               npx, vitest, run, --coverage.enabled,
               --coverage.reporter=lcov, --coverage.thresholds.lines=80]
      - id: diff-coverage
        alias: web-diff-cov
        files: ^web-app/
        args: [web-app/coverage/lcov.info, --fail-under=80]

      # ---- go project ----
      - id: golangci-lint
        files: ^api/
      - id: go-mod-tidy
        files: ^api/
      - id: go-test-coverage
        files: ^api/                    # thresholds live in api/.testcoverage.yml

      # ---- rust project ----
      - id: fmt
        files: ^cli/
      - id: cargo-check
        files: ^cli/
      - id: cargo-llvm-cov
        files: ^cli/

      # ---- commits ----
      - id: commitizen
      - id: commitizen-branch
      - id: no-push-to-branch           # push gate for protected branches
        args: [--branch, main, --pattern, '^release/']
```

Same hook twice: `alias` must differ, and each entry carries its own
`files`/`args` (overrides replace the manifest values). Expensive tools go to
`stages: [manual]` and run via `pre-commit run --hook-stage manual <id>`.
