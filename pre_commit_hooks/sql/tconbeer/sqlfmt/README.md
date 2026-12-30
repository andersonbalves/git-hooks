# tconbeer/sqlfmt (internal mirror)

Upstream pre-commit hook definitions mirrored from [`https://github.com/tconbeer/sqlfmt`](https://github.com/tconbeer/sqlfmt).

## Upstream Sync Metadata

| Field | Value |
| :--- | :--- |
| **Upstream Repository** | https://github.com/tconbeer/sqlfmt |
| **Synced Version / Tag** | `v0.32.0` |
| **Synced Commit SHA** | `448ce4b6e3ee` |
| **Last Synced Date** | 2026-11-28 |
| **License** | `Apache-2.0` (mirrored `LICENSE*` files below) |

## Quick Update Links

- **Releases / Tags:** https://github.com/tconbeer/sqlfmt/tags
- **Diff since last sync:** https://github.com/tconbeer/sqlfmt/compare/v0.32.0...main
- **Upstream `.pre-commit-hooks.yaml` history:** https://github.com/tconbeer/sqlfmt/commits?path=.pre-commit-hooks.yaml

## Synced Files & Local Modifications

- `.pre-commit-hooks.yaml` — verbatim copy from upstream `v0.32.0` (checksum recorded in `sync.lock.yaml`).
- `LICENSE` — verbatim copy from upstream `v0.32.0`.
- `sync.lock.yaml` — the commit, checksums and license that `harness-tui sync` recorded; do not edit by hand.
- `README.md` — generated from `config/mirrors.yaml` and `sync.lock.yaml` by `harness-tui build`; do not edit by hand.

### Pins

- `sqlfmt`: `shandy-sqlfmt==0.32.0`

Injected as `additional_dependencies` when consolidating the root manifest, because the upstream repository installs its own tool through its own package, which is not mirrored here.

## How to Update

1. Open the **Diff since last sync** link above and inspect changes to `.pre-commit-hooks.yaml` (and license files).
2. Run `harness-tui update tconbeer/sqlfmt` to move to a newer version (it moves `ref` and the pins in `config/mirrors.yaml`, syncs and rebuilds).
3. Review the **Pins** above against the upstream change (tool versions may need a bump).
4. Run `harness-tui build`.
