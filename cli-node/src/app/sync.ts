// `sync`: refresh a mirror's verbatim files from the configured mirror.
import {readFileSync, rmSync} from 'node:fs';
import {join} from 'node:path';
import {LOCK_FILE, type Mirror} from '../domain/catalog.ts';
import {compareText, messageOf, ownerOf, parseRef, parseSha, repoOf, type Sha, type Slug} from '../domain/ids.ts';
import {detectLicenseIn, NOASSERTION} from '../domain/license.ts';
import {archiveUrl, type MirrorsFile} from '../domain/manifest.ts';
import {whitelistedFiles} from '../infra/archive.ts';
import {today} from '../infra/clock.ts';
import {isMissing, sha256, writeAtomic} from '../infra/fs.ts';
import type {GitHubApi} from '../infra/github.ts';
import type {Downloader} from '../infra/http.ts';
import {lockText} from '../infra/yaml/emit.ts';

/** What a sync talks to, and whom it tells. */
export interface Remote {
  downloader: Downloader;
  github: GitHubApi;
  progress(message: string): void;
}

/** Per-mirror overrides, for when the mirror has no API access. */
export interface Overrides {
  commit?: Map<Slug, string>;
  branch?: Map<Slug, string>;
  /** Skip GitHub entirely (no commit, no branch resolution). */
  withoutApi?: boolean;
}

/** What syncing one mirror did. */
export interface Synced {
  slug: Slug;
  reference: string;
  written: string[];
  removed: string[];
  /** The license the manifest exports for this mirror after the sync. */
  license: string;
  commit?: Sha;
  branch?: string;
  /** Notes for the human: what changed beyond the file bytes. */
  notes: string[];
}

/**
 * Downloads `mirror.reference`, rewrites the verbatim files, records checksums,
 * commit and branch in the lock, and detects the license.
 */
export async function syncMirror(
  root: string,
  manifest: MirrorsFile,
  mirror: Mirror,
  {downloader, github, progress}: Remote,
  overrides: Overrides = {},
): Promise<Synced> {
  const {slug, reference, entry, lock: old} = mirror;
  const dir = join(root, mirror.dir);
  const url = archiveUrl(manifest, slug, reference);
  progress(`downloading ${url}`);
  const downloaded = await whitelistedFiles(await downloader.get(url), entry.extraFiles);
  const files = [...downloaded].sort(([a], [b]) => compareText(a, b));

  // Files the old lock knows about that upstream no longer ships.
  const removed = [...(old?.files.keys() ?? [])].filter(name => {
    if (downloaded.has(name)) return false;
    try {
      rmSync(join(dir, name));
      return true;
    } catch (error) {
      if (isMissing(error)) return false;
      throw error;
    }
  });
  const written = files.filter(([name, bytes]) => !holds(join(dir, name), bytes)).map(([name]) => name);
  for (const [name, bytes] of files) writeAtomic(join(dir, name), bytes);

  // The manifest's manual license wins; otherwise the detected one is exported.
  const detected = detectLicenseIn(files.map(([name, bytes]) => [name, Buffer.from(bytes).toString('utf8')]));
  const notes: string[] = [];
  if (entry.license === undefined) {
    notes.push(
      detected === NOASSERTION
        ? `no license could be detected; set \`license\` under \`${slug}\` in config/mirrors.yaml`
        : `license detected: ${detected}`,
    );
  }

  const commit = await resolveCommit(mirror, github, overrides, notes);
  const branch = await resolveBranch(mirror, github, overrides, notes);
  const digests = new Map(files.map(([name, bytes]) => [name, sha256(bytes)]));
  writeAtomic(
    join(dir, LOCK_FILE),
    lockText({reference: parseRef(reference), commit, synced: today(), branch, license: detected, files: digests}),
  );
  written.push(LOCK_FILE);
  return {slug, reference, written, removed, license: entry.license ?? detected, commit, branch, notes};
}

function holds(path: string, bytes: Uint8Array): boolean {
  try {
    return readFileSync(path).equals(bytes);
  } catch {
    return false;
  }
}

async function resolveCommit(
  {slug, reference}: Mirror,
  github: GitHubApi,
  overrides: Overrides,
  notes: string[],
): Promise<Sha | undefined> {
  const chosen = overrides.commit?.get(slug);
  if (chosen !== undefined) return parseSha(chosen);
  if (overrides.withoutApi) return undefined;
  let sha: string | undefined;
  try {
    sha = (await github.commitOf(ownerOf(slug), repoOf(slug), reference))?.sha;
  } catch (error) {
    notes.push(`commit not resolved: ${messageOf(error)}`);
    return undefined;
  }
  if (sha !== undefined) return parseSha(sha);
  notes.push(`upstream has no commit for ref \`${reference}\``);
  return undefined;
}

async function resolveBranch(
  {slug, lock}: Mirror,
  github: GitHubApi,
  overrides: Overrides,
  notes: string[],
): Promise<string | undefined> {
  const chosen = overrides.branch?.get(slug);
  if (chosen !== undefined) return chosen;
  if (overrides.withoutApi) return lock?.branch;
  try {
    return (await github.repo(ownerOf(slug), repoOf(slug))).defaultBranch;
  } catch (error) {
    notes.push(`default branch not resolved: ${messageOf(error)}`);
    return lock?.branch;
  }
}
