# pre-commit/mirrors-prettier (internal mirror)

Upstream pre-commit hook definitions mirrored from [`https://github.com/pre-commit/mirrors-prettier`](https://github.com/pre-commit/mirrors-prettier).

## Upstream Sync Metadata

| Field | Value |
| :--- | :--- |
| **Upstream Repository** | https://github.com/pre-commit/mirrors-prettier |
| **Synced Version / Tag** | `v4.0.0-alpha.8` |
| **Synced Commit SHA** | `f12edd9c7be1` |
| **Last Synced Date** | 2026-11-28 |
| **License** | `MIT` (mirrored `LICENSE*` files below) |

## Quick Update Links

- **Releases / Tags:** https://github.com/pre-commit/mirrors-prettier/tags
- **Diff since last sync:** https://github.com/pre-commit/mirrors-prettier/compare/v4.0.0-alpha.8...main
- **Upstream `.pre-commit-hooks.yaml` history:** https://github.com/pre-commit/mirrors-prettier/commits?path=.pre-commit-hooks.yaml

## Synced Files & Local Modifications

- `.pre-commit-hooks.yaml` — verbatim copy from upstream `v4.0.0-alpha.8` (checksum recorded in `sync.lock.yaml`).
- `LICENSE` — verbatim copy from upstream `v4.0.0-alpha.8`.
- `sync.lock.yaml` — the commit, checksums and license that `harness-tui sync` recorded; do not edit by hand.
- `README.md` — generated from `mirrors.yaml` and `sync.lock.yaml` by `harness-tui build`; do not edit by hand.

### Pins

- `prettier`: `prettier@3.10.1`

Injected as `additional_dependencies` when consolidating the root manifest, because the upstream repository installs its own tool through its own package, which is not mirrored here.

## How to Update

1. Open the **Diff since last sync** link above and inspect changes to `.pre-commit-hooks.yaml` (and license files).
2. Run `harness-tui update pre-commit/mirrors-prettier` to move to a newer version (it moves `ref` and the pins in `mirrors.yaml`, syncs and rebuilds).
3. Review the **Pins** above against the upstream change (tool versions may need a bump).
4. Run `harness-tui build`.
