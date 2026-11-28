# pre-commit/pygrep-hooks (internal mirror)

Upstream pre-commit hook definitions mirrored from [`https://github.com/pre-commit/pygrep-hooks`](https://github.com/pre-commit/pygrep-hooks).

## Upstream Sync Metadata

| Field | Value |
| :--- | :--- |
| **Upstream Repository** | https://github.com/pre-commit/pygrep-hooks |
| **Synced Version / Tag** | `v1.10.0` |
| **Synced Commit SHA** | `3a6eb0fadf60` |
| **Last Synced Date** | 2026-11-28 |
| **License** | `MIT` (mirrored `LICENSE*` files below) |

## Quick Update Links

- **Releases / Tags:** https://github.com/pre-commit/pygrep-hooks/tags
- **Upstream `.pre-commit-hooks.yaml` history:** https://github.com/pre-commit/pygrep-hooks/commits?path=.pre-commit-hooks.yaml

## Synced Files & Local Modifications

- `.pre-commit-hooks.yaml` — verbatim copy from upstream `v1.10.0` (checksum recorded in `sync.yaml`).
- `LICENSE` — verbatim copy from upstream `v1.10.0`.
- `sync.yaml` — sync metadata and the adaptations the build applies (pins, drops, overrides).
- `README.md` — generated from `sync.yaml` by `harness-catalog build`; do not edit by hand.

None: the exported manifest is the verbatim upstream definition.

## How to Update

1. Open the **Diff since last sync** link above and inspect changes to `.pre-commit-hooks.yaml` (and license files).
2. Run `harness-catalog sync --only pre-commit/pygrep-hooks` to refresh the mirrored files and the checksums in `sync.yaml`.
3. Review the **Pins** below against the upstream change (tool versions may need a bump).
4. Update the **Upstream Version / Tag** entry in the root `THIRD_PARTY_NOTICES.md` if the license changed, and run `harness-catalog build`.
