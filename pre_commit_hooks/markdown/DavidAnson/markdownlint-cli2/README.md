# DavidAnson/markdownlint-cli2 (internal mirror)

Upstream pre-commit hook definitions mirrored from [`https://github.com/DavidAnson/markdownlint-cli2`](https://github.com/DavidAnson/markdownlint-cli2).

## Upstream Sync Metadata

| Field | Value |
| :--- | :--- |
| **Upstream Repository** | https://github.com/DavidAnson/markdownlint-cli2 |
| **Synced Version / Tag** | `v0.25.0` |
| **Synced Commit SHA** | `f9ea9a3fc0aa` |
| **Last Synced Date** | 2026-12-21 |
| **License** | `MIT` (mirrored `LICENSE*` files below) |

## Quick Update Links

- **Releases / Tags:** https://github.com/DavidAnson/markdownlint-cli2/tags
- **Diff since last sync:** https://github.com/DavidAnson/markdownlint-cli2/compare/v0.25.0...main
- **Upstream `.pre-commit-hooks.yaml` history:** https://github.com/DavidAnson/markdownlint-cli2/commits?path=.pre-commit-hooks.yaml

## Synced Files & Local Modifications

- `.pre-commit-hooks.yaml` — verbatim copy from upstream `v0.25.0` (checksum recorded in `sync.lock.yaml`).
- `LICENSE` — verbatim copy from upstream `v0.25.0`.
- `sync.lock.yaml` — the commit, checksums and license that `harness-tui sync` recorded; do not edit by hand.
- `README.md` — generated from `config/mirrors.yaml` and `sync.lock.yaml` by `harness-tui build`; do not edit by hand.

### Pins

- `markdownlint-cli2`: `markdownlint-cli2@0.25.0`

Injected as `additional_dependencies` when consolidating the root manifest, because the upstream repository installs its own tool through its own package, which is not mirrored here.

## How to Update

1. Open the **Diff since last sync** link above and inspect changes to `.pre-commit-hooks.yaml` (and license files).
2. Run `harness-tui update DavidAnson/markdownlint-cli2` to move to a newer version (it moves `ref` and the pins in `config/mirrors.yaml`, syncs and rebuilds).
3. Review the **Pins** above against the upstream change (tool versions may need a bump).
4. Run `harness-tui build`.
