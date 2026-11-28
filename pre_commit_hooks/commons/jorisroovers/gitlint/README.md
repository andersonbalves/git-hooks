# jorisroovers/gitlint (internal mirror)

Upstream pre-commit hook definitions mirrored from [`https://github.com/jorisroovers/gitlint`](https://github.com/jorisroovers/gitlint).

## Upstream Sync Metadata

| Field | Value |
| :--- | :--- |
| **Upstream Repository** | https://github.com/jorisroovers/gitlint |
| **Synced Version / Tag** | `v0.19.1` |
| **Synced Commit SHA** | `acc9d9de6369` |
| **Last Synced Date** | 2026-11-28 |
| **License** | `MIT` (mirrored `LICENSE*` files below) |

## Quick Update Links

- **Releases / Tags:** https://github.com/jorisroovers/gitlint/tags
- **Diff since last sync:** https://github.com/jorisroovers/gitlint/compare/v0.19.1...main
- **Upstream `.pre-commit-hooks.yaml` history:** https://github.com/jorisroovers/gitlint/commits?path=.pre-commit-hooks.yaml

## Synced Files & Local Modifications

- `.pre-commit-hooks.yaml` — verbatim copy from upstream `v0.19.1` (checksum recorded in `sync.yaml`).
- `LICENSE` — verbatim copy from upstream `v0.19.1`.
- `sync.yaml` — sync metadata and the adaptations the build applies (pins, drops, overrides).
- `README.md` — generated from `sync.yaml` by `harness-catalog build`; do not edit by hand.

### Pins

- `gitlint`: `gitlint==0.19.1`
- `gitlint-ci`: `gitlint==0.19.1`

Injected as `additional_dependencies` when consolidating the root manifest, because the upstream repository installs its own tool through its own package, which is not mirrored here.

## How to Update

1. Open the **Diff since last sync** link above and inspect changes to `.pre-commit-hooks.yaml` (and license files).
2. Run `harness-catalog sync --only jorisroovers/gitlint` to refresh the mirrored files and the checksums in `sync.yaml`.
3. Review the **Pins** below against the upstream change (tool versions may need a bump).
4. Update the **Upstream Version / Tag** entry in the root `THIRD_PARTY_NOTICES.md` if the license changed, and run `harness-catalog build`.
