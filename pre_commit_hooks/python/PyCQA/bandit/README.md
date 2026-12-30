# PyCQA/bandit (internal mirror)

Upstream pre-commit hook definitions mirrored from [`https://github.com/PyCQA/bandit`](https://github.com/PyCQA/bandit).

## Upstream Sync Metadata

| Field | Value |
| :--- | :--- |
| **Upstream Repository** | https://github.com/PyCQA/bandit |
| **Synced Version / Tag** | `1.9.4` |
| **Synced Commit SHA** | `92ae8b82fb42` |
| **Last Synced Date** | 2026-11-28 |
| **License** | `Apache-2.0` (mirrored `LICENSE*` files below) |

## Quick Update Links

- **Releases / Tags:** https://github.com/PyCQA/bandit/tags
- **Diff since last sync:** https://github.com/PyCQA/bandit/compare/1.9.4...main
- **Upstream `.pre-commit-hooks.yaml` history:** https://github.com/PyCQA/bandit/commits?path=.pre-commit-hooks.yaml

## Synced Files & Local Modifications

- `.pre-commit-hooks.yaml` — verbatim copy from upstream `1.9.4` (checksum recorded in `sync.lock.yaml`).
- `LICENSE` — verbatim copy from upstream `1.9.4`.
- `sync.lock.yaml` — the commit, checksums and license that `harness-tui sync` recorded; do not edit by hand.
- `README.md` — generated from `config/mirrors.yaml` and `sync.lock.yaml` by `harness-tui build`; do not edit by hand.

### Pins

- `bandit`: `bandit==1.9.4`

Injected as `additional_dependencies` when consolidating the root manifest, because the upstream repository installs its own tool through its own package, which is not mirrored here.

## How to Update

1. Open the **Diff since last sync** link above and inspect changes to `.pre-commit-hooks.yaml` (and license files).
2. Run `harness-tui update PyCQA/bandit` to move to a newer version (it moves `ref` and the pins in `config/mirrors.yaml`, syncs and rebuilds).
3. Review the **Pins** above against the upstream change (tool versions may need a bump).
4. Run `harness-tui build`.
