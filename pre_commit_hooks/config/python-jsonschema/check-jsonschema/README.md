# python-jsonschema/check-jsonschema (internal mirror)

Upstream pre-commit hook definitions mirrored from [`https://github.com/python-jsonschema/check-jsonschema`](https://github.com/python-jsonschema/check-jsonschema).

## Upstream Sync Metadata

| Field | Value |
| :--- | :--- |
| **Upstream Repository** | https://github.com/python-jsonschema/check-jsonschema |
| **Synced Version / Tag** | `0.40.0` |
| **Synced Commit SHA** | `5cd68003238a` |
| **Last Synced Date** | 2026-11-30 |
| **License** | `Apache-2.0` (mirrored `LICENSE*` files below) |

## Quick Update Links

- **Releases / Tags:** https://github.com/python-jsonschema/check-jsonschema/tags
- **Diff since last sync:** https://github.com/python-jsonschema/check-jsonschema/compare/0.40.0...main
- **Upstream `.pre-commit-hooks.yaml` history:** https://github.com/python-jsonschema/check-jsonschema/commits?path=.pre-commit-hooks.yaml

## Synced Files & Local Modifications

- `.pre-commit-hooks.yaml` — verbatim copy from upstream `0.40.0` (checksum recorded in `sync.lock.yaml`).
- `LICENSE` — verbatim copy from upstream `0.40.0`.
- `sync.lock.yaml` — the commit, checksums and license that `harness-tui sync` recorded; do not edit by hand.
- `README.md` — generated from `config/mirrors.yaml` and `sync.lock.yaml` by `harness-tui build`; do not edit by hand.

### Pins

- `check-jsonschema`: `check-jsonschema==0.40.0`
- `check-metaschema`: `check-jsonschema==0.40.0`
- `check-azure-pipelines`: `check-jsonschema==0.40.0`
- `check-bamboo-spec`: `check-jsonschema==0.40.0`
- `check-bitbucket-pipelines`: `check-jsonschema==0.40.0`
- `check-buildkite`: `check-jsonschema==0.40.0`
- `check-changie`: `check-jsonschema==0.40.0`
- `check-circle-ci`: `check-jsonschema==0.40.0`
- `check-citation-file-format`: `check-jsonschema==0.40.0`
- `check-cloudbuild`: `check-jsonschema==0.40.0`
- `check-codecov`: `check-jsonschema==0.40.0`
- `check-compose-spec`: `check-jsonschema==0.40.0`
- `check-dependabot`: `check-jsonschema==0.40.0`
- `check-drone-ci`: `check-jsonschema==0.40.0`
- `check-github-actions`: `check-jsonschema==0.40.0`
- `check-github-discussion`: `check-jsonschema==0.40.0`
- `check-github-issue-config`: `check-jsonschema==0.40.0`
- `check-github-issue-forms`: `check-jsonschema==0.40.0`
- `check-github-workflows`: `check-jsonschema==0.40.0`
- `check-gitlab-ci`: `check-jsonschema==0.40.0`
- `check-meltano`: `check-jsonschema==0.40.0`
- `check-mergify`: `check-jsonschema==0.40.0`
- `check-readthedocs`: `check-jsonschema==0.40.0`
- `check-renovate`: `check-jsonschema==0.40.0`
- `check-snapcraft`: `check-jsonschema==0.40.0`
- `check-taskfile`: `check-jsonschema==0.40.0`
- `check-travis`: `check-jsonschema==0.40.0`
- `check-woodpecker-ci`: `check-jsonschema==0.40.0`
- `check-github-workflows-require-timeout`: `check-jsonschema==0.40.0`
- `check-github-funding`: `check-jsonschema==0.40.0`

Injected as `additional_dependencies` when consolidating the root manifest, because the upstream repository installs its own tool through its own package, which is not mirrored here.

## How to Update

1. Open the **Diff since last sync** link above and inspect changes to `.pre-commit-hooks.yaml` (and license files).
2. Run `harness-tui update python-jsonschema/check-jsonschema` to move to a newer version (it moves `ref` and the pins in `config/mirrors.yaml`, syncs and rebuilds).
3. Review the **Pins** above against the upstream change (tool versions may need a bump).
4. Run `harness-tui build`.
