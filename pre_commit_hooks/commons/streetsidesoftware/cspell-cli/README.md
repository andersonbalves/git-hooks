# streetsidesoftware/cspell-cli (internal mirror)

Upstream pre-commit hook definitions mirrored from [`https://github.com/streetsidesoftware/cspell-cli`](https://github.com/streetsidesoftware/cspell-cli).

## Upstream Sync Metadata

| Field | Value |
| :--- | :--- |
| **Upstream Repository** | https://github.com/streetsidesoftware/cspell-cli |
| **Synced Version / Tag** | `v10.5.0` |
| **Synced Commit SHA** | `30de585c7ffa` |
| **Last Synced Date** | 2026-11-28 |
| **License** | `MIT` (mirrored `LICENSE*` files below) |

## Quick Update Links

- **Releases / Tags:** https://github.com/streetsidesoftware/cspell-cli/tags
- **Upstream `.pre-commit-hooks.yaml` history:** https://github.com/streetsidesoftware/cspell-cli/commits?path=.pre-commit-hooks.yaml

## Synced Files & Local Modifications

- `.pre-commit-hooks.yaml` — verbatim copy from upstream `v10.5.0` (checksum recorded in `sync.yaml`).
- `LICENSE` — verbatim copy from upstream `v10.5.0`.
- `sync.yaml` — sync metadata and the adaptations the build applies (pins, drops, overrides).
- `README.md` — generated from `sync.yaml` by `harness-catalog build`; do not edit by hand.

### Pins

- `cspell`: `cspell-cli@10.5.0`

Injected as `additional_dependencies` when consolidating the root manifest, because the upstream repository installs its own tool through its own package, which is not mirrored here.

## How to Update

1. Open the **Diff since last sync** link above and inspect changes to `.pre-commit-hooks.yaml` (and license files).
2. Run `harness-catalog sync --only streetsidesoftware/cspell-cli` to refresh the mirrored files and the checksums in `sync.yaml`.
3. Review the **Pins** below against the upstream change (tool versions may need a bump).
4. Update the **Upstream Version / Tag** entry in the root `THIRD_PARTY_NOTICES.md` if the license changed, and run `harness-catalog build`.
