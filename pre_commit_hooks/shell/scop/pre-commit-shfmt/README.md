# scop/pre-commit-shfmt (internal mirror)

Upstream pre-commit hook definitions mirrored from [`https://github.com/scop/pre-commit-shfmt`](https://github.com/scop/pre-commit-shfmt).

## Upstream Sync Metadata

| Field | Value |
| :--- | :--- |
| **Upstream Repository** | https://github.com/scop/pre-commit-shfmt |
| **Synced Version / Tag** | `v3.15.0-1` |
| **Synced Commit SHA** | `f610ff2b04f2` |
| **Last Synced Date** | 2026-12-02 |
| **License** | `MIT` (mirrored `LICENSE*` files below) |

## Quick Update Links

- **Releases / Tags:** https://github.com/scop/pre-commit-shfmt/tags
- **Diff since last sync:** https://github.com/scop/pre-commit-shfmt/compare/v3.15.0-1...main
- **Upstream `.pre-commit-hooks.yaml` history:** https://github.com/scop/pre-commit-shfmt/commits?path=.pre-commit-hooks.yaml

## Synced Files & Local Modifications

- `.pre-commit-hooks.yaml` — verbatim copy from upstream `v3.15.0-1` (checksum recorded in `sync.lock.yaml`).
- `LICENSE` — verbatim copy from upstream `v3.15.0-1`.
- `sync.lock.yaml` — the commit, checksums and license that `harness-tui sync` recorded; do not edit by hand.
- `README.md` — generated from `config/mirrors.yaml` and `sync.lock.yaml` by `harness-tui build`; do not edit by hand.

### Dropped hooks

- `shfmt` — the python variant downloads the binary during setup.py; the golang variant `shfmt-src` is the registry-installable one

## How to Update

1. Open the **Diff since last sync** link above and inspect changes to `.pre-commit-hooks.yaml` (and license files).
2. Run `harness-tui update scop/pre-commit-shfmt` to move to a newer version (it moves `ref` and the pins in `config/mirrors.yaml`, syncs and rebuilds).
3. Review the **Pins** above against the upstream change (tool versions may need a bump).
4. Run `harness-tui build`.
