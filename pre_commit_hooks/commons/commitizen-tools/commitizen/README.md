# commitizen-tools/commitizen (internal mirror)

Upstream pre-commit hook definitions mirrored from [`https://github.com/commitizen-tools/commitizen`](https://github.com/commitizen-tools/commitizen).

## Upstream Sync Metadata

| Field | Value |
| :--- | :--- |
| **Upstream Repository** | https://github.com/commitizen-tools/commitizen |
| **Synced Version / Tag** | `v4.21.2` |
| **Synced Commit SHA** | `592d19e7655e` |
| **Last Synced Date** | 2026-12-29 |
| **License** | `MIT` (mirrored `LICENSE*` files below) |

## Quick Update Links

- **Releases / Tags:** https://github.com/commitizen-tools/commitizen/tags
- **Diff since last sync:** https://github.com/commitizen-tools/commitizen/compare/v4.21.2...master
- **Upstream `.pre-commit-hooks.yaml` history:** https://github.com/commitizen-tools/commitizen/commits?path=.pre-commit-hooks.yaml

## Synced Files & Local Modifications

- `.pre-commit-hooks.yaml` — verbatim copy from upstream `v4.21.2` (checksum recorded in `sync.lock.yaml`).
- `LICENSE` — verbatim copy from upstream `v4.21.2`.
- `sync.lock.yaml` — the commit, checksums and license that `harness-tui sync` recorded; do not edit by hand.
- `README.md` — generated from `config/mirrors.yaml` and `sync.lock.yaml` by `harness-tui build`; do not edit by hand.

### Pins

- `commitizen`: `commitizen==4.21.2`
- `commitizen-branch`: `commitizen==4.21.2`

Injected as `additional_dependencies` when consolidating the root manifest, because the upstream repository installs its own tool through its own package, which is not mirrored here.

## How to Update

1. Open the **Diff since last sync** link above and inspect changes to `.pre-commit-hooks.yaml` (and license files).
2. Run `harness-tui update commitizen-tools/commitizen` to move to a newer version (it moves `ref` and the pins in `config/mirrors.yaml`, syncs and rebuilds).
3. Review the **Pins** above against the upstream change (tool versions may need a bump).
4. Run `harness-tui build`.
