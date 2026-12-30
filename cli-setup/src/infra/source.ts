// The catalog, read through Git at one revision. Consumers can always reach it:
// it is the repository that prek clones to run the hooks.
import {existsSync, mkdtempSync, rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join, resolve} from 'node:path';
import {HOOKS_CATALOG_FILE, type HooksCatalog, newestRelease, parseCatalog} from '../domain/catalog.ts';
import {UsageError} from '../domain/errors.ts';
import {git, run} from './process.ts';

const COMMIT = /^[0-9a-f]{40}$/;

/** A path is made absolute, because prek resolves it from other folders. */
export function resolveAddress(address: string | undefined, cwd: string): string {
  if (!address) {
    throw new UsageError('the address of the catalog is missing: pass `--catalog <url or path>` or set GIT_HOOKS_CATALOG');
  }
  const path = resolve(cwd, address);
  return existsSync(path) ? path : address;
}

export const sameAddress = (a: string, b: string): boolean => bare(a) === bare(b);
const bare = (address: string) => address.replace(/\/+$/, '').replace(/\.git$/, '');

export class CatalogSource {
  readonly address: string;
  readonly #isPath: boolean;
  readonly #read = new Map<string, Promise<HooksCatalog | undefined>>();

  constructor(address: string) {
    this.address = address;
    this.#isPath = existsSync(address);
  }

  async newest(): Promise<string | undefined> {
    const list = await git(tmpdir(), 'ls-remote', '--tags', '--refs', this.address);
    return newestRelease(list.split('\n').flatMap(line => line.split('refs/tags/')[1] ?? []));
  }

  /**
   * What to write as `rev`: a tag or a commit id as given, and anything that
   * moves, such as `HEAD` or a branch, as the commit it names now.
   */
  async pin(revision: string | undefined): Promise<string> {
    if (revision === undefined) {
      const newest = await this.newest();
      if (newest === undefined) throw new Error(`${this.address} has no release yet: choose a revision with \`--rev\``);
      return newest;
    }
    if (COMMIT.test(revision)) return revision;
    if (revision.startsWith('-')) throw new UsageError(`\`${revision}\` is not a revision`);
    const refs = (await git(tmpdir(), 'ls-remote', this.address, revision, `${revision}^{}`)).split('\n').map(line => line.split('\t'));
    if (refs.some(([, name]) => name === `refs/tags/${revision}`)) return revision;
    const branch = refs.find(([, name]) => name === revision || name === `refs/heads/${revision}`)?.[0];
    if (branch) return branch;
    // An abbreviated commit id: only a clone can complete it.
    return this.#inRepository(revision, async (dir, commit) => (await git(dir, 'rev-parse', '--verify', `${commit}^{commit}`)).trim());
  }

  /** The hooks catalog of a revision; undefined when it publishes none. */
  read(revision: string): Promise<HooksCatalog | undefined> {
    let found = this.#read.get(revision);
    if (!found) {
      found = this.#inRepository(revision, async (dir, commit) => {
        const {ok, stdout} = await run(dir, 'git', ['show', `${commit}:${HOOKS_CATALOG_FILE}`]);
        return ok ? parseCatalog(stdout) : undefined;
      });
      this.#read.set(revision, found);
    }
    return found;
  }

  async require(revision: string): Promise<HooksCatalog> {
    const catalog = await this.read(revision);
    if (!catalog) throw new Error(`the revision ${revision} of the catalog does not publish ${HOOKS_CATALOG_FILE}: choose a newer one`);
    return catalog;
  }

  /** Runs `work` in a repository that has the revision, under the name given. */
  async #inRepository<T>(revision: string, work: (dir: string, commit: string) => Promise<T>): Promise<T> {
    if (this.#isPath) {
      const {ok} = await run(this.address, 'git', ['rev-parse', '--verify', '--quiet', '--end-of-options', `${revision}^{commit}`]);
      if (!ok) throw new Error(`the catalog has no revision ${revision}`);
      return work(this.address, revision);
    }
    const dir = mkdtempSync(join(tmpdir(), 'git-hooks-'));
    try {
      await git(dir, 'init', '-q', '--bare');
      const shallow = await run(dir, 'git', ['fetch', '-q', '--depth', '1', '--no-tags', this.address, revision]);
      if (shallow.ok) return await work(dir, 'FETCH_HEAD');
      // Some servers refuse to serve a commit by its id.
      await git(dir, 'fetch', '-q', this.address, '+refs/heads/*:refs/heads/*', '+refs/tags/*:refs/tags/*');
      const {ok} = await run(dir, 'git', ['rev-parse', '--verify', '--quiet', '--end-of-options', `${revision}^{commit}`]);
      if (!ok) throw new Error(`the catalog has no revision ${revision}`);
      return await work(dir, revision);
    } finally {
      rmSync(dir, {recursive: true, force: true});
    }
  }
}
