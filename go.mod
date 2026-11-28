// Placeholder module, never imported and with no Go files.
//
// pre-commit's `language: golang` always runs `go install ./...` against the
// hook repository before installing `additional_dependencies`, which requires a
// go.mod at its root. This module exists only to satisfy that requirement so
// that Go hooks (gitleaks, actionlint, yamlfmt, shfmt) can pin their version
// through the module proxy. Adjust the module path when replicating.
module github.com/your-org/git-hooks

go 1.21
