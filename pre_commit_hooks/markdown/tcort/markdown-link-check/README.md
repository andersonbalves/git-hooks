# tcort/markdown-link-check (internal mirror)

Upstream pre-commit hook definitions mirrored from [`https://github.com/tcort/markdown-link-check`](https://github.com/tcort/markdown-link-check).

## Upstream Sync Metadata

| Field | Value |
| :--- | :--- |
| **Upstream Repository** | https://github.com/tcort/markdown-link-check |
| **Synced Version / Tag** | `v3.15.0` |
| **Synced Commit SHA** | `275c27c5035a` |
| **Last Synced Date** | 2026-11-28 |
| **License** | `ISC` (mirrored `LICENSE*` files below) |

## Quick Update Links

- **Releases / Tags:** https://github.com/tcort/markdown-link-check/tags
- **Upstream `.pre-commit-hooks.yaml` history:** https://github.com/tcort/markdown-link-check/commits?path=.pre-commit-hooks.yaml

## Synced Files & Local Modifications

- `.pre-commit-hooks.yaml` — verbatim copy from upstream `v3.15.0` (checksum recorded in `sync.yaml`).
- `LICENSE.md` — verbatim copy from upstream `v3.15.0`.
- `sync.yaml` — sync metadata and the adaptations the build applies (pins, drops, overrides).
- `README.md` — generated from `sync.yaml` by `harness-catalog build`; do not edit by hand.

### Pins

- `markdown-link-check`: `markdown-link-check@3.15.0`

Injected as `additional_dependencies` when consolidating the root manifest, because the upstream repository installs its own tool through its own package, which is not mirrored here.

## How to Update

1. Open the **Diff since last sync** link above and inspect changes to `.pre-commit-hooks.yaml` (and license files).
2. Run `harness-catalog sync --only tcort/markdown-link-check` to refresh the mirrored files and the checksums in `sync.yaml`.
3. Review the **Pins** below against the upstream change (tool versions may need a bump).
4. Update the **Upstream Version / Tag** entry in the root `THIRD_PARTY_NOTICES.md` if the license changed, and run `harness-catalog build`.
