# sqlfluff/sqlfluff (internal mirror)

Upstream pre-commit hook definitions mirrored from [`https://github.com/sqlfluff/sqlfluff`](https://github.com/sqlfluff/sqlfluff).

## Upstream Sync Metadata

| Field | Value |
| :--- | :--- |
| **Upstream Repository** | https://github.com/sqlfluff/sqlfluff |
| **Synced Version / Tag** | `4.6.1` |
| **Synced Commit SHA** | `5e6c6e8b3ad2` |
| **Last Synced Date** | 2026-12-21 |
| **License** | `MIT` (mirrored `LICENSE*` files below) |

## Quick Update Links

- **Releases / Tags:** https://github.com/sqlfluff/sqlfluff/tags
- **Diff since last sync:** https://github.com/sqlfluff/sqlfluff/compare/4.6.1...main
- **Upstream `.pre-commit-hooks.yaml` history:** https://github.com/sqlfluff/sqlfluff/commits?path=.pre-commit-hooks.yaml

## Synced Files & Local Modifications

- `.pre-commit-hooks.yaml` — verbatim copy from upstream `4.6.1` (checksum recorded in `sync.lock.yaml`).
- `LICENSE.md` — verbatim copy from upstream `4.6.1`.
- `sync.lock.yaml` — the commit, checksums and license that `harness-tui sync` recorded; do not edit by hand.
- `README.md` — generated from `config/mirrors.yaml` and `sync.lock.yaml` by `harness-tui build`; do not edit by hand.

### Pins

- `sqlfluff-lint`: `sqlfluff==4.6.1`
- `sqlfluff-fix`: `sqlfluff==4.6.1`

Injected as `additional_dependencies` when consolidating the root manifest, because the upstream repository installs its own tool through its own package, which is not mirrored here.

## How to Update

1. Open the **Diff since last sync** link above and inspect changes to `.pre-commit-hooks.yaml` (and license files).
2. Run `harness-tui update sqlfluff/sqlfluff` to move to a newer version (it moves `ref` and the pins in `config/mirrors.yaml`, syncs and rebuilds).
3. Review the **Pins** above against the upstream change (tool versions may need a bump).
4. Run `harness-tui build`.
