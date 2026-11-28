# astral-sh/uv-pre-commit (internal mirror)

Upstream pre-commit hook definitions mirrored from [`https://github.com/astral-sh/uv-pre-commit`](https://github.com/astral-sh/uv-pre-commit).

## Upstream Sync Metadata

| Field | Value |
| :--- | :--- |
| **Upstream Repository** | https://github.com/astral-sh/uv-pre-commit |
| **Synced Version / Tag** | `0.13.10` |
| **Synced Commit SHA** | `81f5f4cd875c` |
| **Last Synced Date** | 2026-11-28 |
| **License** | `Apache-2.0 OR MIT` (mirrored `LICENSE*` files below) |

## Quick Update Links

- **Releases / Tags:** https://github.com/astral-sh/uv-pre-commit/tags
- **Upstream `.pre-commit-hooks.yaml` history:** https://github.com/astral-sh/uv-pre-commit/commits?path=.pre-commit-hooks.yaml

## Synced Files & Local Modifications

- `.pre-commit-hooks.yaml` — verbatim copy from upstream `0.13.10` (checksum recorded in `sync.yaml`).
- `LICENSE-APACHE` — verbatim copy from upstream `0.13.10`.
- `LICENSE-MIT` — verbatim copy from upstream `0.13.10`.
- `sync.yaml` — sync metadata and the adaptations the build applies (pins, drops, overrides).
- `README.md` — generated from `sync.yaml` by `harness-catalog build`; do not edit by hand.

### Pins

- `pip-compile`: `uv==0.13.10`
- `uv-lock`: `uv==0.13.10`
- `uv-export`: `uv==0.13.10`
- `uv-sync`: `uv==0.13.10`
- `uv-audit`: `uv==0.13.10`

Injected as `additional_dependencies` when consolidating the root manifest, because the upstream repository installs its own tool through its own package, which is not mirrored here.

## How to Update

1. Open the **Diff since last sync** link above and inspect changes to `.pre-commit-hooks.yaml` (and license files).
2. Run `harness-catalog sync --only astral-sh/uv-pre-commit` to refresh the mirrored files and the checksums in `sync.yaml`.
3. Review the **Pins** below against the upstream change (tool versions may need a bump).
4. Update the **Upstream Version / Tag** entry in the root `THIRD_PARTY_NOTICES.md` if the license changed, and run `harness-catalog build`.
