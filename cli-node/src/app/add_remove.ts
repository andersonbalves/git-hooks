// Bringing mirrors and hooks in, taking them out, and toggling them.
import {rmdirSync} from 'node:fs';
import {join} from 'node:path';
import {type Catalog, findMirror, type Mirror} from '../domain/catalog.ts';
import {errorsOf, findingLine} from '../domain/finding.ts';
import {
  type Category,
  compareText,
  type HookId,
  messageOf,
  ownerOf,
  parseRef,
  type RefName,
  repoOf,
  type Slug,
} from '../domain/ids.ts';
import {newEntry, relativeDir} from '../domain/manifest.ts';
import {exportCatalog} from '../domain/policy.ts';
import {newestStableTag} from '../domain/version.ts';
import {removeDirAndEmptyParent} from '../infra/fs.ts';
import type {GitHubApi} from '../infra/github.ts';
import {generate, writeOutputs} from './build.ts';
import {type Change, editManifest} from './edit.ts';
import {licenseTexts, loadCatalog} from './load.ts';
import {recommendationsText} from './recommendations.ts';
import {type Remote, type Synced, syncMirror} from './sync.ts';

/** A new mirror's declaration. */
export interface NewMirror {
  slug: Slug;
  category: Category;
  reference: RefName;
  /** A manual license, for when detection is known to be wrong. */
  license?: string;
}

/** Resolves `latest`, or nothing at all, into the newest stable tag. */
export async function resolveRef(github: GitHubApi, slug: Slug, requested?: string): Promise<RefName> {
  if (requested !== undefined && requested !== 'latest') return parseRef(requested);
  const tags = await github.tags(ownerOf(slug), repoOf(slug));
  const newest = newestStableTag(tags.map(tag => tag.name));
  if (newest === undefined) {
    throw new Error(`\`${slug}\` publishes no stable version tag; pass \`--ref\` explicitly`);
  }
  return parseRef(newest);
}

function requireMirror(catalog: Catalog, slug: Slug): Mirror {
  const mirror = findMirror(catalog, slug);
  if (!mirror) throw new Error(`\`${slug}\` is not in config/mirrors.yaml`);
  return mirror;
}

/** Deletes a mirror's directory and the owner and category left empty. */
function removeFiles(root: string, catalog: Catalog, {dir, entry}: Mirror): void {
  removeDirAndEmptyParent(join(root, dir));
  try {
    rmdirSync(join(root, catalog.config.sourceRoot, entry.category));
  } catch {
    // The category still holds other sources.
  }
}

/** Undoes a manifest change and drops the files it brought in, best effort. */
function rollBack(root: string, catalog: Catalog, mirror: Mirror, change: Change): void {
  try {
    editManifest(root, [change]);
  } catch {
    // The original failure is the one worth reporting.
  }
  try {
    removeFiles(root, catalog, mirror);
  } catch {
    // Same.
  }
}

/**
 * Declares the mirror and syncs it for the first time. A failed sync leaves no
 * trace: entry and directory go back out.
 */
export async function addMirror(root: string, catalog: Catalog, added: NewMirror, remote: Remote): Promise<Synced> {
  const {slug, category, reference, license} = added;
  if (catalog.manifest.mirrors.has(slug)) throw new Error(`\`${slug}\` is already in config/mirrors.yaml`);
  const entry = {...newEntry(category), reference, license};
  editManifest(root, [{kind: 'add', slug, entry}]);
  remote.progress('config/mirrors.yaml updated');
  const mirror = {slug, entry, reference, dir: relativeDir(category, slug, catalog.config.sourceRoot)};
  try {
    return await syncMirror(root, catalog.manifest, mirror, remote);
  } catch (error) {
    rollBack(root, catalog, mirror, {kind: 'remove', slug});
    throw new Error(`${slug}: ${messageOf(error)}`);
  }
}

/** Regenerates every output from the state on disk. */
export function rebuildOutputs(root: string): {written: number; hooks: number} {
  const catalog = loadCatalog(root);
  const generation = generate(catalog, licenseTexts(root, catalog), recommendationsText(root));
  const errors = errorsOf(generation.findings);
  if (errors.length > 0) throw new Error(errors.map(findingLine).join('\n'));
  return {
    written: writeOutputs(root, generation).length,
    hooks: exportCatalog(catalog).hooks.flat().length,
  };
}

function rebuildAfter(root: string, done: string): {written: number; hooks: number} {
  try {
    return rebuildOutputs(root);
  } catch (error) {
    throw new Error(`${done} — the build refused:\n${messageOf(error)}`);
  }
}

/** Deletes the entry and the directory, then regenerates the outputs. */
export function uninstallMirror(root: string, catalog: Catalog, slug: Slug): string {
  const mirror = requireMirror(catalog, slug);
  editManifest(root, [{kind: 'remove', slug}]);
  removeFiles(root, catalog, mirror);
  const done = `config/mirrors.yaml: entry removed; ${mirror.dir}/ removed`;
  const {written, hooks} = rebuildAfter(root, done);
  return `${done}; rebuilt ${written} outputs (${hooks} hooks)`;
}

/** Keeps the entry with `enabled: false`, deletes the files and rebuilds. */
export function disableMirror(root: string, catalog: Catalog, slug: Slug): string {
  const mirror = requireMirror(catalog, slug);
  editManifest(root, [{kind: 'set_enabled', slug, enabled: false}]);
  removeFiles(root, catalog, mirror);
  const {written, hooks} = rebuildAfter(root, `${slug}: disabled`);
  return `${slug}: disabled (${mirror.dir}/ removed); rebuilt ${written} outputs (${hooks} hooks)`;
}

/**
 * Clears `enabled: false`, downloads the files at the configured ref and
 * rebuilds. A failed download goes back to disabled.
 */
export async function enableMirror(root: string, catalog: Catalog, slug: Slug, remote: Remote): Promise<string> {
  const mirror = requireMirror(catalog, slug);
  editManifest(root, [{kind: 'set_enabled', slug, enabled: true}]);
  remote.progress('config/mirrors.yaml updated');
  let synced: Synced;
  try {
    synced = await syncMirror(root, catalog.manifest, mirror, remote);
  } catch (error) {
    if (!mirror.entry.enabled) rollBack(root, catalog, mirror, {kind: 'set_enabled', slug, enabled: false});
    throw new Error(`${slug}: ${messageOf(error)}`);
  }
  const done = `${slug}: enabled at \`${synced.reference}\` (${synced.written.length} files)`;
  try {
    const {written, hooks} = rebuildOutputs(root);
    return `${done}; rebuilt ${written} outputs (${hooks} hooks)`;
  } catch (error) {
    return `${done} — set pins (p) to export:\n${messageOf(error)}`;
  }
}

/** A hook to toggle; without a slug it is an original. */
export interface HookTarget {
  slug?: Slug;
  hook: HookId;
}

/** Toggles hooks in `config/mirrors.yaml`, keeping their pins and overrides. */
export function setHooksEnabled(root: string, catalog: Catalog, targets: HookTarget[], enabled: boolean): string {
  const changes = [...Map.groupBy(targets, target => target.slug)].map(([slug, group]): Change => {
    const toggled = group.map(target => target.hook);
    if (slug === undefined) {
      const order = catalog.sources.filter(source => source.kind === 'original').flatMap(source => source.hooks);
      const hooks = toggle(catalog.manifest.disabledHooks, toggled, enabled, order.map(hook => hook.id));
      return {kind: 'set_original_disabled_hooks', hooks};
    }
    const {entry, source} = requireMirror(catalog, slug);
    const order = source?.hooks.map(hook => hook.id) ?? [];
    return {kind: 'set_disabled_hooks', slug, hooks: toggle(entry.disabledHooks, toggled, enabled, order)};
  });
  editManifest(root, changes);

  const verb = enabled ? 'enabled' : 'disabled';
  const label = targets.length === 1 ? `hook \`${targets[0].hook}\` ${verb}` : `${targets.length} hooks ${verb}`;
  const {written, hooks} = rebuildAfter(root, `${label} in config/mirrors.yaml`);
  return `${label}; rebuilt ${written} outputs (${hooks} active)`;
}

/** The new disabled list: in file order, then the ids no file has, sorted. */
function toggle(disabled: HookId[], toggled: HookId[], enabled: boolean, order: HookId[]): HookId[] {
  const next = new Set(enabled ? disabled.filter(id => !toggled.includes(id)) : [...disabled, ...toggled]);
  const known = [...new Set(order)].filter(id => next.delete(id));
  return [...known, ...[...next].sort(compareText)];
}
