# lycheeverse/lychee (internal mirror)

Upstream pre-commit hook definitions mirrored from [`https://github.com/lycheeverse/lychee`](https://github.com/lycheeverse/lychee).

## Upstream Sync Metadata

| Field | Value |
| :--- | :--- |
| **Upstream Repository** | https://github.com/lycheeverse/lychee |
| **Synced Version / Tag** | `f10ac2774dac100dfdbf014647487520a8ffe08d` |
| **Synced Commit SHA** | `f10ac2774dac` |
| **Last Synced Date** | 2026-11-28 |
| **License** | `Apache-2.0 OR MIT` (mirrored `LICENSE*` files below) |

## Quick Update Links

- **Releases / Tags:** https://github.com/lycheeverse/lychee/tags
- **Upstream `.pre-commit-hooks.yaml` history:** https://github.com/lycheeverse/lychee/commits?path=.pre-commit-hooks.yaml

## Synced Files & Local Modifications

- `.pre-commit-hooks.yaml` — verbatim copy from upstream `f10ac2774dac100dfdbf014647487520a8ffe08d` (checksum recorded in `sync.lock.yaml`).
- `LICENSE-APACHE` — verbatim copy from upstream `f10ac2774dac100dfdbf014647487520a8ffe08d`.
- `LICENSE-MIT` — verbatim copy from upstream `f10ac2774dac100dfdbf014647487520a8ffe08d`.
- `sync.lock.yaml` — the commit, checksums and license that `harness-tui sync` recorded; do not edit by hand.
- `README.md` — generated from `mirrors.yaml` and `sync.lock.yaml` by `harness-tui build`; do not edit by hand.

### Dropped hooks

- `lychee` — language `script` runs a bash file shipped in the upstream repository

## How to Update

1. Open the **Diff since last sync** link above and inspect changes to `.pre-commit-hooks.yaml` (and license files).
2. Run `harness-tui update lycheeverse/lychee` to move to a newer version (it moves `ref` and the pins in `mirrors.yaml`, syncs and rebuilds).
3. Review the **Pins** above against the upstream change (tool versions may need a bump).
4. Run `harness-tui build`.
