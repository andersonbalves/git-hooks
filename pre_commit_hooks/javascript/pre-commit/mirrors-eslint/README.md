# pre-commit/mirrors-eslint (internal mirror)

Upstream pre-commit hook definitions mirrored from [`https://github.com/pre-commit/mirrors-eslint`](https://github.com/pre-commit/mirrors-eslint).

## Upstream Sync Metadata

| Field | Value |
| :--- | :--- |
| **Upstream Repository** | https://github.com/pre-commit/mirrors-eslint |
| **Synced Version / Tag** | `v10.17.0` |
| **Synced Commit SHA** | `918ba831e73a` |
| **Last Synced Date** | 2026-12-21 |
| **License** | `MIT` (mirrored `LICENSE*` files below) |

## Quick Update Links

- **Releases / Tags:** https://github.com/pre-commit/mirrors-eslint/tags
- **Diff since last sync:** https://github.com/pre-commit/mirrors-eslint/compare/v10.17.0...main
- **Upstream `.pre-commit-hooks.yaml` history:** https://github.com/pre-commit/mirrors-eslint/commits?path=.pre-commit-hooks.yaml

## Synced Files & Local Modifications

- `.pre-commit-hooks.yaml` — verbatim copy from upstream `v10.17.0` (checksum recorded in `sync.lock.yaml`).
- `LICENSE` — verbatim copy from upstream `v10.17.0`.
- `sync.lock.yaml` — the commit, checksums and license that `harness-tui sync` recorded; do not edit by hand.
- `README.md` — generated from `config/mirrors.yaml` and `sync.lock.yaml` by `harness-tui build`; do not edit by hand.

None: the exported manifest is the verbatim upstream definition.

## How to Update

1. Open the **Diff since last sync** link above and inspect changes to `.pre-commit-hooks.yaml` (and license files).
2. Run `harness-tui update pre-commit/mirrors-eslint` to move to a newer version (it moves `ref` and the pins in `config/mirrors.yaml`, syncs and rebuilds).
3. Review the **Pins** above against the upstream change (tool versions may need a bump).
4. Run `harness-tui build`.
