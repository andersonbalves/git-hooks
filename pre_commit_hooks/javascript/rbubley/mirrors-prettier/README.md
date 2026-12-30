# rbubley/mirrors-prettier (internal mirror)

Upstream pre-commit hook definitions mirrored from [`https://github.com/rbubley/mirrors-prettier`](https://github.com/rbubley/mirrors-prettier).

## Upstream Sync Metadata

| Field | Value |
| :--- | :--- |
| **Upstream Repository** | https://github.com/rbubley/mirrors-prettier |
| **Synced Version / Tag** | `v3.10.3` |
| **Synced Commit SHA** | `95bfc3e4fe1a` |
| **Last Synced Date** | 2026-12-21 |
| **License** | `MIT` (mirrored `LICENSE*` files below) |

## Quick Update Links

- **Releases / Tags:** https://github.com/rbubley/mirrors-prettier/tags
- **Diff since last sync:** https://github.com/rbubley/mirrors-prettier/compare/v3.10.3...main
- **Upstream `.pre-commit-hooks.yaml` history:** https://github.com/rbubley/mirrors-prettier/commits?path=.pre-commit-hooks.yaml

## Synced Files & Local Modifications

- `.pre-commit-hooks.yaml` — verbatim copy from upstream `v3.10.3` (checksum recorded in `sync.lock.yaml`).
- `LICENSE` — verbatim copy from upstream `v3.10.3`.
- `sync.lock.yaml` — the commit, checksums and license that `harness-tui sync` recorded; do not edit by hand.
- `README.md` — generated from `config/mirrors.yaml` and `sync.lock.yaml` by `harness-tui build`; do not edit by hand.

None: the exported manifest is the verbatim upstream definition.

## How to Update

1. Open the **Diff since last sync** link above and inspect changes to `.pre-commit-hooks.yaml` (and license files).
2. Run `harness-tui update rbubley/mirrors-prettier` to move to a newer version (it moves `ref` and the pins in `config/mirrors.yaml`, syncs and rebuilds).
3. Review the **Pins** above against the upstream change (tool versions may need a bump).
4. Run `harness-tui build`.
