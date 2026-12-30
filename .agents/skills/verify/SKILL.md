---
name: verify
description: Verify a change to git-hooks (cli-setup), the recommendations or a runner by configuring throwaway repositories and committing in them.
---

# Verify at the consumer's side

Use a throwaway repository outside this one. Only committed changes are seen.

```bash
export PREK_HOME=<scratch>/prek-home GIT_HOOKS_CATALOG=<path-of-this-clone>
node $GIT_HOOKS_CATALOG/cli-setup/bin/git-hooks.mjs --rev HEAD init --level default --yes
```

Then commit and push for real, or `prek run [--stage pre-push] <alias>`.

Flows worth driving: planted problem fails, clean code passes, removing the hooks
restores the build files byte by byte, `update` from an older revision, `doctor`.
The interface runs in `tmux -L <name>`.

## Gotchas

- `--rev` goes before the command, and is needed because release tags may predate the catalog file.
- Without `gradle` on PATH, use `~/.gradle/wrapper/dists/*/*/*/bin/gradle wrapper`.
- PMD ignores a variable called `unused`: plant another name.
- `tests-maven` writes `jacoco.xml` only if the project has tests.
- `commitizen-branch` fails on the first push to an empty remote: `SKIP=commitizen-branch`.
