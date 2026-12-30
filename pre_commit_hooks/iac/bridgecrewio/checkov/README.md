# bridgecrewio/checkov (internal mirror)

Upstream pre-commit hook definitions mirrored from [`https://github.com/bridgecrewio/checkov`](https://github.com/bridgecrewio/checkov).

## Upstream Sync Metadata

| Field | Value |
| :--- | :--- |
| **Upstream Repository** | https://github.com/bridgecrewio/checkov |
| **Synced Version / Tag** | `3.4.20` |
| **Synced Commit SHA** | `3def99d2922c` |
| **Last Synced Date** | 2026-12-29 |
| **License** | `Apache-2.0` (mirrored `LICENSE*` files below) |

## Quick Update Links

- **Releases / Tags:** https://github.com/bridgecrewio/checkov/tags
- **Diff since last sync:** https://github.com/bridgecrewio/checkov/compare/3.4.20...main
- **Upstream `.pre-commit-hooks.yaml` history:** https://github.com/bridgecrewio/checkov/commits?path=.pre-commit-hooks.yaml

## Synced Files & Local Modifications

- `.pre-commit-hooks.yaml` — verbatim copy from upstream `3.4.20` (checksum recorded in `sync.lock.yaml`).
- `LICENSE` — verbatim copy from upstream `3.4.20`.
- `sync.lock.yaml` — the commit, checksums and license that `harness-tui sync` recorded; do not edit by hand.
- `README.md` — generated from `config/mirrors.yaml` and `sync.lock.yaml` by `harness-tui build`; do not edit by hand.

### Pins

- `checkov`: `checkov==3.4.20`
- `checkov_diff`: `checkov==3.4.20`
- `checkov_secrets`: `checkov==3.4.20`

Injected as `additional_dependencies` when consolidating the root manifest, because the upstream repository installs its own tool through its own package, which is not mirrored here.

## How to Update

1. Open the **Diff since last sync** link above and inspect changes to `.pre-commit-hooks.yaml` (and license files).
2. Run `harness-tui update bridgecrewio/checkov` to move to a newer version (it moves `ref` and the pins in `config/mirrors.yaml`, syncs and rebuilds).
3. Review the **Pins** above against the upstream change (tool versions may need a bump).
4. Run `harness-tui build`.
