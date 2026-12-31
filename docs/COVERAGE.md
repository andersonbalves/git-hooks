# Coverage and test recipes

How the `task-run` and `diff-coverage` hooks plug into each stack. The
threshold lives with the repository's own tool — this catalog only runs the
command and propagates the exit code. All commands are non-interactive and
quiet by design (hooks run without a terminal).

## Stages

- `task-run` defaults to `stages: [pre-push, manual]`: commits stay fast, the
  push gate runs the tests. A repository that wants tests on every commit
  overrides `stages: [pre-commit]` — at the cost of slower commits.
- `diff-coverage` shares the same stages.
- Coverage applies to the **working tree** at pre-push time; with
  `task-run --require-clean-tree` the command refuses to run over unstaged
  edits, so what is measured is what is pushed.

## Python

```yaml
- id: task-run
  alias: tests
  args: [--cwd, ., --, uv, run, --no-sync, pytest,
         --cov=<package>, --cov-branch,
         --cov-report=xml:coverage.xml, --cov-fail-under=80]
- id: diff-coverage
  args: [coverage.xml, --fail-under=80]
```

- via Poetry: `poetry run pytest …`; via a plain venv: `.venv/bin/python -m pytest …`.
- coverage.py instead of pytest-cov: `coverage run -m pytest` + `coverage xml`
  (Cobertura) + `coverage report --fail-under=80` (exit 2).
- Do not use `--no-cov-on-fail`: it skips the threshold when tests fail.
- For diff coverage, `coverage.xml` must use stable relative paths
  (`[run] relative_files = true` with `source` set in the config file).

## JavaScript / TypeScript

```yaml
- id: task-run
  alias: tests
  args: [--cwd, ., --, npx, vitest, run, --coverage.enabled,
         --coverage.reporter=lcov, --coverage.thresholds.lines=80]
- id: diff-coverage
  args: [coverage/lcov.info, --fail-under=80]
```

- Jest: `npx jest --ci --coverage` with `--coverageThreshold='{"global":{"lines":80}}'`;
  reports in `coverage/lcov.info` (or clover.xml).
- c8: `npx c8 --all --reporter=lcov --check-coverage --lines 80 npm test`.
- Pre-install the coverage provider (`@vitest/coverage-v8`) in the project;
  Vitest otherwise prompts interactively.
- Related-tests selectors exist natively: jest `--changedSince=origin/main`,
  vitest `--changed origin/main`, `--findRelatedTests <files>` / `vitest related`.

## Java / Kotlin (Maven + JaCoCo)

The setup tool uses this when the POM has no JaCoCo. It needs no change there:

```yaml
- id: task-run
  alias: tests-maven
  args: [--cwd, ., --, ./mvnw, -B, -ntp, -q,
         "org.jacoco:jacoco-maven-plugin:0.8.16:prepare-agent", verify,
         "org.jacoco:jacoco-maven-plugin:0.8.16:report"]
- id: diff-coverage
  alias: diff-coverage-maven
  args: [target/site/jacoco/jacoco.xml, --fail-under=80, --src-roots, src/main/java]
```

- When the POM configures JaCoCo, call only `verify`: the agent must not be
  added twice.
- A total minimum belongs to the POM, in the `check` goal of
  `jacoco-maven-plugin` (`BUNDLE` rule, `LINE` counter, `COVEREDRATIO`).
- XML lands in `target/site/jacoco/jacoco.xml` per module; list each one in
  `diff-coverage`, with the module folders in `--src-roots`.
- Never use `-fn`; `-o` for offline when the mirror has everything cached.

## Java / Kotlin (Gradle + JaCoCo or Kover)

```yaml
- id: task-run
  alias: tests-gradle
  args: [--cwd, ., --, ./gradlew, --console=plain, -q, -PgitHooks=jacoco,
         check, jacocoTestReport]
```

- `-PgitHooks=jacoco` turns on the JaCoCo that the setup tool adds to a build
  without it; elsewhere it does nothing.
- JaCoCo of your own: `reports.xml.required = true` (XML is off by default;
  `build/reports/jacoco/test/jacocoTestReport.xml`). A total minimum is the rule
  of `jacocoTestCoverageVerification`, which **passes without one**; make `check`
  depend on it.
- Kover: `koverVerify` with `rule { minBound(80) }` (runs the tests itself).
- Tasks can be up-to-date-skipped; add `--rerun` when the hook must measure.

## Go

Go has no native threshold; `go-test-coverage` reads the cover profile and
enforces total/package/file **and diff** thresholds (`.testcoverage.yml`):

```yaml
- id: task-run
  alias: tests-go
  args: [--cwd, ., --, go, test, ./..., -coverprofile=coverage.out,
         -covermode=atomic, -count=1]
- id: go-test-coverage
```

`.testcoverage.yml`:

```yaml
profile: coverage.out
threshold:
  file: 70
  package: 80
  total: 80
diff:
  threshold: 80
```

- `-count=1` defeats the profile cache; `-coverpkg=./...` covers cross-package
  call paths.
- `diff-cover` cannot read Go cover profiles — use `go-test-coverage`'s
  `diff.threshold` instead of `diff-coverage`.

## Rust

```yaml
- id: task-run
  alias: tests-rust
  args: [--cwd, ., --, cargo, llvm-cov, --lcov, --output-path, lcov.info,
         --fail-under-lines, "80", --offline, -q]
- id: diff-coverage
  args: [lcov.info, --fail-under=80]
```

- Needs `cargo llvm-cov` (`cargo +stable install cargo-llvm-cov --locked`).
- The first run cleans and recompiles; `--no-clean` keeps artifacts between
  runs. Do not use `--ignore-run-fail`.

## .NET

```yaml
- id: task-run
  alias: tests-dotnet
  args: [--cwd, ., --, dotnet, test, /p:CollectCoverage=true,
         /p:CoverletOutputFormat=cobertura, /p:Threshold=80,
         /p:ThresholdType=line, /p:ThresholdStat=total, --no-restore,
         --nologo, -v, q]
```

- The VSTest collector (`--collect:"XPlat Code Coverage"`) does **not**
  enforce thresholds; use `coverlet.msbuild` properties as above
  (`ThresholdStat=total` for a project-wide gate — the default is
  per-module minimum).
- `coverlet.msbuild` writes `coverage.cobertura.xml` in each test project's
  directory (`TestResults/<guid>/` is the VSTest collector's). `diff-coverage`
  does not expand globs: list every report, or merge them with
  ReportGenerator (`-reporttypes:Cobertura`).

## diff-coverage semantics

- Inside a push: exactly `PRE_COMMIT_FROM_REF..PRE_COMMIT_TO_REF` (the range
  being pushed) through `--diff-file`; staged, unstaged and untracked changes
  are ignored.
- Outside a push: diff-cover's own default — `origin/main...HEAD` plus staged
  and unstaged changes; `--compare-branch <ref>` selects another branch
  (merge-base, three-dot).
- `--fail-under` is the percentage; `--minimum-change` skips enforcement when
  the diff is tiny; `--include`/`--exclude` filter files.
- Reports understood: Cobertura XML, JaCoCo XML, Clover XML, LCOV — i.e.
  everything the recipes above emit except Go's cover profile.
