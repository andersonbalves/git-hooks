import {execFileSync} from 'node:child_process';
import {mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {dirname, join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {onTestFinished, vi} from 'vitest';
import {type HooksCatalog, HOOKS_CATALOG_FILE, parseCatalog} from '../src/domain/catalog.ts';
import {parseConfig} from '../src/infra/config_file.ts';
import {loadSetup, type Setup} from '../src/app/setup.ts';
import {main} from '../src/main.ts';

/** The file this very repository publishes. */
export const CATALOG_TEXT = readFileSync(fileURLToPath(new URL(`../../${HOOKS_CATALOG_FILE}`, import.meta.url)), 'utf8');
export const CATALOG: HooksCatalog = parseCatalog(CATALOG_TEXT);
export const REV = 'v2026.12.21.3';

export function tempDir(): string {
  const dir = mkdtempSync(join(tmpdir(), 'git-hooks-test-'));
  onTestFinished(() => rmSync(dir, {recursive: true, force: true}));
  return dir;
}

export function writeTree(root: string, files: Record<string, string>): void {
  for (const [path, text] of Object.entries(files)) {
    mkdirSync(dirname(join(root, path)), {recursive: true});
    writeFileSync(join(root, path), text);
  }
}

export const readIn = (root: string, path: string): string => readFileSync(join(root, path), 'utf8');

const SETTINGS = ['user.name=Test', 'user.email=test@example.com', 'commit.gpgsign=false', 'tag.gpgsign=false', 'init.defaultBranch=main'];
export function git(dir: string, ...args: string[]): string {
  return execFileSync('git', [...SETTINGS.flatMap(setting => ['-c', setting]), ...args], {cwd: dir, encoding: 'utf8', stdio: 'pipe'}).trim();
}

/** A repository to configure, with files that are new to Git. */
export function repository(files: Record<string, string> = {}): string {
  const root = tempDir();
  git(root, 'init', '-q');
  writeTree(root, files);
  return root;
}

/** Commits a catalog and tags it. Without a text, the release publishes none. */
export function release(dir: string, tag: string, text?: string): string {
  writeTree(dir, {'README.md': tag});
  if (text !== undefined) writeTree(dir, {[HOOKS_CATALOG_FILE]: text});
  git(dir, 'add', '-A');
  git(dir, 'commit', '-q', '--no-verify', '-m', tag);
  git(dir, 'tag', tag);
  return git(dir, 'rev-parse', 'HEAD');
}

export function catalogRepository(text = CATALOG_TEXT): string {
  const dir = tempDir();
  git(dir, 'init', '-q');
  release(dir, REV, text);
  return dir;
}

/** Changes the published catalog, as another release would. */
// biome-ignore lint: the file is JSON and the tests change any part of it.
export function changedCatalog(change: (file: any) => void): string {
  const file = JSON.parse(CATALOG_TEXT);
  change(file);
  return JSON.stringify(file);
}

export const setupOf = (root: string, address: string, options = {}): Promise<Setup> => loadSetup({cwd: root, address, ...options});

export interface Result {
  code: number;
  out: string;
  err: string;
}

/** Runs a command as a script would: without a terminal. */
export async function cli(root: string, address: string | undefined, ...args: string[]): Promise<Result> {
  const result = {code: 0, out: '', err: ''};
  const spies = [
    vi.spyOn(process.stdout, 'write').mockImplementation(text => ((result.out += text), true)),
    vi.spyOn(process.stderr, 'write').mockImplementation(text => ((result.err += text), true)),
  ];
  try {
    result.code = await main([...(address === undefined ? [] : ['--catalog', address]), ...args], root);
  } finally {
    for (const spy of spies) spy.mockRestore();
  }
  return result;
}

/** The keys of the hooks a configuration takes from one repository. */
export function hooksIn(root: string, path: string, repo?: string): string[] {
  const {repos} = parseConfig(path.endsWith('.toml') ? 'toml' : 'yaml', readIn(root, path));
  return repos.filter(item => repo === undefined || item.repo === repo).flatMap(({hooks}) => hooks.map(({id, alias}) => alias ?? id));
}

// Found before any test replaces `PATH`.
const gitPath = execFileSync('sh', ['-c', 'command -v git'], {encoding: 'utf8'}).trim();

/** Replaces `PATH` for one test: only the programs given exist, Git included. */
export function onlyPrograms(programs: Record<string, string>): void {
  const bin = tempDir();
  for (const [name, script] of Object.entries({git: `exec ${gitPath} "$@"`, ...programs})) {
    writeFileSync(join(bin, name), `#!/bin/sh\n${script}\n`, {mode: 0o755});
  }
  vi.stubEnv('PATH', bin);
  onTestFinished(() => {
    vi.unstubAllEnvs();
  });
}
