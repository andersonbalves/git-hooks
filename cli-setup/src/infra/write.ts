// Writing several files as one: all of them, or none.
import {randomUUID} from 'node:crypto';
import {existsSync, mkdirSync, readFileSync, realpathSync, renameSync, rmSync, statSync, writeFileSync} from 'node:fs';
import {dirname, join} from 'node:path';
import {messageOf} from '../domain/errors.ts';

export interface Change {
  /** Relative to the root of the repository. */
  path: string;
  before?: string;
  /** Absent when the file goes away. */
  after?: string;
}

/** Through a temporary file, so that a failure never leaves half a file. */
function replaceFile(path: string, text: string): void {
  // A symbolic link stays one: what changes is the file it points to.
  const target = existsSync(path) ? realpathSync(path) : path;
  const temporary = `${target}.${randomUUID().slice(0, 8)}.tmp`;
  mkdirSync(dirname(target), {recursive: true});
  try {
    writeFileSync(temporary, text, existsSync(target) ? {mode: statSync(target).mode} : {});
    renameSync(temporary, target);
  } catch (error) {
    rmSync(temporary, {force: true});
    throw error;
  }
}

export function writeAll(root: string, changes: Change[]): void {
  for (const {path, before} of changes) {
    const current = existsSync(join(root, path)) ? readFileSync(join(root, path), 'utf8') : undefined;
    if (current !== before) throw new Error(`${path} changed while git-hooks was running: nothing was written, run it again`);
  }
  const written: Change[] = [];
  try {
    for (const change of changes) {
      if (change.after === undefined) rmSync(join(root, change.path));
      else replaceFile(join(root, change.path), change.after);
      written.push(change);
    }
  } catch (error) {
    const lost: string[] = [];
    for (const {path, before} of written) {
      try {
        if (before === undefined) rmSync(join(root, path));
        else replaceFile(join(root, path), before);
      } catch {
        lost.push(path);
      }
    }
    const state = lost.length > 0 ? `and ${lost.join(', ')} could not be restored` : 'so every file was left as it was';
    throw new Error(`could not write the configuration (${messageOf(error)}), ${state}`);
  }
}
