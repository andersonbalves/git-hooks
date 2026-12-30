# kynan/nbstripout (internal mirror)

Upstream pre-commit hook definitions mirrored from [`https://github.com/kynan/nbstripout`](https://github.com/kynan/nbstripout).

## Upstream Sync Metadata

| Field | Value |
| :--- | :--- |
| **Upstream Repository** | https://github.com/kynan/nbstripout |
| **Synced Version / Tag** | `0.9.2` |
| **Synced Commit SHA** | `512fa4ac6e46` |
| **Last Synced Date** | 2026-11-28 |
| **License** | `MIT` (mirrored `LICENSE*` files below) |

## Quick Update Links

- **Releases / Tags:** https://github.com/kynan/nbstripout/tags
- **Diff since last sync:** https://github.com/kynan/nbstripout/compare/0.9.2...main
- **Upstream `.pre-commit-hooks.yaml` history:** https://github.com/kynan/nbstripout/commits?path=.pre-commit-hooks.yaml

## Synced Files & Local Modifications

- `.pre-commit-hooks.yaml` — verbatim copy from upstream `0.9.2` (checksum recorded in `sync.lock.yaml`).
- `LICENSE.txt` — verbatim copy from upstream `0.9.2`.
- `sync.lock.yaml` — the commit, checksums and license that `harness-tui sync` recorded; do not edit by hand.
- `README.md` — generated from `config/mirrors.yaml` and `sync.lock.yaml` by `harness-tui build`; do not edit by hand.

### Pins

- `nbstripout`: `nbstripout==0.9.2`

Injected as `additional_dependencies` when consolidating the root manifest, because the upstream repository installs its own tool through its own package, which is not mirrored here.

## How to Update

1. Open the **Diff since last sync** link above and inspect changes to `.pre-commit-hooks.yaml` (and license files).
2. Run `harness-tui update kynan/nbstripout` to move to a newer version (it moves `ref` and the pins in `config/mirrors.yaml`, syncs and rebuilds).
3. Review the **Pins** above against the upstream change (tool versions may need a bump).
4. Run `harness-tui build`.
