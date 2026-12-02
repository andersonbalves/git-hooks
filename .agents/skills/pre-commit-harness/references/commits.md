# Commit message validation

Two paths, both pinned in the catalog. The repository picks one; the other
can stay unused.

## commitizen (default, Python)

Hooks: `commitizen` (`commit-msg`) and `commitizen-branch` (`pre-push`).
`cz check` enforces Conventional Commits; `commitizen-branch` validates every
commit in the pushed range (`--rev-range $PRE_COMMIT_FROM_REF..$PRE_COMMIT_TO_REF`).

- Rules live in `[tool.commitizen]` of the repository (`conventional_commits: true`).
- Merge commits, `Revert …`, `fixup!`/`squash!`/`amend!` prefixes are skipped
  by prefix match.
- The range validation includes merge commits in the fetched log, then
  filters them by prefix — automatic merge messages are safe by default.
- Leniency knobs: `--allow-abort` (already in the hook), and prefix skipping
  via settings when needed.

## commitlint (strict, Node ≥ 22.12)

Hooks: `commitlint` (`commit-msg`, `--edit`) and `commitlint-range`
(`pre-push`; a shim that forwards `--from/--to` from the pre-commit
variables).

- Rules come from the repository's `commitlint.config.*`; the hook installs
  `@commitlint/config-conventional` so extending it is one import.
- Default ignores skip GitHub/GitLab/Bitbucket merge messages, reverts,
  fixup/squash/amend, semver and `[skip ci]` messages.
- `config-conventional` enforces `header-max-length: 100` and
  `body-max-line-length: 100`.

### The "no column limit" preset

For repositories that deliberately do not cap line length, disable the
length rules in `commitlint.config.js` (`0` disables a rule):

```js
module.exports = {
  extends: ["@commitlint/config-conventional"],
  rules: {
    "header-max-length": [0, "always", 100],
    "body-max-line-length": [0, "always", 100],
    "footer-max-line-length": [0, "always", 100],
  },
};
```

## The first push of a repository

When a push carries the repository's root commit (the first push to a brand
new remote), pre-commit switches to checking all files and exports no
`PRE_COMMIT_FROM_REF`/`PRE_COMMIT_TO_REF`. Then:

- `commitizen-branch` receives the literal `$PRE_COMMIT_…` string and fails
  with a git error (upstream behavior, mirrored faithfully). Work around it
  once with `SKIP=commitizen-branch git push`, or push a second commit so a
  range exists.
- `diff-coverage` (our runner) detects that no compare branch exists locally
  and skips with a warning instead of failing.

`commitlint-range` handles the same situation gracefully by design (its shim
checks that both refs exist before calling commitlint).

## Why the pre-push range matters

`git commit --no-verify` skips `pre-commit` and `commit-msg` — but not
`pre-push`. A range validator at pre-push re-checks every commit being
pushed, so a bypassed commit still fails the gate. Both `commitizen-branch`
and `commitlint-range` provide it; enable one of them whenever the commit-msg
validator is enabled.

Pre-commit exports at pre-push: `PRE_COMMIT_FROM_REF`/`PRE_COMMIT_TO_REF`
(the pushed range), `PRE_COMMIT_REMOTE_BRANCH`, `PRE_COMMIT_LOCAL_BRANCH`,
`PRE_COMMIT_REMOTE_NAME`, `PRE_COMMIT_REMOTE_URL`. New branches push the
commits reachable from the local tip; deleted refs are skipped.
