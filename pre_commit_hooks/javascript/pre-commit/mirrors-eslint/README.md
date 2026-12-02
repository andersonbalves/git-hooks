# pre-commit/mirrors-eslint (internal mirror)

Upstream pre-commit hook definitions mirrored from [`https://github.com/pre-commit/mirrors-eslint`](https://github.com/pre-commit/mirrors-eslint).

## Upstream Sync Metadata

| Field | Value |
| :--- | :--- |
| **Upstream Repository** | https://github.com/pre-commit/mirrors-eslint |
| **Synced Version / Tag** | `v10.16.0` |
| **Synced Commit SHA** | `3b1ad41f0c7d` |
| **Last Synced Date** | 2026-11-28 |
| **License** | `MIT` (mirrored `LICENSE*` files below) |

## Quick Update Links

- **Releases / Tags:** https://github.com/pre-commit/mirrors-eslint/tags
- **Upstream `.pre-commit-hooks.yaml` history:** https://github.com/pre-commit/mirrors-eslint/commits?path=.pre-commit-hooks.yaml

## Synced Files & Local Modifications

- `.pre-commit-hooks.yaml` — verbatim copy from upstream `v10.16.0` (checksum recorded in `sync.yaml`).
- `LICENSE` — verbatim copy from upstream `v10.16.0`.
- `sync.yaml` — sync metadata and the adaptations the build applies (pins, drops, overrides).
- `README.md` — generated from `sync.yaml` by `harness-catalog build`; do not edit by hand.

None: the exported manifest is the verbatim upstream definition.

## How to Update

1. Open the **Diff since last sync** link above and inspect changes to `.pre-commit-hooks.yaml` (and license files).
2. Run `harness-catalog sync --only pre-commit/mirrors-eslint` to refresh the mirrored files and the checksums in `sync.yaml`.
3. Review the **Pins** below against the upstream change (tool versions may need a bump).
4. Update the **Upstream Version / Tag** entry in the root `THIRD_PARTY_NOTICES.md` if the license changed, and run `harness-catalog build`.
