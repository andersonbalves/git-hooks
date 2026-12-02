# DavidAnson/markdownlint-cli2 (internal mirror)

Upstream pre-commit hook definitions mirrored from [`https://github.com/DavidAnson/markdownlint-cli2`](https://github.com/DavidAnson/markdownlint-cli2).

## Upstream Sync Metadata

| Field | Value |
| :--- | :--- |
| **Upstream Repository** | https://github.com/DavidAnson/markdownlint-cli2 |
| **Synced Version / Tag** | `v0.24.2` |
| **Synced Commit SHA** | `d4df4cec471c` |
| **Last Synced Date** | 2026-12-02 |
| **License** | `MIT` (mirrored `LICENSE*` files below) |

## Quick Update Links

- **Releases / Tags:** https://github.com/DavidAnson/markdownlint-cli2/tags
- **Diff since last sync:** https://github.com/DavidAnson/markdownlint-cli2/compare/v0.24.2...main
- **Upstream `.pre-commit-hooks.yaml` history:** https://github.com/DavidAnson/markdownlint-cli2/commits?path=.pre-commit-hooks.yaml

## Synced Files & Local Modifications

- `.pre-commit-hooks.yaml` — verbatim copy from upstream `v0.24.2` (checksum recorded in `sync.lock.yaml`).
- `LICENSE` — verbatim copy from upstream `v0.24.2`.
- `sync.lock.yaml` — the commit, checksums and license that `harness-tui sync` recorded; do not edit by hand.
- `README.md` — generated from `mirrors.yaml` and `sync.lock.yaml` by `harness-tui build`; do not edit by hand.

### Pins

- `markdownlint-cli2`: `markdownlint-cli2@0.24.2`

Injected as `additional_dependencies` when consolidating the root manifest, because the upstream repository installs its own tool through its own package, which is not mirrored here.

## How to Update

1. Open the **Diff since last sync** link above and inspect changes to `.pre-commit-hooks.yaml` (and license files).
2. Run `harness-tui update DavidAnson/markdownlint-cli2` to move to a newer version (it moves `ref` and the pins in `mirrors.yaml`, syncs and rebuilds).
3. Review the **Pins** above against the upstream change (tool versions may need a bump).
4. Run `harness-tui build`.
