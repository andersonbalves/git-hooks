// Files: reading, atomic writing, digests and walking the catalog tree.
import {createHash, randomBytes} from 'node:crypto';
import {
  existsSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  renameSync,
  rmdirSync,
  rmSync,
  statSync,
  writeFileSync,
} from 'node:fs';
import {basename, dirname, join, relative, sep} from 'node:path';
import {HOOKS_FILE, type LoadedSource} from '../domain/catalog.ts';
import {compareText, messageOf} from '../domain/ids.ts';
import {parseHooks} from './yaml/parse.ts';

/** Directories never descended into while looking for hooks files. */
const SKIPPED = ['.git', 'target', 'node_modules', '.venv'];
const MAX_DEPTH = 8;

/** Reads a text file, refusing one that is not UTF-8. */
export function readText(path: string): string {
  return new TextDecoder('utf-8', {fatal: true, ignoreBOM: true}).decode(readFileSync(path));
}

export function isFile(path: string): boolean {
  return existsSync(path) && statSync(path).isFile();
}

/** Whether a file system error means "there is no such file". */
export function isMissing(error: unknown): boolean {
  return (error as NodeJS.ErrnoException).code === 'ENOENT';
}

/** The text of a file, or nothing when it does not exist. */
export function readIfExists(path: string): string | undefined {
  try {
    return readText(path);
  } catch (error) {
    if (isMissing(error)) return undefined;
    throw error;
  }
}

/** sha256 as lowercase hex. */
export function sha256(data: string | Uint8Array): string {
  return createHash('sha256').update(data).digest('hex');
}

/**
 * Writes a file so that readers never see a half-written version: the content
 * lands in a temporary file next to the target, then replaces it.
 */
export function writeAtomic(path: string, content: string | Uint8Array): void {
  mkdirSync(dirname(path), {recursive: true});
  const temp = join(dirname(path), `.${basename(path)}.harness-tui-${randomBytes(8).toString('hex')}.tmp`);
  try {
    writeFileSync(temp, content);
    renameSync(temp, path);
  } catch (error) {
    rmSync(temp, {force: true});
    throw error;
  }
}

/** Every directory under `<root>/<sourceRoot>`, relative to the root, sorted. */
function directories(root: string, sourceRoot: string): string[] {
  const walk = (dir: string, depth: number): string[] => {
    if (depth >= MAX_DEPTH) return [dir];
    const children = readdirSync(dir, {withFileTypes: true})
      .filter(entry => entry.isDirectory() && !SKIPPED.includes(entry.name))
      .flatMap(entry => walk(join(dir, entry.name), depth + 1));
    return [dir, ...children];
  };
  return walk(join(root, sourceRoot), 0)
    .map(dir => relative(root, dir).split(sep).join('/'))
    .sort(compareText);
}

/** Directories that hold a hooks file, `/`-separated. */
export function hooksDirs(root: string, sourceRoot: string): string[] {
  return directories(root, sourceRoot).filter(dir => isFile(join(root, dir, HOOKS_FILE)));
}

/** Empty directories: leftovers of mirrors that were removed by hand. */
export function emptyDirs(root: string, sourceRoot: string): string[] {
  return directories(root, sourceRoot).filter(dir => readdirSync(join(root, dir)).length === 0);
}

/** Removes a directory and, when its parent is left empty, the parent too. */
export function removeDirAndEmptyParent(dir: string): void {
  try {
    rmSync(dir, {recursive: true});
  } catch (error) {
    if (isMissing(error)) return;
    throw error;
  }
  try {
    rmdirSync(dirname(dir));
  } catch {
    // The parent still holds other mirrors.
  }
}

/** The text and parsed hooks of every hooks file under `sourceRoot`. */
export function loadHooks(root: string, sourceRoot: string): LoadedSource[] {
  let dirs: string[];
  try {
    dirs = hooksDirs(root, sourceRoot);
  } catch {
    return [];
  }
  return dirs.map(rel => {
    let text: string;
    try {
      text = readText(join(root, rel, HOOKS_FILE));
    } catch (error) {
      return {rel, error: `${rel}/${HOOKS_FILE}: ${messageOf(error)}`};
    }
    try {
      return {rel, text, hooks: parseHooks(text)};
    } catch (error) {
      return {rel, error: messageOf(error)};
    }
  });
}
