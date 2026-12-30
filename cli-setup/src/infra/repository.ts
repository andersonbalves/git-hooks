// The repository being configured: its root and the files that count.
import {existsSync, readFileSync} from 'node:fs';
import {join} from 'node:path';
import {messageOf} from '../domain/errors.ts';
import type {ConfigFile} from '../domain/project.ts';
import {parseConfig} from './config_file.ts';
import {git, run} from './process.ts';

export interface Repository {
  root: string;
  /** Tracked and new files, relative to the root, without the ignored ones. */
  files: string[];
}

export async function openRepository(cwd: string): Promise<Repository> {
  const {ok, stdout} = await run(cwd, 'git', ['rev-parse', '--show-toplevel']);
  if (!ok) throw new Error(`${cwd} is not inside a Git repository`);
  const root = stdout.trimEnd();
  const list = async (...args: string[]) => (await git(root, 'ls-files', '-z', ...args)).split('\0').filter(Boolean);
  const [files, deleted, skipped, skippedNew] = await Promise.all([
    list('-co', '--exclude-standard'),
    list('-d'),
    // What prek leaves out of its own search for projects.
    list('-ci', '--exclude-per-directory=.prekignore'),
    list('-oi', '--exclude-per-directory=.prekignore'),
  ]);
  const ignored = new Set([...deleted, ...skipped, ...skippedNew]);
  return {root, files: [...new Set(files)].filter(file => !ignored.has(file)).sort()};
}

/** In the order prek prefers them. */
export const CONFIG_NAMES = ['prek.toml', '.pre-commit-config.yaml', '.pre-commit-config.yml'];

/** The configuration prek uses in a folder, and the ones it ignores there. */
export function readConfig(root: string, dir: string): {file?: ConfigFile; ignored: string[]} {
  const [path, ...ignored] = CONFIG_NAMES.map(name => (dir ? `${dir}/${name}` : name)).filter(path => existsSync(join(root, path)));
  if (path === undefined) return {ignored: []};
  const format = path.endsWith('.toml') ? 'toml' : 'yaml';
  try {
    const text = readFileSync(join(root, path), 'utf8');
    return {file: {path, format, text, data: parseConfig(format, text)}, ignored};
  } catch (error) {
    throw new Error(`${path} cannot be read: ${messageOf(error)}`);
  }
}
