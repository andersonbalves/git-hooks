// Catalog mutations that verify and commit one catalog unit at a time, the
// `commit` of a pending edit, and the local `undo`.
import {readFileSync} from 'node:fs';
import {basename, extname, join} from 'node:path';
import {isDeepStrictEqual} from 'node:util';
import {parse as parseToml, type TomlTable} from 'smol-toml';
import {type Catalog, findMirror, GENERATED_DIR, HOOKS_FILE, MANIFEST_FILE, ORIGINALS} from '../domain/catalog.ts';
import {errorsOf, findingLine} from '../domain/finding.ts';
import {entryOf} from '../domain/hook.ts';
import {
  type Category,
  compareText,
  type HookId,
  messageOf,
  parseCategory,
  parseRef,
  parseSlug,
  type RefName,
  type Slug,
} from '../domain/ids.ts';
import {effectiveRef, type MirrorEntry, type MirrorsFile, type Pins} from '../domain/manifest.ts';
import {type CatalogCommit, commitSubject, isWorkBranch, workBranchName} from '../domain/release.ts';
import type {GitOps} from '../infra/git.ts';
import {parseHooks, parseManifest} from '../infra/yaml/parse.ts';
import {
  addMirror,
  disableMirror,
  enableMirror,
  type HookTarget,
  type NewMirror,
  rebuildOutputs,
  setHooksEnabled,
  uninstallMirror,
} from './add_remove.ts';
import {type Change, editManifest} from './edit.ts';
import {loadCatalog} from './load.ts';
import {type Remote, type Synced, syncMirror} from './sync.ts';
import {applyUpdate, type UpdatePlan} from './update.ts';
import {verify} from './verify.ts';

/** What one commit may touch: a mirror, or a category's originals. */
export type CatalogUnit = `mirror:${string}` | `originals:${string}`;

/** Outcome of a mutation that attempts to commit on `feat/YYYYMMDD`. */
export type MutationOutcome =
  | {kind: 'committed'; branch: string; sha: string; subject: string; summary: string}
  /** Files were written, but verification needs a follow-up (e.g. pins). */
  | {kind: 'deferred'; branch: string; summary: string; reason: string}
  /** Nothing tracked changed (e.g. an idempotent sync). */
  | {kind: 'no_changes'; branch: string; summary: string};

export function outcomeSummary(outcome: MutationOutcome): string {
  const {branch, summary} = outcome;
  switch (outcome.kind) {
    case 'committed':
      return `${summary}\ncommitted on \`${branch}\`: ${outcome.subject}`;
    case 'deferred':
      return `${summary}\nleft uncommitted on \`${branch}\` (${outcome.reason}); configure pins and run \`harness-tui commit\``;
    case 'no_changes':
      return summary;
  }
}

async function ensureCleanAndBranch(root: string, today: string, git: GitOps): Promise<string> {
  if (await git.isDirty(root)) {
    throw new Error(
      'working tree has uncommitted changes; run `harness-tui commit` to finish a pending catalog edit, or clean the working tree first',
    );
  }
  return ensureBranch(root, today, git);
}

/**
 * Moves to the work branch. When that brought in newer commits, whatever the
 * caller planned came from an older catalog, so it has to be reviewed again.
 */
async function ensureBranch(root: string, today: string, git: GitOps): Promise<string> {
  const before = await git.headSha(root);
  const branch = await git.ensureWorkBranch(root, workBranchName(today));
  if ((await git.headSha(root)) !== before) {
    throw new Error(
      `\`main\` was behind origin: now on \`${branch}\` with the current catalog. Nothing was changed; review the operation and run it again`,
    );
  }
  return branch;
}

/** Rebuilds the outputs and fails unless the whole catalog verifies. */
function rebuildAndVerify(root: string): string {
  const {written, hooks} = rebuildOutputs(root);
  const errors = errorsOf(verify(root).findings);
  if (errors.length > 0) throw new Error(errors.map(findingLine).join('\n'));
  return `rebuilt ${written} outputs (${hooks} hooks)`;
}

async function commitAll(
  root: string,
  branch: string,
  commit: CatalogCommit,
  summary: string,
  git: GitOps,
): Promise<MutationOutcome> {
  const subject = commitSubject(commit);
  const sha = await git.stageAndCommit(root, [], subject);
  return {kind: 'committed', branch, sha, subject, summary};
}

/** Commits what is on disk under the message its changes imply. */
async function commitInferred(root: string, branch: string, summary: string, git: GitOps): Promise<MutationOutcome> {
  return commitAll(root, branch, await inferCatalogCommit(root, loadCatalog(root), git), summary, git);
}

/** Runner files by the category of the originals whose `entry` they implement. */
function runnerCategories(root: string, catalog: Catalog): Map<string, Category> {
  const byCommand = new Map<string, Category>();
  for (const source of catalog.sources) {
    if (source.kind !== 'original') continue;
    for (const hook of source.hooks) {
      const command = entryOf(hook)?.trim().split(/\s+/)[0];
      if (command) byCommand.set(command, source.category);
    }
  }
  const runners = new Map<string, Category>();
  /** Reads a table of commands; a file without one declares no runners. */
  const collect = (file: string, table: (text: string) => unknown, pathOf: (target: string) => string | undefined) => {
    let commands: unknown;
    try {
      commands = table(readFileSync(join(root, file), 'utf8'));
    } catch {
      return;
    }
    for (const [command, target] of Object.entries(commands ?? {})) {
      const category = byCommand.get(command);
      const path = typeof target === 'string' ? pathOf(target) : undefined;
      if (category !== undefined && path !== undefined) runners.set(path, category);
    }
  };
  collect(
    'pyproject.toml',
    text => (parseToml(text).project as TomlTable | undefined)?.scripts,
    target => {
      const module = /^runners\.([^:]+)/.exec(target)?.[1];
      return module && `runners/${module.replaceAll('.', '/')}.py`;
    },
  );
  collect(
    'package.json',
    text => JSON.parse(text).bin,
    target => target.replace(/^(?:\.\/)+/, ''),
  );
  return runners;
}

function originalsPath(catalog: Catalog, category: Category): string {
  return `${catalog.config.sourceRoot}/${category}/${ORIGINALS}/${HOOKS_FILE}`;
}

/** The hook ids an originals file had at `HEAD`. */
async function headHooks(root: string, catalog: Catalog, category: Category, git: GitOps): Promise<HookId[]> {
  const text = await git.fileAtHead(root, originalsPath(catalog, category));
  try {
    return text === undefined ? [] : parseHooks(text).map(hook => hook.id);
  } catch {
    return [];
  }
}

/** Category of every original hook, on disk or at `HEAD`. */
async function originalCategories(root: string, catalog: Catalog, git: GitOps): Promise<Map<HookId, Category>> {
  const categories = new Map<HookId, Category>();
  for (const {kind, category, hooks} of catalog.sources) {
    if (kind !== 'original') continue;
    for (const hook of hooks) categories.set(hook.id, category);
    for (const id of await headHooks(root, catalog, category, git)) {
      if (!categories.has(id)) categories.set(id, category);
    }
  }
  return categories;
}

function toggledOriginals(before: MirrorsFile, after: MirrorsFile): HookId[] {
  const toggled = new Set(before.disabledHooks).symmetricDifference(new Set(after.disabledHooks));
  return [...toggled].sort(compareText);
}

interface PendingEdit {
  unit: CatalogUnit;
  /** The manifest at `HEAD`, when there is one. */
  before?: MirrorsFile;
  changed: string[];
}

/** Finds the single catalog unit the working tree changes against `HEAD`. */
export async function detectSingleUnit(root: string, catalog: Catalog, git: GitOps): Promise<PendingEdit> {
  const changed = await git.changedFiles(root);
  if (changed.length === 0) throw new Error('working tree is clean: nothing to commit');

  const headText = await git.fileAtHead(root, MANIFEST_FILE);
  const before = headText === undefined ? undefined : parseManifest(headText);
  const {config, manifest} = catalog;
  const derived = [config.output, config.docsOutput, config.noticesOutput, config.skillCatalogOutput];
  const runners = runnerCategories(root, catalog);
  const categories = await originalCategories(root, catalog, git);

  const units = new Set<CatalogUnit>();
  const unrelated: string[] = [];
  const tests: string[] = [];
  let hasRunner = false;

  const compareManifests = () => {
    if (!before) {
      for (const slug of manifest.mirrors.keys()) units.add(`mirror:${slug}`);
      return;
    }
    if (before.githubMirrorUrl !== manifest.githubMirrorUrl || before.defaultRef !== manifest.defaultRef) {
      unrelated.push(`${MANIFEST_FILE} (global settings)`);
    }
    for (const slug of new Set([...before.mirrors.keys(), ...manifest.mirrors.keys()])) {
      if (!isDeepStrictEqual(before.mirrors.get(slug), manifest.mirrors.get(slug))) units.add(`mirror:${slug}`);
    }
    for (const hook of toggledOriginals(before, manifest)) {
      const category = categories.get(hook);
      if (category === undefined) unrelated.push(`${MANIFEST_FILE} (unknown hook \`${hook}\`)`);
      else units.add(`originals:${category}`);
    }
  };

  for (const path of changed) {
    if (derived.includes(path) || path.startsWith(GENERATED_DIR)) continue;
    if (path === MANIFEST_FILE) {
      compareManifests();
    } else if (path.startsWith(`${config.sourceRoot}/`)) {
      const parts = path.slice(config.sourceRoot.length + 1).split('/');
      if (parts[1] === ORIGINALS) units.add(`originals:${parseCategory(parts[0])}`);
      else if (parts.length < 4) unrelated.push(path);
      else if (parts.length > 4 || parts[3] !== 'README.md') {
        units.add(`mirror:${parseSlug(`${parts[1]}/${parts[2]}`)}`);
      }
    } else if (runners.has(path)) {
      hasRunner = true;
      units.add(`originals:${runners.get(path)}`);
    } else if (path.startsWith('tests/')) {
      tests.push(path);
    } else {
      unrelated.push(path);
    }
  }

  const [unit, ...others] = [...units].sort(compareText);
  if (unit === undefined) {
    throw new Error('no catalog mirror or originals changes detected in the working tree');
  }
  if (others.length > 0) {
    const names = [unit, ...others];
    throw new Error(`at most one catalog unit may be committed at once, found ${names.length}: ${names.join(', ')}`);
  }
  // Tests belong to the commit only next to the runner they cover.
  if (unit.startsWith('mirror:') || !hasRunner) unrelated.push(...tests);
  if (unrelated.length > 0) {
    throw new Error(`cannot mix \`${unit}\` with unrelated modified files: ${unrelated.join(', ')}`);
  }
  return {unit, before, changed};
}

/** Infers the exact commit from the single changed unit on disk vs `HEAD`. */
export async function inferCatalogCommit(
  root: string,
  catalog: Catalog,
  git: GitOps,
  customSummary?: string,
): Promise<CatalogCommit> {
  const pending = await detectSingleUnit(root, catalog, git);
  const name = pending.unit.slice(pending.unit.indexOf(':') + 1);
  if (pending.unit.startsWith('mirror:')) return inferMirrorCommit(name, pending.before, catalog.manifest);
  const summary = customSummary?.trim();
  if (summary) return {kind: 'originals_fix', category: name, summary};
  return inferOriginalsCommit(root, catalog, name, pending, git);
}

function inferMirrorCommit(slug: Slug, before: MirrorsFile | undefined, after: MirrorsFile): CatalogCommit {
  const old = before?.mirrors.get(slug);
  const now = after.mirrors.get(slug);
  if (!now) return old ? {kind: 'mirror_remove', slug} : {kind: 'mirror_configure', slug, detail: 'sync'};
  const reference = effectiveRef(after, slug);
  if (!before || !old) return {kind: 'mirror_add', slug, reference};
  if (!old.enabled && now.enabled) return {kind: 'mirror_enable', slug, reference};
  if (old.enabled && !now.enabled) return {kind: 'mirror_disable', slug};
  const from = effectiveRef(before, slug);
  if (from !== reference) return {kind: 'mirror_bump', slug, from, to: reference};
  return {kind: 'mirror_configure', slug, detail: configuredParts(old, now)};
}

/** Which settings of an entry changed, for the commit message. */
function configuredParts(old: MirrorEntry, now: MirrorEntry): string {
  const differs = (...keys: (keyof MirrorEntry)[]) => keys.some(key => !isDeepStrictEqual(old[key], now[key]));
  const parts = [
    differs('pins') && 'pins',
    differs('overrides') && 'overrides',
    differs('drop', 'disabledHooks') && 'hooks',
    differs('license') && 'license',
  ];
  return parts.filter(Boolean).join(', ') || 'sync';
}

async function inferOriginalsCommit(
  root: string,
  catalog: Catalog,
  category: Category,
  {before, changed}: PendingEdit,
  git: GitOps,
): Promise<CatalogCommit> {
  const old = new Set(await headHooks(root, catalog, category, git));
  const source = catalog.sources.find(item => item.kind === 'original' && item.category === category);
  const hooks = source?.hooks.map(hook => hook.id) ?? [];
  const added = [...new Set(hooks).difference(old)];
  const removed = [...old.difference(new Set(hooks))];
  if (added.length === 1 && removed.length === 0) return {kind: 'originals_add', category, hook: added[0]};
  if (removed.length === 1 && added.length === 0) return {kind: 'originals_remove', category, hook: removed[0]};

  const toggled = before ? toggledOriginals(before, catalog.manifest) : [];
  const runner = changed.find(path => path.startsWith('runners/'));
  let target = hooks.length === 1 ? hooks[0] : 'hooks';
  if (toggled.length === 1) target = toggled[0];
  else if (runner !== undefined) target = basename(runner, extname(runner)).replaceAll('_', '-');
  return {kind: 'originals_update', category, target};
}

/** Builds, verifies and commits a pending single-unit edit. */
export async function commitPending(
  root: string,
  today: string,
  git: GitOps,
  customSummary?: string,
): Promise<MutationOutcome> {
  if (!(await git.isDirty(root))) throw new Error('working tree is clean: nothing to commit');
  const branch = await git.ensureWorkBranch(root, workBranchName(today));
  const summary = rebuildAndVerify(root);
  const commit = await inferCatalogCommit(root, loadCatalog(root), git, customSummary);
  return commitAll(root, branch, commit, summary, git);
}

/** Bumps one mirror, rebuilds, verifies and commits. */
export async function bumpAndCommit(
  root: string,
  catalog: Catalog,
  plan: UpdatePlan,
  today: string,
  git: GitOps,
  remote: Remote,
): Promise<MutationOutcome> {
  const {slug} = plan;
  const branch = await ensureCleanAndBranch(root, today, git);
  let synced: Synced;
  try {
    synced = await applyUpdate(root, catalog, plan, remote);
  } catch (error) {
    // The tree was clean, so everything changed in these paths came from this bump.
    const dir = findMirror(catalog, slug)?.dir;
    try {
      await git.restorePaths(root, [MANIFEST_FILE, ...(dir === undefined ? [] : [dir])]);
    } catch (cleanup) {
      throw new Error(`${messageOf(error)}\nfiles were left modified: ${messageOf(cleanup)}`);
    }
    throw error;
  }

  const files = `(${synced.written.length} files)`;
  let rebuilt: string;
  try {
    rebuilt = rebuildAndVerify(root);
  } catch (error) {
    const summary = `${slug}: synced at \`${synced.reference}\` ${files}`;
    return {kind: 'deferred', branch, summary, reason: messageOf(error)};
  }
  if (!(await git.isDirty(root))) {
    return {kind: 'no_changes', branch, summary: `${slug}: already up to date at \`${synced.reference}\``};
  }
  return commitAll(
    root,
    branch,
    bumpCommit(plan),
    `${slug}: bumped to \`${synced.reference}\` ${files}; ${rebuilt}`,
    git,
  );
}

/** The commit a plan is recorded as. */
export function bumpCommit({slug, from, to}: UpdatePlan): CatalogCommit {
  return from === to
    ? {kind: 'mirror_configure', slug, detail: 'sync'}
    : {kind: 'mirror_bump', slug, from: parseRef(from), to: parseRef(to)};
}

/** How a bump queue ended. Every entry of `done` is already committed. */
export interface QueueReport {
  done: Slug[];
  /** The mirror the queue stopped at, and why. */
  failed?: {slug: Slug; problem: string};
  remaining: Slug[];
}

/**
 * Bumps mirrors one after the other, one commit each. Stops at the first that
 * cannot be committed, or before the next one once `cancel` is aborted.
 */
export async function bumpQueue(
  root: string,
  plans: UpdatePlan[],
  today: string,
  git: GitOps,
  remote: Remote,
  cancel: AbortSignal,
): Promise<QueueReport> {
  const done: Slug[] = [];
  const remainingFrom = (index: number) => plans.slice(index).map(plan => plan.slug);
  for (const [index, plan] of plans.entries()) {
    if (cancel.aborted) return {done, remaining: remainingFrom(index)};
    const position = `[${index + 1}/${plans.length}]`;
    remote.progress(`${position} ${plan.slug}`);
    let problem: string;
    try {
      const numbered = {...remote, progress: (line: string) => remote.progress(`${position} ${line}`)};
      // Each commit moves the catalog, so every bump starts from what is on disk.
      const outcome = await bumpAndCommit(root, loadCatalog(root), plan, today, git, numbered);
      if (outcome.kind !== 'deferred') {
        done.push(plan.slug);
        continue;
      }
      problem = outcomeSummary(outcome);
    } catch (error) {
      problem = messageOf(error);
    }
    return {done, failed: {slug: plan.slug, problem}, remaining: remainingFrom(index + 1)};
  }
  return {done, remaining: []};
}

/** Adds a mirror and commits it, or defers when its hooks need pins. */
export async function addAndCommit(
  root: string,
  catalog: Catalog,
  added: NewMirror,
  today: string,
  git: GitOps,
  remote: Remote,
): Promise<MutationOutcome> {
  const {slug, reference} = added;
  const branch = await ensureCleanAndBranch(root, today, git);
  const synced = await addMirror(root, catalog, added, remote);
  const summary = `added ${slug} at \`${reference}\` (license: ${synced.license})`;
  let rebuilt: string;
  try {
    rebuilt = rebuildAndVerify(root);
  } catch (error) {
    return {kind: 'deferred', branch, summary, reason: messageOf(error)};
  }
  return commitAll(root, branch, {kind: 'mirror_add', slug, reference}, `${summary}; ${rebuilt}`, git);
}

/** Removes a mirror permanently and commits. */
export async function removeAndCommit(
  root: string,
  catalog: Catalog,
  slug: Slug,
  today: string,
  git: GitOps,
): Promise<MutationOutcome> {
  const branch = await ensureCleanAndBranch(root, today, git);
  const summary = uninstallMirror(root, catalog, slug);
  rebuildAndVerify(root);
  return commitAll(root, branch, {kind: 'mirror_remove', slug}, summary, git);
}

/** Enables a disabled mirror and commits, or defers when pins are needed. */
export async function enableAndCommit(
  root: string,
  catalog: Catalog,
  slug: Slug,
  today: string,
  git: GitOps,
  remote: Remote,
): Promise<MutationOutcome> {
  const branch = await ensureCleanAndBranch(root, today, git);
  const summary = await enableMirror(root, catalog, slug, remote);
  try {
    rebuildAndVerify(root);
  } catch (error) {
    return {kind: 'deferred', branch, summary, reason: messageOf(error)};
  }
  const reference = effectiveRef(catalog.manifest, slug);
  return commitAll(root, branch, {kind: 'mirror_enable', slug, reference}, summary, git);
}

/** Disables an active mirror and commits. */
export async function disableAndCommit(
  root: string,
  catalog: Catalog,
  slug: Slug,
  today: string,
  git: GitOps,
): Promise<MutationOutcome> {
  const branch = await ensureCleanAndBranch(root, today, git);
  const summary = disableMirror(root, catalog, slug);
  rebuildAndVerify(root);
  return commitAll(root, branch, {kind: 'mirror_disable', slug}, summary, git);
}

/** Syncs one mirror again at its pinned ref; commits if files changed. */
export async function syncAndCommit(
  root: string,
  catalog: Catalog,
  slug: Slug,
  today: string,
  git: GitOps,
  remote: Remote,
): Promise<MutationOutcome> {
  const mirror = findMirror(catalog, slug);
  if (!mirror) throw new Error(`\`${slug}\` is not in config/mirrors.yaml`);
  if (!mirror.entry.enabled) throw new Error(`\`${slug}\` is disabled in config/mirrors.yaml; enable it first`);
  const branch = await ensureCleanAndBranch(root, today, git);
  const synced = await syncMirror(root, catalog.manifest, mirror, remote);
  const rebuilt = rebuildAndVerify(root);
  const summary = `${slug}: synced at \`${synced.reference}\` (${synced.written.length} written); ${rebuilt}`;
  if (!(await git.isDirty(root))) return {kind: 'no_changes', branch, summary};
  return commitAll(root, branch, {kind: 'mirror_configure', slug, detail: 'sync'}, summary, git);
}

/** Toggles hooks of a single catalog unit and commits. */
export async function toggleHooksAndCommit(
  root: string,
  catalog: Catalog,
  targets: HookTarget[],
  enabled: boolean,
  today: string,
  git: GitOps,
): Promise<MutationOutcome> {
  if (targets.length === 0) throw new Error('no hooks selected');
  const categories = await originalCategories(root, catalog, git);
  const units = new Set(
    targets.map(({slug, hook}): CatalogUnit => {
      if (slug !== undefined) return `mirror:${slug}`;
      const category = categories.get(hook);
      if (category === undefined) throw new Error(`unknown original hook \`${hook}\``);
      return `originals:${category}`;
    }),
  );
  if (units.size > 1) {
    throw new Error(
      'select a single mirror or originals source group to toggle hooks (at most 1 catalog unit per commit)',
    );
  }
  const branch = await ensureCleanAndBranch(root, today, git);
  const summary = setHooksEnabled(root, catalog, targets, enabled);
  rebuildAndVerify(root);
  return commitInferred(root, branch, summary, git);
}

/** Settings to change on a mirror; absent ones stay as they are. */
export interface MirrorSettings {
  reference?: RefName;
  /** `null` goes back to the detected license. */
  license?: string | null;
  pins?: Pins;
}

/** Edits a mirror in place, which also finishes a deferred add, and commits. */
export async function editMirrorAndCommit(
  root: string,
  catalog: Catalog,
  slug: Slug,
  {reference, license, pins}: MirrorSettings,
  today: string,
  git: GitOps,
  remote: Remote,
): Promise<MutationOutcome> {
  if (await git.isDirty(root)) {
    const {unit} = await detectSingleUnit(root, catalog, git);
    if (unit !== `mirror:${slug}`) {
      throw new Error(
        `working tree already has uncommitted changes for \`${unit}\`; commit or clean them before editing \`${slug}\``,
      );
    }
  }
  const branch = await ensureBranch(root, today, git);
  const mirror = findMirror(catalog, slug);
  if (!mirror) throw new Error('mirror vanished');

  const changes: Change[] = [];
  const refMoved = reference !== undefined && reference !== mirror.reference;
  if (refMoved) changes.push({kind: 'set_ref', slug, reference});
  if (license !== undefined) changes.push({kind: 'set_license', slug, license: license ?? undefined});
  if (pins) changes.push({kind: 'set_pins', slug, pins});
  if (changes.length === 0) return {kind: 'no_changes', branch, summary: 'nothing to change'};
  editManifest(root, changes);
  remote.progress('config/mirrors.yaml updated');

  let done = `${slug}: updated`;
  if (refMoved && mirror.entry.enabled) {
    try {
      const synced = await syncMirror(root, catalog.manifest, {...mirror, reference}, remote);
      done = `${slug}: synced at \`${reference}\` (${synced.written.length} files)`;
    } catch (error) {
      throw new Error(`${slug}: ${messageOf(error)}`);
    }
  }
  return commitInferred(root, branch, `${done}; ${rebuildAndVerify(root)}`, git);
}

/** Drops the last commit of a `feat/*` branch while it is still only local. */
export async function undoLastCommit(root: string, git: GitOps): Promise<string> {
  const branch = await git.currentBranch(root);
  if (!isWorkBranch(branch)) {
    throw new Error(`undo is only available on a \`feat/*\` work branch (currently on \`${branch}\`)`);
  }
  if (await git.isDirty(root)) {
    throw new Error('working tree has uncommitted changes; discard or commit them before undoing');
  }
  if ((await git.aheadCount(root, 'main')) === 0) {
    throw new Error(`\`${branch}\` has no commits ahead of \`main\` to undo`);
  }
  if (await git.isHeadPushed(root, branch)) {
    throw new Error('the latest commit has already been pushed to `origin` and cannot be undone locally');
  }
  const subject = (await git.commitSubjectsSince(root, 'main')).at(-1) ?? 'last commit';
  await git.resetLastCommit(root);
  return `reverted unpushed commit on \`${branch}\`: ${subject}`;
}
