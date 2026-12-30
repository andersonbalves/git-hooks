// Where the repository and the user's configuration live.
import {homedir} from 'node:os';
import {dirname, isAbsolute, join, resolve} from 'node:path';
import {CONFIG_FILE} from '../domain/catalog.ts';
import {isFile, sha256} from './fs.ts';

/** The directory holding `config/catalog.yaml`, starting from `start` and going up. */
export function findRoot(start: string): string | undefined {
  for (let dir = start; ; dir = dirname(dir)) {
    if (isFile(join(dir, CONFIG_FILE))) return dir;
    if (dirname(dir) === dir) return undefined;
  }
}

/** The root to work on: the explicit one when given, else discovered. */
export function resolveRoot(explicit?: string): string {
  if (explicit !== undefined) {
    const path = resolve(explicit);
    if (isFile(join(path, CONFIG_FILE))) return path;
    throw new Error(`${path} is not the repository root (no ${CONFIG_FILE})`);
  }
  const found = findRoot(process.cwd());
  if (found === undefined) {
    throw new Error(`could not find the repository root (no ${CONFIG_FILE} above the current directory)`);
  }
  return found;
}

/** The standard directories for configuration and cache on each system. */
export function userDir(kind: 'config' | 'cache', platform = process.platform, env = process.env): string {
  const home = homedir();
  if (platform === 'win32') {
    const base = kind === 'config' ? env.APPDATA : env.LOCALAPPDATA;
    return join(base ?? join(home, 'AppData', kind === 'config' ? 'Roaming' : 'Local'), 'harness-tui', kind);
  }
  if (platform === 'darwin') {
    return join(home, 'Library', kind === 'config' ? 'Application Support' : 'Caches', 'harness-tui');
  }
  const xdg = kind === 'config' ? env.XDG_CONFIG_HOME : env.XDG_CACHE_HOME;
  return join(xdg && isAbsolute(xdg) ? xdg : join(home, `.${kind}`), 'harness-tui');
}

export function themesDir(): string {
  return join(userDir('config'), 'themes');
}

export function userConfigPath(): string {
  return join(userDir('config'), 'config.toml');
}

/** Where the last upstream checks of the repository at `root` are remembered. */
export function checkCachePath(root: string): string {
  return join(userDir('cache'), `checks-${sha256(root).slice(0, 16)}.json`);
}
