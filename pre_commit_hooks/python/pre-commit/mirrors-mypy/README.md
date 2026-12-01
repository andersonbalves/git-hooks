# pre-commit/mirrors-mypy (internal mirror)

Upstream pre-commit hook definitions mirrored from [`https://github.com/pre-commit/mirrors-mypy`](https://github.com/pre-commit/mirrors-mypy).

## Upstream Sync Metadata

| Field | Value |
| :--- | :--- |
| **Upstream Repository** | https://github.com/pre-commit/mirrors-mypy |
| **Synced Version / Tag** | `v2.4.1` |
| **Synced Commit SHA** | `ad26ebfa797f` |
| **Last Synced Date** | 2026-11-28 |
| **License** | `MIT` (mirrored `LICENSE*` files below) |

## Quick Update Links

- **Releases / Tags:** https://github.com/pre-commit/mirrors-mypy/tags
- **Diff since last sync:** https://github.com/pre-commit/mirrors-mypy/compare/v2.4.1...main
- **Upstream `.pre-commit-hooks.yaml` history:** https://github.com/pre-commit/mirrors-mypy/commits?path=.pre-commit-hooks.yaml

## Synced Files & Local Modifications

- `.pre-commit-hooks.yaml` — verbatim copy from upstream `v2.4.1` (checksum recorded in `sync.lock.yaml`).
- `LICENSE` — verbatim copy from upstream `v2.4.1`.
- `sync.lock.yaml` — the commit, checksums and license that `harness-tui sync` recorded; do not edit by hand.
- `README.md` — generated from `mirrors.yaml` and `sync.lock.yaml` by `harness-tui build`; do not edit by hand.

### Pins

- `mypy`: `mypy==2.4.1`

Injected as `additional_dependencies` when consolidating the root manifest, because the upstream repository installs its own tool through its own package, which is not mirrored here.

## How to Update

1. Open the **Diff since last sync** link above and inspect changes to `.pre-commit-hooks.yaml` (and license files).
2. Run `harness-tui update pre-commit/mirrors-mypy` to move to a newer version (it moves `ref` and the pins in `mirrors.yaml`, syncs and rebuilds).
3. Review the **Pins** above against the upstream change (tool versions may need a bump).
4. Run `harness-tui build`.
