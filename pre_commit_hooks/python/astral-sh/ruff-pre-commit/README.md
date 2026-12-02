# astral-sh/ruff-pre-commit (internal mirror)

Upstream pre-commit hook definitions mirrored from [`https://github.com/astral-sh/ruff-pre-commit`](https://github.com/astral-sh/ruff-pre-commit).

## Upstream Sync Metadata

| Field | Value |
| :--- | :--- |
| **Upstream Repository** | https://github.com/astral-sh/ruff-pre-commit |
| **Synced Version / Tag** | `v0.17.6` |
| **Synced Commit SHA** | `9026c9127e15` |
| **Last Synced Date** | 2026-11-28 |
| **License** | `Apache-2.0 OR MIT` (mirrored `LICENSE*` files below) |

## Quick Update Links

- **Releases / Tags:** https://github.com/astral-sh/ruff-pre-commit/tags
- **Diff since last sync:** https://github.com/astral-sh/ruff-pre-commit/compare/v0.17.6...main
- **Upstream `.pre-commit-hooks.yaml` history:** https://github.com/astral-sh/ruff-pre-commit/commits?path=.pre-commit-hooks.yaml

## Synced Files & Local Modifications

- `.pre-commit-hooks.yaml` — verbatim copy from upstream `v0.17.6` (checksum recorded in `sync.lock.yaml`).
- `LICENSE-APACHE` — verbatim copy from upstream `v0.17.6`.
- `LICENSE-MIT` — verbatim copy from upstream `v0.17.6`.
- `sync.lock.yaml` — the commit, checksums and license that `harness-tui sync` recorded; do not edit by hand.
- `README.md` — generated from `mirrors.yaml` and `sync.lock.yaml` by `harness-tui build`; do not edit by hand.

### Pins

- `ruff-check`: `ruff==0.17.6`
- `ruff-format`: `ruff==0.17.6`
- `ruff`: `ruff==0.17.6`

Injected as `additional_dependencies` when consolidating the root manifest, because the upstream repository installs its own tool through its own package, which is not mirrored here.

## How to Update

1. Open the **Diff since last sync** link above and inspect changes to `.pre-commit-hooks.yaml` (and license files).
2. Run `harness-tui update astral-sh/ruff-pre-commit` to move to a newer version (it moves `ref` and the pins in `mirrors.yaml`, syncs and rebuilds).
3. Review the **Pins** above against the upstream change (tool versions may need a bump).
4. Run `harness-tui build`.
