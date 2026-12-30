# google/osv-scanner (internal mirror)

Upstream pre-commit hook definitions mirrored from [`https://github.com/google/osv-scanner`](https://github.com/google/osv-scanner).

## Upstream Sync Metadata

| Field | Value |
| :--- | :--- |
| **Upstream Repository** | https://github.com/google/osv-scanner |
| **Synced Version / Tag** | `v2.8.1` |
| **Synced Commit SHA** | `1ee9155198d8` |
| **Last Synced Date** | 2026-12-29 |
| **License** | `Apache-2.0` (mirrored `LICENSE*` files below) |

## Quick Update Links

- **Releases / Tags:** https://github.com/google/osv-scanner/tags
- **Diff since last sync:** https://github.com/google/osv-scanner/compare/v2.8.1...main
- **Upstream `.pre-commit-hooks.yaml` history:** https://github.com/google/osv-scanner/commits?path=.pre-commit-hooks.yaml

## Synced Files & Local Modifications

- `.pre-commit-hooks.yaml` — verbatim copy from upstream `v2.8.1` (checksum recorded in `sync.lock.yaml`).
- `LICENSE` — verbatim copy from upstream `v2.8.1`.
- `sync.lock.yaml` — the commit, checksums and license that `harness-tui sync` recorded; do not edit by hand.
- `README.md` — generated from `config/mirrors.yaml` and `sync.lock.yaml` by `harness-tui build`; do not edit by hand.

### Pins

- `osv-scanner`: `github.com/google/osv-scanner/v2/cmd/osv-scanner@v2.8.1`

Injected as `additional_dependencies` when consolidating the root manifest, because the upstream repository installs its own tool through its own package, which is not mirrored here.

### Overrides

- `osv-scanner`: `stages`
- `osv-scanner-docker`: `stages`

## How to Update

1. Open the **Diff since last sync** link above and inspect changes to `.pre-commit-hooks.yaml` (and license files).
2. Run `harness-tui update google/osv-scanner` to move to a newer version (it moves `ref` and the pins in `config/mirrors.yaml`, syncs and rebuilds).
3. Review the **Pins** above against the upstream change (tool versions may need a bump).
4. Run `harness-tui build`.
