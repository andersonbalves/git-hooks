# crate-ci/typos (internal mirror)

Upstream pre-commit hook definitions mirrored from [`https://github.com/crate-ci/typos`](https://github.com/crate-ci/typos).

## Upstream Sync Metadata

| Field | Value |
| :--- | :--- |
| **Upstream Repository** | https://github.com/crate-ci/typos |
| **Synced Version / Tag** | `v1.53.0` |
| **Synced Commit SHA** | `530a344fe896` |
| **Last Synced Date** | 2026-12-02 |
| **License** | `Apache-2.0 OR MIT` (mirrored `LICENSE*` files below) |

## Quick Update Links

- **Releases / Tags:** https://github.com/crate-ci/typos/tags
- **Diff since last sync:** https://github.com/crate-ci/typos/compare/v1.53.0...main
- **Upstream `.pre-commit-hooks.yaml` history:** https://github.com/crate-ci/typos/commits?path=.pre-commit-hooks.yaml

## Synced Files & Local Modifications

- `.pre-commit-hooks.yaml` — verbatim copy from upstream `v1.53.0` (checksum recorded in `sync.lock.yaml`).
- `LICENSE-APACHE` — verbatim copy from upstream `v1.53.0`.
- `LICENSE-MIT` — verbatim copy from upstream `v1.53.0`.
- `sync.lock.yaml` — the commit, checksums and license that `harness-tui sync` recorded; do not edit by hand.
- `README.md` — generated from `config/mirrors.yaml` and `sync.lock.yaml` by `harness-tui build`; do not edit by hand.

### Pins

- `typos`: `typos==1.53.0`
- `typos-src`: `cli:typos-cli:1.53.0`

Injected as `additional_dependencies` when consolidating the root manifest, because the upstream repository installs its own tool through its own package, which is not mirrored here.

### Dropped hooks

- `typos-docker` — language `docker` builds an image from the upstream repository itself

## How to Update

1. Open the **Diff since last sync** link above and inspect changes to `.pre-commit-hooks.yaml` (and license files).
2. Run `harness-tui update crate-ci/typos` to move to a newer version (it moves `ref` and the pins in `config/mirrors.yaml`, syncs and rebuilds).
3. Review the **Pins** above against the upstream change (tool versions may need a bump).
4. Run `harness-tui build`.
