# biomejs/pre-commit (internal mirror)

Upstream pre-commit hook definitions mirrored from [`https://github.com/biomejs/pre-commit`](https://github.com/biomejs/pre-commit).

## Upstream Sync Metadata

| Field | Value |
| :--- | :--- |
| **Upstream Repository** | https://github.com/biomejs/pre-commit |
| **Synced Version / Tag** | `v2.6.9` |
| **Synced Commit SHA** | `53e7cebd064f` |
| **Last Synced Date** | 2026-11-28 |
| **License** | `Apache-2.0 OR MIT` (mirrored `LICENSE*` files below) |

## Quick Update Links

- **Releases / Tags:** https://github.com/biomejs/pre-commit/tags
- **Upstream `.pre-commit-hooks.yaml` history:** https://github.com/biomejs/pre-commit/commits?path=.pre-commit-hooks.yaml

## Synced Files & Local Modifications

- `.pre-commit-hooks.yaml` — verbatim copy from upstream `v2.6.9` (checksum recorded in `sync.yaml`).
- `LICENSE-APACHE` — verbatim copy from upstream `v2.6.9`.
- `LICENSE-MIT` — verbatim copy from upstream `v2.6.9`.
- `sync.yaml` — sync metadata and the adaptations the build applies (pins, drops, overrides).
- `README.md` — generated from `sync.yaml` by `harness-catalog build`; do not edit by hand.

### Pins

- `biome-ci`: `@biomejs/biome@2.6.9`
- `biome-check`: `@biomejs/biome@2.6.9`
- `biome-format`: `@biomejs/biome@2.6.9`
- `biome-lint`: `@biomejs/biome@2.6.9`

Injected as `additional_dependencies` when consolidating the root manifest, because the upstream repository installs its own tool through its own package, which is not mirrored here.

## How to Update

1. Open the **Diff since last sync** link above and inspect changes to `.pre-commit-hooks.yaml` (and license files).
2. Run `harness-catalog sync --only biomejs/pre-commit` to refresh the mirrored files and the checksums in `sync.yaml`.
3. Review the **Pins** below against the upstream change (tool versions may need a bump).
4. Update the **Upstream Version / Tag** entry in the root `THIRD_PARTY_NOTICES.md` if the license changed, and run `harness-catalog build`.
