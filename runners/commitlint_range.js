#!/usr/bin/env node
// Lint every commit in the range being pushed with commitlint.
//
// commitlint itself has no way to learn that range: pre-commit exports it as
// environment variables and never expands variables in a hook `entry`. This
// shim is the commitlint counterpart of commitizen's `commitizen-branch` hook.
// Every argument is forwarded to commitlint, so the same rules and the same
// default ignores (merge commits, reverts, fixups) apply.
'use strict';

const {spawnSync} = require('node:child_process');
const path = require('node:path');

const from = process.env.PRE_COMMIT_FROM_REF;
const to = process.env.PRE_COMMIT_TO_REF;
const zero = /^0+$/;

if (!from || !to || zero.test(from) || zero.test(to)) {
  console.log('commitlint-range: no push range detected, nothing to check');
  process.exit(0);
}

let entry;
try {
  // Commitlint lives next to this package in the hook environment.
  entry = require.resolve('@commitlint/cli');
} catch (error) {
  console.error('commitlint-range: @commitlint/cli is not installed in this hook environment');
  process.exit(1);
}

console.error(`[commitlint-range] ${from.slice(0, 12)}..${to.slice(0, 12)}`);
const result = spawnSync(
  process.execPath,
  [entry, '--from', from, '--to', to, ...process.argv.slice(2)],
  {stdio: 'inherit'},
);

if (result.error) {
  console.error(`commitlint-range: ${result.error.message}`);
  process.exit(1);
}
process.exit(result.status === null ? 1 : result.status);
