// Interface state: what is on screen and what is running. It does no network or
// Git work, so transitions are testable without a terminal.
import {basename} from 'node:path';
import type {MirrorCheck} from '../app/check.ts';
import {type CheckedMirror, loadChecks, rememberCheck, revalidate, saveChecks} from '../app/check_cache.ts';
import type {HookTarget} from '../app/add_remove.ts';
import {loadCatalog} from '../app/load.ts';
import type {ReleaseOverview} from '../app/release_flow.ts';
import type {UpdatePlan} from '../app/update.ts';
import {type Catalog, findMirror, type Mirror, ORIGINALS, type Source} from '../domain/catalog.ts';
import type {Decision} from '../domain/check.ts';
import type {Finding} from '../domain/finding.ts';
import {descriptionOf, type Hook, languageOf, nameOf} from '../domain/hook.ts';
import {compareText, type HookId, messageOf, type Slug} from '../domain/ids.ts';
import {type Export, exportCatalog} from '../domain/policy.ts';
import {textLines} from '../domain/text.ts';
import type {PullRequest} from '../infra/github.ts';
import type {UserConfig} from '../infra/user_config.ts';
import type {Role, Theme} from '../theme.ts';
import {BINDINGS, paletteActions, type Tab} from './keys.ts';

/** A version to move to; `commit` is what a branch follower moves to. */
export interface Target {
  name: string;
  commit?: string;
}

export interface PinToggle {
  hook: HookId;
  from: string | string[];
  to: string | string[];
  accepted: boolean;
}

/** What is on top of the tab. */
export type Overlay =
  | {kind: 'help'; scroll: number}
  | {kind: 'palette'; query: string; cursor: number}
  /** `original` comes back when the picker closes without a choice. */
  | {kind: 'themes'; names: string[]; cursor: number; original: Theme}
  | {kind: 'targets'; slug: Slug; options: Target[]; cursor: number}
  /** The change a bump makes: pin bumps can be refused one by one. */
  | {kind: 'preview'; slug: Slug; target: Target; subject: string; bumps: PinToggle[]; cursor: number; options: Target[]}
  /** `fields` are the slug, the category and the ref. */
  | {kind: 'add'; fields: string[]; focus: number; error?: string}
  | EditOverlay
  | {kind: 'confirm'; title: string; lines: string[]; scroll: number; run: () => Promise<void>}
  | {kind: 'queue'; items: {plan: UpdatePlan; accepted: boolean}[]; cursor: number}
  | {kind: 'prs'; prs: PullRequest[]; cursor: number}
  | {kind: 'reader'; title: string; lines: string[]; scroll: number};

/**
 * Edits a mirror in place. `fields` are the ref, the license, one per pin in
 * `hooks`, and a scratch row for a new pin; two buttons follow them.
 */
export interface EditOverlay {
  kind: 'edit';
  slug: Slug;
  fields: string[];
  hooks: HookId[];
  focus: number;
  error?: string;
}

export interface HookRow {
  kind: 'hook';
  /** With the mirror's pins and overrides applied. */
  hook: Hook;
  enabled: boolean;
  source: Source;
  /** Absent for hooks authored here. */
  mirror?: Mirror;
  /** The mirror's slug, or `originals`. */
  label: string;
}

export interface GroupRow {
  kind: 'group';
  label: string;
  /** Fold key: a category, or `category/source`. */
  key: string;
  depth: 0 | 1;
  folded: boolean;
  count: number;
  active: number;
}

export type TreeRow = GroupRow | HookRow;

export interface MirrorRow {
  mirror: Mirror;
  status?: Decision;
  exported: number;
}

export type Move = 'down' | 'up' | 'home' | 'end' | 'page_down' | 'page_up';

const NOTICE_WIDTH = 70;

export class State {
  theme: Theme;
  readonly symbols: UserConfig['symbols'];
  readonly root: string;
  readonly repoName: string;
  branch = '';
  dirty = false;
  aheadCommits = 0;
  openPr?: number;

  catalog?: Catalog;
  exported?: Export;
  /** As `exported`, with the disabled hooks still in it. */
  #allHooks: Hook[][] = [];
  checks = new Map<Slug, CheckedMirror>();
  /** Where checks are remembered; absent keeps them in memory only. */
  checkCache?: string;
  doctor?: Finding[];
  release?: ReleaseOverview;
  releaseLoading = false;

  tab: Tab = 'mirrors';
  /** Selected row per tab; on the release tab, the scroll of the changelog. */
  cursors: Record<Tab, number> = {mirrors: 0, hooks: 0, doctor: 0, release: 0};
  /** Narrows the Mirrors and Hooks tabs as the user types. */
  filter = '';
  /** Open overlays; `esc` steps back through them. */
  overlays: Overlay[] = [];
  /** Folded group keys of the hooks tree. */
  folded = new Set<string>();

  log = '';
  /** What is running, if anything. */
  busy?: string;
  /** Set while a bump queue runs; aborting stops it before the next mirror. */
  cancel?: AbortController;
  notice?: {text: string; role: Role};
  /** Terminal rows, for page scrolling. */
  viewport = 30;

  constructor(root: string, theme: Theme, symbols: UserConfig['symbols'] = 'unicode') {
    this.root = root;
    this.theme = theme;
    this.symbols = symbols;
    this.repoName = basename(root) || 'git-hooks';
  }

  /** Unix seconds. */
  now(): number {
    return Math.floor(Date.now() / 1000);
  }

  get overlay(): Overlay | undefined {
    return this.overlays.at(-1);
  }

  /** Shows one overlay, or none, in place of everything open. */
  open(overlay?: Overlay): void {
    const picker = this.overlays.find(open => open.kind === 'themes');
    if (picker) this.theme = picker.original;
    this.overlays = overlay ? [overlay] : [];
  }

  /** Closes what is on top; with nothing open, clears the filter or stops the queue. */
  back(): void {
    const closed = this.overlays.pop();
    if (closed?.kind === 'themes') this.theme = closed.original;
    if (closed) return;
    if (this.canFilter() && this.filter !== '') {
      this.setFilter('');
    } else if (this.cancel) {
      this.cancel.abort();
      this.notify('info', 'stopping after the current mirror');
    }
  }

  /**
   * Shows the first line in the title bar. An error that does not fit there
   * opens in the reader, so its cause is never cut off.
   */
  notify(role: Role, message: string): void {
    const lines = textLines(message);
    const first = lines[0] ?? '';
    const cut = message.trimEnd() !== first || first.length > NOTICE_WIDTH;
    this.notice = {text: `${first.slice(0, NOTICE_WIDTH)}${cut ? '…' : ''}`, role};
    this.log = first;
    if (cut && role === 'error') this.overlays.push({kind: 'reader', title: 'error', lines, scroll: 0});
  }

  /** Reloads the model from disk, keeping the cursor where it makes sense. */
  reload(): void {
    const catalog = loadCatalog(this.root);
    const selected = this.selectedMirror()?.slug;
    this.catalog = catalog;
    this.exported = exportCatalog(catalog);
    const {hooks} = exportCatalog({
      ...catalog,
      manifest: {...catalog.manifest, disabledHooks: []},
      mirrors: catalog.mirrors.map(mirror => ({...mirror, entry: {...mirror.entry, disabledHooks: []}})),
    });
    this.#allHooks = hooks;
    this.#keepChecks([...this.checks.values()]);
    this.#selectMirror(selected);
    this.clampCursors();
    this.doctor = undefined;
  }

  /** Takes the checks remembered from earlier sessions that still apply. */
  loadRememberedChecks(): void {
    if (this.checkCache !== undefined) this.#keepChecks(loadChecks(this.checkCache));
  }

  #keepChecks(checks: CheckedMirror[]): void {
    this.checks = new Map();
    for (const checked of checks) {
      const mirror = this.mirror(checked.check.slug);
      const valid = mirror && revalidate(checked, mirror);
      if (valid) this.checks.set(checked.check.slug, valid);
    }
  }

  /** Stores fresh answers from upstream and remembers them. */
  recordChecks(checks: MirrorCheck[]): void {
    const selected = this.selectedMirror()?.slug;
    for (const check of checks) {
      const mirror = this.mirror(check.slug);
      if (mirror) this.checks.set(check.slug, rememberCheck(check, mirror, this.now()));
    }
    this.#selectMirror(selected);
    if (this.checkCache === undefined) return;
    try {
      saveChecks(this.checkCache, [...this.checks.values()]);
    } catch (error) {
      this.log = `checks not remembered: ${messageOf(error)}`;
    }
  }

  /** How long ago `at` was, for people. */
  age(at: number): string {
    const seconds = this.now() - at;
    if (seconds < 60) return 'just now';
    if (seconds < 3600) return `${Math.floor(seconds / 60)}m ago`;
    if (seconds < 86400) return `${Math.floor(seconds / 3600)}h ago`;
    return `${Math.floor(seconds / 86400)}d ago`;
  }

  mirror(slug: Slug): Mirror | undefined {
    return this.catalog && findMirror(this.catalog, slug);
  }

  statusOf(slug: Slug): Decision | undefined {
    return this.checks.get(slug)?.check.status;
  }

  /** The mirrors that pass the filter: outdated ones first, then by slug. */
  mirrorRows(): MirrorRow[] {
    const {catalog, exported} = this;
    if (!catalog || !exported) return [];
    const rows = catalog.mirrors
      .filter(mirror => this.#matches(mirror.slug))
      .map(mirror => ({
        mirror,
        status: this.statusOf(mirror.slug),
        exported: mirror.source ? exported.hooks[catalog.sources.indexOf(mirror.source)].length : 0,
      }));
    const rank = ({mirror, status}: MirrorRow) =>
      mirror.entry.enabled && status?.decision === 'update_available' ? 0 : 1;
    return rows.sort((a, b) => rank(a) - rank(b) || compareText(a.mirror.slug, b.mirror.slug));
  }

  /** The mirror under the cursor. */
  selectedMirror(): Mirror | undefined {
    return this.mirrorRows()[this.cursors.mirrors]?.mirror;
  }

  #selectMirror(slug: Slug | undefined): void {
    const index = this.mirrorRows().findIndex(row => row.mirror.slug === slug);
    if (index >= 0) this.cursors.mirrors = index;
  }

  #matches(text: string): boolean {
    return text.toLowerCase().includes(this.filter.toLowerCase());
  }

  /**
   * The hooks that pass the filter. Disabled ones stay, so they can be toggled
   * back on; dropped hooks and disabled mirrors are left out.
   */
  hookRows(): HookRow[] {
    const {catalog} = this;
    if (!catalog) return [];
    return catalog.sources.flatMap((source, index) => {
      if (source.kind === 'unknown') return [];
      const mirror = source.slug === undefined ? undefined : findMirror(catalog, source.slug);
      const disabled = (mirror?.entry ?? catalog.manifest).disabledHooks;
      return this.#allHooks[index]
        .filter(hook => [hook.id, nameOf(hook), descriptionOf(hook), languageOf(hook)].some(text => this.#matches(text)))
        .map(hook => {
          const enabled = !disabled.includes(hook.id);
          return {kind: 'hook' as const, hook, enabled, source, mirror, label: source.slug ?? ORIGINALS};
        });
    });
  }

  /** The hooks tab as a tree: category, source, hooks. A filter unfolds it. */
  hooksTree(): TreeRow[] {
    const group = (depth: 0 | 1, key: string, label: string, hooks: HookRow[]): GroupRow => ({
      kind: 'group',
      label,
      key,
      depth,
      folded: this.filter === '' && this.folded.has(key),
      count: hooks.length,
      active: hooks.filter(row => row.enabled).length,
    });
    return [...Map.groupBy(this.hookRows(), row => row.source.category)].flatMap(([category, hooks]) => {
      const top = group(0, category, category, hooks);
      if (top.folded) return [top];
      const sources = [...Map.groupBy(hooks, row => row.label)].flatMap(([label, own]): TreeRow[] => {
        const source = group(1, `${category}/${label}`, label, own);
        return source.folded ? [source] : [source, ...own];
      });
      return [top, ...sources];
    });
  }

  selectedTreeRow(): TreeRow | undefined {
    return this.hooksTree()[this.cursors.hooks];
  }

  /**
   * What toggling the row under the cursor changes. On a group, disables every
   * hook if any is active, else enables them all.
   */
  hooksToggle(): {targets: HookTarget[]; enabled: boolean} | undefined {
    const row = this.selectedTreeRow();
    if (!row) return undefined;
    const hooks =
      row.kind === 'hook'
        ? [row]
        : this.hookRows().filter(({source, label}) =>
            [source.category, `${source.category}/${label}`].includes(row.key),
          );
    return {
      targets: hooks.map(({mirror, hook}) => ({slug: mirror?.slug, hook: hook.id})),
      enabled: !hooks.some(hook => hook.enabled),
    };
  }

  /** Folds every category: the view a session starts with. */
  foldCategories(): void {
    this.folded = new Set(this.catalog?.sources.map(source => source.category));
    this.clampCursors();
  }

  toggleFold(): void {
    const row = this.selectedTreeRow();
    if (row?.kind === 'group' && !this.folded.delete(row.key)) this.folded.add(row.key);
  }

  /** Folds the open group under the cursor, or jumps to the enclosing one. */
  collapse(): void {
    const tree = this.hooksTree();
    const row = tree[this.cursors.hooks];
    if (!row) return;
    if (row.kind === 'group' && !row.folded) {
      this.folded.add(row.key);
      return;
    }
    const depth = row.kind === 'group' ? row.depth : 2;
    const parent = tree
      .slice(0, this.cursors.hooks)
      .findLastIndex(above => above.kind === 'group' && above.depth < depth);
    if (parent >= 0) this.cursors.hooks = parent;
  }

  /** Unfolds the group under the cursor, or steps into an open one. */
  expand(): void {
    const row = this.selectedTreeRow();
    if (row?.kind !== 'group') return;
    // An open group always has a child below it.
    if (row.folded) this.folded.delete(row.key);
    else this.cursors.hooks += 1;
  }

  canFilter(): boolean {
    return this.tab === 'mirrors' || this.tab === 'hooks';
  }

  setFilter(filter: string): void {
    this.filter = filter;
    this.clampCursors();
  }

  #length(tab: Tab): number {
    switch (tab) {
      case 'mirrors':
        return this.mirrorRows().length;
      case 'hooks':
        return this.hooksTree().length;
      case 'doctor':
        return this.doctor?.length ?? 0;
      case 'release':
        return textLines(this.release?.changelog ?? '').length;
    }
  }

  clampCursors(): void {
    for (const tab of ['mirrors', 'hooks', 'doctor'] as const) {
      this.cursors[tab] = clamp(this.cursors[tab], this.#length(tab));
    }
  }

  /** Moves the cursor, or scrolls, whatever is on top. */
  move(by: Move): void {
    const {overlay} = this;
    if (!overlay) {
      this.cursors[this.tab] = moved(this.cursors[this.tab], by, this.#length(this.tab), this.viewport);
    } else if ('scroll' in overlay) {
      const length = overlay.kind === 'help' ? Object.values(BINDINGS).flat().length : overlay.lines.length;
      overlay.scroll = moved(overlay.scroll, by, length, this.viewport);
    } else if ('cursor' in overlay) {
      overlay.cursor = moved(overlay.cursor, by, choices(overlay).length, this.viewport);
      if (overlay.kind === 'themes') this.previewTheme?.(overlay.names[overlay.cursor]);
    }
  }

  /** Set by the session, which knows where theme files live. */
  previewTheme?: (name: string) => void;
}

/** What the cursor of an overlay moves through. */
function choices(overlay: Extract<Overlay, {cursor: number}>): unknown[] {
  switch (overlay.kind) {
    case 'palette':
      return paletteActions(overlay.query);
    case 'themes':
      return overlay.names;
    case 'targets':
      return overlay.options;
    case 'preview':
      return overlay.bumps;
    case 'queue':
      return overlay.items;
    case 'prs':
      return overlay.prs;
  }
}

function clamp(position: number, length: number): number {
  return Math.max(0, Math.min(position, length - 1));
}

function moved(from: number, by: Move, length: number, viewport: number): number {
  const half = Math.max(1, Math.floor(viewport / 2));
  const to = {down: from + 1, up: from - 1, home: 0, end: length, page_down: from + half, page_up: from - half}[by];
  return clamp(to, length);
}
