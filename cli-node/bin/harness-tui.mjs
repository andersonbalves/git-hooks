#!/usr/bin/env node
// Runs the TypeScript sources directly, so there is no build step to forget.
import {fileURLToPath} from 'node:url';

const {register} = await import('tsx/esm/api').catch(() => {
  console.error('harness-tui: dependencies are missing; run `npm ci` in cli-node/ first');
  process.exit(2);
});
// Named, because tsx would look for it in the current directory.
register({tsconfig: fileURLToPath(new URL('../tsconfig.json', import.meta.url))});
// A closed pipe (`... | head`) is not an error.
process.stdout.on('error', () => {});
const {main} = await import('../src/main.ts');
process.exitCode = await main(process.argv.slice(2));
