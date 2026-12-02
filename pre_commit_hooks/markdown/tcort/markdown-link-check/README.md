# tcort/markdown-link-check (internal mirror)

Upstream pre-commit hook definitions mirrored from [`https://github.com/tcort/markdown-link-check`](https://github.com/tcort/markdown-link-check).

## Upstream Sync Metadata

| Field | Value |
| :--- | :--- |
| **Upstream Repository** | https://github.com/tcort/markdown-link-check |
| **Synced Version / Tag** | `v3.15.0` |
| **Synced Commit SHA** | `275c27c5035a` |
| **Last Synced Date** | 2026-11-28 |
| **License** | `ISC` (mirrored `LICENSE*` files below) |

## Quick Update Links

- **Releases / Tags:** https://github.com/tcort/markdown-link-check/tags
- **Diff since last sync:** https://github.com/tcort/markdown-link-check/compare/v3.15.0...master
- **Upstream `.pre-commit-hooks.yaml` history:** https://github.com/tcort/markdown-link-check/commits?path=.pre-commit-hooks.yaml

## Synced Files & Local Modifications

- `.pre-commit-hooks.yaml` — verbatim copy from upstream `v3.15.0` (checksum recorded in `sync.lock.yaml`).
- `LICENSE.md` — verbatim copy from upstream `v3.15.0`.
- `sync.lock.yaml` — the commit, checksums and license that `harness-tui sync` recorded; do not edit by hand.
- `README.md` — generated from `mirrors.yaml` and `sync.lock.yaml` by `harness-tui build`; do not edit by hand.

### Pins

- `markdown-link-check`: `markdown-link-check@3.15.0`

Injected as `additional_dependencies` when consolidating the root manifest, because the upstream repository installs its own tool through its own package, which is not mirrored here.

## How to Update

1. Open the **Diff since last sync** link above and inspect changes to `.pre-commit-hooks.yaml` (and license files).
2. Run `harness-tui update tcort/markdown-link-check` to move to a newer version (it moves `ref` and the pins in `mirrors.yaml`, syncs and rebuilds).
3. Review the **Pins** above against the upstream change (tool versions may need a bump).
4. Run `harness-tui build`.
