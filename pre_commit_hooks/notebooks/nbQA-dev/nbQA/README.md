# nbQA-dev/nbQA (internal mirror)

Upstream pre-commit hook definitions mirrored from [`https://github.com/nbQA-dev/nbQA`](https://github.com/nbQA-dev/nbQA).

## Upstream Sync Metadata

| Field | Value |
| :--- | :--- |
| **Upstream Repository** | https://github.com/nbQA-dev/nbQA |
| **Synced Version / Tag** | `1.10.0` |
| **Synced Commit SHA** | `32aa5f28a7ce` |
| **Last Synced Date** | 2026-11-28 |
| **License** | `MIT` (mirrored `LICENSE*` files below) |

## Quick Update Links

- **Releases / Tags:** https://github.com/nbQA-dev/nbQA/tags
- **Upstream `.pre-commit-hooks.yaml` history:** https://github.com/nbQA-dev/nbQA/commits?path=.pre-commit-hooks.yaml

## Synced Files & Local Modifications

- `.pre-commit-hooks.yaml` — verbatim copy from upstream `1.10.0` (checksum recorded in `sync.yaml`).
- `LICENSE` — verbatim copy from upstream `1.10.0`.
- `sync.yaml` — sync metadata and the adaptations the build applies (pins, drops, overrides).
- `README.md` — generated from `sync.yaml` by `harness-catalog build`; do not edit by hand.

### Pins

- `nbqa`: `nbqa==1.10.0`
- `nbqa-black`: `nbqa==1.10.0`, `black==26.10.1`
- `nbqa-check-ast`: `nbqa==1.10.0`, `pre-commit-hooks==6.0.0`
- `nbqa-flake8`: `nbqa==1.10.0`, `flake8==7.5.0`
- `nbqa-isort`: `nbqa==1.10.0`, `isort==9.0.2`
- `nbqa-mypy`: `nbqa==1.10.0`, `mypy==2.4.1`
- `nbqa-pylint`: `nbqa==1.10.0`, `pylint==4.1.4`
- `nbqa-pyupgrade`: `nbqa==1.10.0`, `pyupgrade==3.22.0`
- `nbqa-yapf`: `nbqa==1.10.0`, `yapf==0.43.0`
- `nbqa-autopep8`: `nbqa==1.10.0`, `autopep8==2.3.2`
- `nbqa-pydocstyle`: `nbqa==1.10.0`, `pydocstyle==6.3.0`
- `nbqa-ruff`: `nbqa==1.10.0`, `ruff==0.17.6`
- `nbqa-ruff-check`: `nbqa==1.10.0`, `ruff==0.17.6`
- `nbqa-ruff-format`: `nbqa==1.10.0`, `ruff==0.17.6`

Injected as `additional_dependencies` when consolidating the root manifest, because the upstream repository installs its own tool through its own package, which is not mirrored here.

## How to Update

1. Open the **Diff since last sync** link above and inspect changes to `.pre-commit-hooks.yaml` (and license files).
2. Run `harness-catalog sync --only nbQA-dev/nbQA` to refresh the mirrored files and the checksums in `sync.yaml`.
3. Review the **Pins** below against the upstream change (tool versions may need a bump).
4. Update the **Upstream Version / Tag** entry in the root `THIRD_PARTY_NOTICES.md` if the license changed, and run `harness-catalog build`.
