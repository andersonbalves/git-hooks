# bridgecrewio/checkov (internal mirror)

Upstream pre-commit hook definitions mirrored from [`https://github.com/bridgecrewio/checkov`](https://github.com/bridgecrewio/checkov).

## Upstream Sync Metadata

| Field | Value |
| :--- | :--- |
| **Upstream Repository** | https://github.com/bridgecrewio/checkov |
| **Synced Version / Tag** | `3.4.11` |
| **Synced Commit SHA** | `a8ee1c49faec` |
| **Last Synced Date** | 2026-11-28 |
| **License** | `Apache-2.0` (mirrored `LICENSE*` files below) |

## Quick Update Links

- **Releases / Tags:** https://github.com/bridgecrewio/checkov/tags
- **Upstream `.pre-commit-hooks.yaml` history:** https://github.com/bridgecrewio/checkov/commits?path=.pre-commit-hooks.yaml

## Synced Files & Local Modifications

- `.pre-commit-hooks.yaml` — verbatim copy from upstream `3.4.11` (checksum recorded in `sync.yaml`).
- `LICENSE` — verbatim copy from upstream `3.4.11`.
- `sync.yaml` — sync metadata and the adaptations the build applies (pins, drops, overrides).
- `README.md` — generated from `sync.yaml` by `harness-catalog build`; do not edit by hand.

### Pins

- `checkov`: `checkov==3.4.11`
- `checkov_diff`: `checkov==3.4.11`
- `checkov_secrets`: `checkov==3.4.11`

Injected as `additional_dependencies` when consolidating the root manifest, because the upstream repository installs its own tool through its own package, which is not mirrored here.

## How to Update

1. Open the **Diff since last sync** link above and inspect changes to `.pre-commit-hooks.yaml` (and license files).
2. Run `harness-catalog sync --only bridgecrewio/checkov` to refresh the mirrored files and the checksums in `sync.yaml`.
3. Review the **Pins** below against the upstream change (tool versions may need a bump).
4. Update the **Upstream Version / Tag** entry in the root `THIRD_PARTY_NOTICES.md` if the license changed, and run `harness-catalog build`.
