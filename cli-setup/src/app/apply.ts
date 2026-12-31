// Writing a plan and installing the Git hooks.
import {mkdtempSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {basename, join} from 'node:path';
import {run} from '../infra/process.ts';
import {CONFIG_NAMES} from '../infra/repository.ts';
import {type Change, writeAll} from '../infra/write.ts';
import {checkPrek} from './environment.ts';
import type {Setup} from './setup.ts';

/** Lets prek itself judge the result, while nothing is written yet. */
async function validate(root: string, changes: Change[]): Promise<void> {
  const dir = mkdtempSync(join(tmpdir(), 'git-hooks-'));
  try {
    for (const {path, after} of changes) {
      if (after === undefined || !CONFIG_NAMES.includes(basename(path))) continue;
      const file = join(dir, basename(path));
      writeFileSync(file, after);
      const {ok, stderr} = await run(root, 'prek', ['validate-config', file]);
      if (!ok) throw new Error(`prek does not accept the new ${path}, so nothing was written: ${stderr.replaceAll(file, path).trim()}`);
    }
  } finally {
    rmSync(dir, {recursive: true, force: true});
  }
}

/** Writes the files and installs the Git hooks when prek can do it. */
export async function applyChanges(setup: Setup, changes: Change[]): Promise<string[]> {
  const {root} = setup.repository;
  const prek = await checkPrek(setup);
  if (prek.ok) await validate(root, changes);
  writeAll(root, changes);
  const done = changes.map(({path, before, after}) => `${before === undefined ? 'created' : after === undefined ? 'removed' : 'updated'} ${path}`);
  if (!prek.ok) return [...done, `the Git hooks were not installed: ${prek.text}`];
  const {ok, stdout, stderr} = await run(root, 'prek', ['install']);
  if (!ok) throw new Error(`${done.join(', ')}, but \`prek install\` failed: ${stderr.trim() || stdout.trim()}`);
  return [...done, 'installed the Git hooks', 'run `prek run --all-files` to check the whole repository once'];
}
