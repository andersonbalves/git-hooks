# crate-ci/typos (internal mirror)

Upstream pre-commit hook definitions mirrored from [`https://github.com/crate-ci/typos`](https://github.com/crate-ci/typos).

## Upstream Sync Metadata

| Field | Value |
| :--- | :--- |
| **Upstream Repository** | https://github.com/crate-ci/typos |
| **Synced Version / Tag** | `v1.52.2` |
| **Synced Commit SHA** | `276087d9a4f0` |
| **Last Synced Date** | 2026-11-28 |
| **License** | `Apache-2.0 OR MIT` (mirrored `LICENSE*` files below) |

## Quick Update Links

- **Releases / Tags:** https://github.com/crate-ci/typos/tags
- **Diff since last sync:** https://github.com/crate-ci/typos/compare/v1.52.2...main
- **Upstream `.pre-commit-hooks.yaml` history:** https://github.com/crate-ci/typos/commits?path=.pre-commit-hooks.yaml

## Synced Files & Local Modifications

- `.pre-commit-hooks.yaml` — verbatim copy from upstream `v1.52.2` (checksum recorded in `sync.yaml`).
- `LICENSE-APACHE` — verbatim copy from upstream `v1.52.2`.
- `LICENSE-MIT` — verbatim copy from upstream `v1.52.2`.
- `sync.yaml` — sync metadata and the adaptations the build applies (pins, drops, overrides).
- `README.md` — generated from `sync.yaml` by `harness-catalog build`; do not edit by hand.

### Pins

- `typos`: `typos==1.52.2`
- `typos-src`: `cli:typos-cli:1.52.2`

Injected as `additional_dependencies` when consolidating the root manifest, because the upstream repository installs its own tool through its own package, which is not mirrored here.

### Dropped hooks

- `typos-docker` — language `docker` builds an image from the upstream repository itself

## How to Update

1. Open the **Diff since last sync** link above and inspect changes to `.pre-commit-hooks.yaml` (and license files).
2. Run `harness-catalog sync --only crate-ci/typos` to refresh the mirrored files and the checksums in `sync.yaml`.
3. Review the **Pins** below against the upstream change (tool versions may need a bump).
4. Update the **Upstream Version / Tag** entry in the root `THIRD_PARTY_NOTICES.md` if the license changed, and run `harness-catalog build`.
