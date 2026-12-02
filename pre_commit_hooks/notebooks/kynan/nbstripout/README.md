# kynan/nbstripout (internal mirror)

Upstream pre-commit hook definitions mirrored from [`https://github.com/kynan/nbstripout`](https://github.com/kynan/nbstripout).

## Upstream Sync Metadata

| Field | Value |
| :--- | :--- |
| **Upstream Repository** | https://github.com/kynan/nbstripout |
| **Synced Version / Tag** | `0.9.2` |
| **Synced Commit SHA** | `512fa4ac6e46` |
| **Last Synced Date** | 2026-11-28 |
| **License** | `MIT` (mirrored `LICENSE*` files below) |

## Quick Update Links

- **Releases / Tags:** https://github.com/kynan/nbstripout/tags
- **Upstream `.pre-commit-hooks.yaml` history:** https://github.com/kynan/nbstripout/commits?path=.pre-commit-hooks.yaml

## Synced Files & Local Modifications

- `.pre-commit-hooks.yaml` — verbatim copy from upstream `0.9.2` (checksum recorded in `sync.yaml`).
- `LICENSE.txt` — verbatim copy from upstream `0.9.2`.
- `sync.yaml` — sync metadata and the adaptations the build applies (pins, drops, overrides).
- `README.md` — generated from `sync.yaml` by `harness-catalog build`; do not edit by hand.

### Pins

- `nbstripout`: `nbstripout==0.9.2`

Injected as `additional_dependencies` when consolidating the root manifest, because the upstream repository installs its own tool through its own package, which is not mirrored here.

## How to Update

1. Open the **Diff since last sync** link above and inspect changes to `.pre-commit-hooks.yaml` (and license files).
2. Run `harness-catalog sync --only kynan/nbstripout` to refresh the mirrored files and the checksums in `sync.yaml`.
3. Review the **Pins** below against the upstream change (tool versions may need a bump).
4. Update the **Upstream Version / Tag** entry in the root `THIRD_PARTY_NOTICES.md` if the license changed, and run `harness-catalog build`.
