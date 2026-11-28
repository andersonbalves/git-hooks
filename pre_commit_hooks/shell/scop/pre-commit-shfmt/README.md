# scop/pre-commit-shfmt (internal mirror)

Upstream pre-commit hook definitions mirrored from [`https://github.com/scop/pre-commit-shfmt`](https://github.com/scop/pre-commit-shfmt).

## Upstream Sync Metadata

| Field | Value |
| :--- | :--- |
| **Upstream Repository** | https://github.com/scop/pre-commit-shfmt |
| **Synced Version / Tag** | `v3.14.1-1` |
| **Synced Commit SHA** | `479be5958357` |
| **Last Synced Date** | 2026-11-28 |
| **License** | `MIT` (mirrored `LICENSE*` files below) |

## Quick Update Links

- **Releases / Tags:** https://github.com/scop/pre-commit-shfmt/tags
- **Upstream `.pre-commit-hooks.yaml` history:** https://github.com/scop/pre-commit-shfmt/commits?path=.pre-commit-hooks.yaml

## Synced Files & Local Modifications

- `.pre-commit-hooks.yaml` — verbatim copy from upstream `v3.14.1-1` (checksum recorded in `sync.yaml`).
- `LICENSE` — verbatim copy from upstream `v3.14.1-1`.
- `sync.yaml` — sync metadata and the adaptations the build applies (pins, drops, overrides).
- `README.md` — generated from `sync.yaml` by `harness-catalog build`; do not edit by hand.

### Dropped hooks

- `shfmt` — the python variant downloads the binary during setup.py; the golang variant `shfmt-src` is the registry-installable one

## How to Update

1. Open the **Diff since last sync** link above and inspect changes to `.pre-commit-hooks.yaml` (and license files).
2. Run `harness-catalog sync --only scop/pre-commit-shfmt` to refresh the mirrored files and the checksums in `sync.yaml`.
3. Review the **Pins** below against the upstream change (tool versions may need a bump).
4. Update the **Upstream Version / Tag** entry in the root `THIRD_PARTY_NOTICES.md` if the license changed, and run `harness-catalog build`.
