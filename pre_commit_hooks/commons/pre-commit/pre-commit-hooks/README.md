# pre-commit/pre-commit-hooks (internal mirror)

Upstream pre-commit hook definitions mirrored from [`https://github.com/pre-commit/pre-commit-hooks`](https://github.com/pre-commit/pre-commit-hooks).

## Upstream Sync Metadata

| Field | Value |
| :--- | :--- |
| **Upstream Repository** | https://github.com/pre-commit/pre-commit-hooks |
| **Synced Version / Tag** | `v6.0.0` |
| **Synced Commit SHA** | `3e8a8703264a` |
| **Last Synced Date** | 2026-11-28 |
| **License** | `MIT` (mirrored `LICENSE*` files below) |

## Quick Update Links

- **Releases / Tags:** https://github.com/pre-commit/pre-commit-hooks/tags
- **Diff since last sync:** https://github.com/pre-commit/pre-commit-hooks/compare/v6.0.0...main
- **Upstream `.pre-commit-hooks.yaml` history:** https://github.com/pre-commit/pre-commit-hooks/commits?path=.pre-commit-hooks.yaml

## Synced Files & Local Modifications

- `.pre-commit-hooks.yaml` — verbatim copy from upstream `v6.0.0` (checksum recorded in `sync.yaml`).
- `LICENSE` — verbatim copy from upstream `v6.0.0`.
- `sync.yaml` — sync metadata and the adaptations the build applies (pins, drops, overrides).
- `README.md` — generated from `sync.yaml` by `harness-catalog build`; do not edit by hand.

### Pins

- `check-added-large-files`: `pre-commit-hooks==6.0.0`
- `check-ast`: `pre-commit-hooks==6.0.0`
- `check-byte-order-marker`: `pre-commit-hooks==6.0.0`
- `check-builtin-literals`: `pre-commit-hooks==6.0.0`
- `check-case-conflict`: `pre-commit-hooks==6.0.0`
- `check-docstring-first`: `pre-commit-hooks==6.0.0`
- `check-executables-have-shebangs`: `pre-commit-hooks==6.0.0`
- `check-json`: `pre-commit-hooks==6.0.0`
- `check-shebang-scripts-are-executable`: `pre-commit-hooks==6.0.0`
- `pretty-format-json`: `pre-commit-hooks==6.0.0`
- `check-merge-conflict`: `pre-commit-hooks==6.0.0`
- `check-symlinks`: `pre-commit-hooks==6.0.0`
- `check-toml`: `pre-commit-hooks==6.0.0`
- `check-vcs-permalinks`: `pre-commit-hooks==6.0.0`
- `check-xml`: `pre-commit-hooks==6.0.0`
- `check-yaml`: `pre-commit-hooks==6.0.0`
- `debug-statements`: `pre-commit-hooks==6.0.0`
- `destroyed-symlinks`: `pre-commit-hooks==6.0.0`
- `detect-aws-credentials`: `pre-commit-hooks==6.0.0`
- `detect-private-key`: `pre-commit-hooks==6.0.0`
- `double-quote-string-fixer`: `pre-commit-hooks==6.0.0`
- `end-of-file-fixer`: `pre-commit-hooks==6.0.0`
- `file-contents-sorter`: `pre-commit-hooks==6.0.0`
- `fix-byte-order-marker`: `pre-commit-hooks==6.0.0`
- `fix-encoding-pragma`: `pre-commit-hooks==6.0.0`
- `forbid-new-submodules`: `pre-commit-hooks==6.0.0`
- `mixed-line-ending`: `pre-commit-hooks==6.0.0`
- `name-tests-test`: `pre-commit-hooks==6.0.0`
- `no-commit-to-branch`: `pre-commit-hooks==6.0.0`
- `requirements-txt-fixer`: `pre-commit-hooks==6.0.0`
- `sort-simple-yaml`: `pre-commit-hooks==6.0.0`
- `trailing-whitespace`: `pre-commit-hooks==6.0.0`

Injected as `additional_dependencies` when consolidating the root manifest, because the upstream repository installs its own tool through its own package, which is not mirrored here.

## How to Update

1. Open the **Diff since last sync** link above and inspect changes to `.pre-commit-hooks.yaml` (and license files).
2. Run `harness-catalog sync --only pre-commit/pre-commit-hooks` to refresh the mirrored files and the checksums in `sync.yaml`.
3. Review the **Pins** below against the upstream change (tool versions may need a bump).
4. Update the **Upstream Version / Tag** entry in the root `THIRD_PARTY_NOTICES.md` if the license changed, and run `harness-catalog build`.
