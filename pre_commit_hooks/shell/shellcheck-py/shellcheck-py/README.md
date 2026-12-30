# shellcheck-py/shellcheck-py (internal mirror)

Upstream pre-commit hook definitions mirrored from [`https://github.com/shellcheck-py/shellcheck-py`](https://github.com/shellcheck-py/shellcheck-py).

## Upstream Sync Metadata

| Field | Value |
| :--- | :--- |
| **Upstream Repository** | https://github.com/shellcheck-py/shellcheck-py |
| **Synced Version / Tag** | `v0.12.0.1` |
| **Synced Commit SHA** | `8dc88d495a00` |
| **Last Synced Date** | 2026-12-21 |
| **License** | `MIT` (mirrored `LICENSE*` files below) |

## Quick Update Links

- **Releases / Tags:** https://github.com/shellcheck-py/shellcheck-py/tags
- **Diff since last sync:** https://github.com/shellcheck-py/shellcheck-py/compare/v0.12.0.1...main
- **Upstream `.pre-commit-hooks.yaml` history:** https://github.com/shellcheck-py/shellcheck-py/commits?path=.pre-commit-hooks.yaml

## Synced Files & Local Modifications

- `.pre-commit-hooks.yaml` — verbatim copy from upstream `v0.12.0.1` (checksum recorded in `sync.lock.yaml`).
- `LICENSE` — verbatim copy from upstream `v0.12.0.1`.
- `sync.lock.yaml` — the commit, checksums and license that `harness-tui sync` recorded; do not edit by hand.
- `README.md` — generated from `config/mirrors.yaml` and `sync.lock.yaml` by `harness-tui build`; do not edit by hand.

### Pins

- `shellcheck`: `shellcheck-py==0.12.0.1`

Injected as `additional_dependencies` when consolidating the root manifest, because the upstream repository installs its own tool through its own package, which is not mirrored here.

## How to Update

1. Open the **Diff since last sync** link above and inspect changes to `.pre-commit-hooks.yaml` (and license files).
2. Run `harness-tui update shellcheck-py/shellcheck-py` to move to a newer version (it moves `ref` and the pins in `config/mirrors.yaml`, syncs and rebuilds).
3. Review the **Pins** above against the upstream change (tool versions may need a bump).
4. Run `harness-tui build`.
