---
name: bump-mirrors
description: Update the mirrored hooks of this git-hooks catalog to newer upstream versions with harness-tui - find what is outdated, preview, bump one commit per mirror, open the PR and tell the user how to approve it, and recover when a bump stops halfway. Use whenever someone asks to bump, update or upgrade a mirror, a hook or a tool version in the catalog (ruff, gitleaks, typos...), asks which hooks are outdated, wants the catalog brought up to date, or has a bump that failed or was left uncommitted, even if they never say "bump".
---

# Bump mirrors

`harness-tui bump` does the mechanical work: it edits `config/mirrors.yaml`,
downloads, rebuilds, verifies and commits. Your part is choosing what to bump,
reading the preview for what the tool cannot judge, opening the PR and telling
the user how to approve it.

Run commands from the repository root. `H` below stands for
`node cli-node/bin/harness-tui.mjs`. If it reports missing dependencies, run
`npm ci --prefix cli-node`.

## 1. Prepare the branch

Check `git status -sb`. `bump` needs a clean tree and either `main` or a
`feat/*` branch.

- **On `main`**: go ahead; `bump` creates `feat/YYYYMMDD` from `origin/main`.
- **On `feat/*`**: `bump` reuses it without checking whether it was merged.
  Stay only if it is the batch in progress; if its PR was merged
  (`gh pr list --head <branch> --state merged`), switch to `main` first.
- **On any other branch**: switch to `main` if the tree is clean.
- **Dirty tree**: the changes are someone's work. Do not stash or discard them.
  If they are a half-finished bump, see step 4; otherwise ask.

## 2. Find the updates

```bash
H check --json              # every mirror; or name some: H check ruff-pre-commit
```

Exit code `3` means updates are available, not a failure; `1` means a mirror
was unreachable. Take the entries with `decision: update_available`. If the
user only asked what is outdated, report and stop here.

## 3. Preview and bump, one mirror at a time

```bash
H bump <org>/<repo> --dry-run     # add --to <ref> for a specific version
H bump <org>/<repo> --yes
```

The preview prints the whole `config/mirrors.yaml`; only the lines starting with `+`
or `-` matter. Before applying, look for:

- **Pins that stayed behind.** Only pins containing the old version move. Pins
  of another tool (`ty: uv==...`, the linters under `nbQA`) are deliberate:
  leave them. A pin of the mirrored tool itself that did not move needs
  attention.
- **A new major of a Go tool.** The module path carries the major
  (`.../gitleaks/v8@v8.30.1`), but only the version moves, giving `v8@v9.0.0`,
  which cannot install and which `verify` does not catch. Use the manual route
  below.
- **Possible breakage**: a new major, or a new minor on `0.x`. Run
  `H diff <org>/<repo> --to <ref>`, which also says when the hooks file
  changed. Still bump it, since the commit is local and reviewed in the PR, but
  flag it in the report.

Run bumps in sequence, never in parallel: they share the branch, the manifest
and the generated files. If one fails, resolve it before the next, because a
deferred bump leaves the tree dirty and blocks the others.

**Manual route**, when the pins need more than a version swap: be on the
`feat/*` branch, edit that mirror's `ref` and `pins` in `config/mirrors.yaml`, then
`H sync <org>/<repo>` and `H commit --yes`. It produces the same bump commit.

## 4. When a bump stops

| Message | What to do |
| :--- | :--- |
| `left uncommitted on ...` | Usually upstream added a hook without a pin. Add it under the mirror's `pins:`, following its siblings, then `H commit --yes`. If the hook cannot be mirrored (`language: docker` or `script`), add it under `drop:` with a reason. |
| `main was behind origin` | Nothing changed. Preview again and rerun. |
| `404; does the ref exist upstream?` | The tool already undid its edits. Check the tag name. |
| `gh` error or `unreachable` | Ask the user to run `gh auth login`. |
| `401`/`403` on a download | Ask the user to set `HARNESS_MIRROR_TOKEN`. |

To drop the last commit while it is not pushed, use `H undo --yes`. Do not
edit locks, mirrored files or generated files to make an error go away: they
are checksummed or regenerated, and `verify` will reject them. The same goes
for `--no-verify`.

## 5. Open the PR

Run `H verify` and `git log --oneline origin/main..HEAD`. The PR carries every
commit listed, so if one is not part of this batch, ask before pushing. Then:

```bash
H pr --dry-run
H pr --yes          # pushes the branch; opens the PR, or updates the open one
```

If some mirrors failed, open the PR with the ones that worked, once the tree is
clean. Skip the PR if nothing was committed or the user asked for local commits
only. If the push is rejected by a hook, fix the cause and rerun.

## 6. Tell the user how to approve

Stop here: approving is the user's decision, and `release` publishes a tag that
consumers use. Run it only if the user explicitly asks for the release.

People tend to press GitHub's merge button, which is the wrong way here: it
skips `CHANGELOG.md`, the CalVer tag and the GitHub Release, so consumers never
get the update and `release` cannot pick that PR up afterwards. `release` does
the approval and the merge itself, so say so explicitly.

End with this report, in the user's language:

```markdown
PR #<n>: <url>

| Mirror | From | To | Attention |
| :--- | :--- | :--- | :--- |
| <org>/<repo> | <old> | <new> | <may break: why, or empty> |

Skipped or failed: <mirror and reason, or omit the line>

**To approve:**
1. Review the PR on GitHub, starting with the rows marked above.
2. Do not use GitHub's merge button. From a clean checkout of this repository, run:
   `node cli-node/bin/harness-tui.mjs release --pr <n> --dry-run` to see the version and changelog, then
   `node cli-node/bin/harness-tui.mjs release --pr <n>` and confirm.

This updates the changelog, approves the PR (when you are not its author),
merges it, and publishes the tag and the GitHub Release.
To reject it, close the PR.
```
