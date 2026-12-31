# Backlog

Research that was verified but deliberately deferred to a later wave, plus
known gaps of the first wave. Sources were checked on 2026-11-27/28; re-check
before picking an item up.

## Wave 2 — Java/Kotlin and .NET

Decided on 2026-11-28: dev machines cannot install toolchains, so JVM and .NET
get dedicated skills instead of `language: coursier`/`dotnet` hooks.

Done on 2026-12-21: the `maven`, `gradle` and `dotnet` profiles in
`config/recommendations.yaml` call the project's own build through `task-run`.

Done on 2026-12-30: `git-hooks` adds Spotless, JaCoCo, PMD, SpotBugs and detekt
to a Gradle or Maven build that lacks them, active only in the hooks.

### Java / Kotlin

- Nothing updates the tool versions in `builds` and in the Maven goals of
  `config/recommendations.yaml`.
- Verified upstream facts (no `.pre-commit-hooks.yaml` exists for any of
  them; ids below would be ours):
  - ktlint `com.pinterest.ktlint:ktlint-cli:1.8.0` (MIT; `.editorconfig`
    based; baseline caveat: a missing baseline file is created silently).
  - google-java-format `2.0.0` (Apache-2.0; JDK 21+; `--dry-run
    --set-exit-if-changed` as check mode).
  - checkstyle `14.4.0` (LGPL-2.1 → must be `system` or build-time; exit code
    is the error count, capped at 255).
  - PMD `7.30.0` (BSD-style; `SystemPrintln`, `AvoidPrintStackTrace`,
    `UnusedLocalVariable` catch agent leftovers).
  - detekt `1.23.8` / `2.0.0-alpha.6` (Apache-2.0; `ForbiddenMethodCall`
    (println), `ForbiddenComment` (TODO), `PrintStackTrace`).
  - SpotBugs `4.10.5` (LGPL-2.1 → needs compiled classes: pre-push/manual).
  - OWASP dependency-check Maven `13.0.0` (NVD database; pre-push/manual).
  - JaCoCo coverage verification (see docs/COVERAGE.md).
  - `coursier` alternative verified but rejected for wave 2: `language:
    coursier` needs `cs` on PATH, overrides `COURSIER_CACHE`, and honors
    `COURSIER_REPOSITORIES` / Maven `settings.xml` mirrors.

### .NET

- Adding the tools to a project was tried with SDK 10 and set aside by the owner:
  - CSharpier in the tool manifest works, and formats only the files it gets. The
    manifest is `dotnet-tools.json` in SDK 10, `.config/dotnet-tools.json` before.
  - `coverlet.msbuild` under a condition does not work. With `IsTestProject`,
    unset during `restore`, it passes without a report; with the test SDK as the
    condition, it changes `packages.lock.json` and breaks `restore --locked-mode`.
  - `dotnet-coverage` in the manifest works: one report for all test projects,
    nothing changed in them. It is proprietary, mentions data collection, and has
    no minimum of its own.
- Separate hook repository (a `language: dotnet` hook repository must itself
  be a packable .NET tool).
- Verified facts: CSharpier `1.4.2` (MIT; `check` subcommand exits 1; config
  `.csharpierrc*` or `.editorconfig`; official docs recommend `dotnet tool
  restore` + `dotnet tool run csharpier format` with `repo: local` hooks).
  `dotnet format` ships with the SDK (`--verify-no-changes`). NuGet Audit
  (NU1901–NU1905) fails builds via `WarningsAsErrors`; `<auditSources>`
  covers mirror scenarios (SDK 9.0.300+). coverlet thresholds only via
  `coverlet.msbuild` / `coverlet.console` (see docs/COVERAGE.md).

## Wave 2 — agent-tool guardrails

Blocking `--no-verify` / `SKIP` / `core.hooksPath` at the agent layer
(PreToolUse-style hooks and permission deny rules) is the tooling team's
call, not this repository's. Verified in research: Claude Code
(`.claude/settings.json` deny rules + hooks), Codex (`.codex/hooks.json`,
trust-on-hash), Cursor (`.cursor/hooks.json`, fail-open by default). Until
then `commitizen-branch` / `commitlint-range` revalidate every pushed commit
at pre-push.

## Wave 2 — upstream mirrors skipped in wave 1

- bash-script hooks (`pre-commit-terraform` ecosystem incl. tfsec/tflint/
  trivy/infracost wrappers; `lychee` bash variant): they run scripts shipped
  in the upstream repo — mirroring the manifest alone cannot work.
- `aquasecurity/tfsec`: has hooks, repo "now part of Trivy" (stale).
- `zizmor` upstream ships no hook definition (ours is in commons/originals).
- `kubeconform`: no upstream hooks; community hook is third-party.
- `html-validate`, `htmlhint`, `knip`, `sort-package-json`, `lockfile-lint`,
  `typescript`: no upstream hook definitions (ours cover them).
- `pre-commit/mirrors-typescript`, `mirrors-pyright`,
  `mirrors-dotnet`: do not exist. Pyright via `RobertCraigie/pyright-python`
  (Node downloaded at runtime by the wrapper — verify against mirrors first).
- `vladopajic/go-test-coverage`: no upstream hooks (ours covers it).
- `rustfmt`/`clippy`: rustfmt is not on crates.io; `language: system`
  pattern kept (doublify/pre-commit-rust is unlicensed → authored).

## Wave 2 — offline vulnerability databases

`pip-audit`, `govulncheck`, `cargo-audit`, `osv-scanner` and `dependency-
check` contact external advisory services at run time. Options to verify
against the corporate proxies: cached/air-gapped database modes
(`osv-scanner --offline-vulnerabilities`, dependency-check's
`nvdDatafeedUrl`), internal DB snapshots, or moving scans to CI only.

## Maintenance automation

- Done by `harness-tui` (cli-node/): `update` bumps `ref` + pins together,
  `sync` fills the default branch, per-mirror READMEs are generated with
  license links.
- Auto-generate the per-mirror README license links from the API when
  reachable (currently only the branch compare link comes from the API).
- Done by `git-hooks` (cli-setup/): writes and updates the consumer's
  configuration from the catalog.
- TUI: batch update from the update wizard (currently `U` applies the
  default targets; per-mirror target choice is in the wizard already).

## Small items

- `hyperlink` (broken link checker over HTML): no upstream hook; npm/cargo
  distributions exist — needs a decision on distribution.
- `mrtazz/checkmake`, `openstack/bashate`, `jumanjihouse/pre-commit-hooks`
  subset: useful, low priority.
- `trufflehog` (AGPL-3.0): excluded by the copyleft policy; gitleaks +
  detect-secrets cover the need.
- `commitizen`'s `-d/--use-default-range` exists (4.20.1); the
  `commitizen-branch` hook could migrate off `$PRE_COMMIT_*` expansion once
  confirmed in the pre-commit `entry` handling.
