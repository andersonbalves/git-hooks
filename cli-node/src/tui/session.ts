// What the interface does: keys become actions, and actions change the state or
// run an operation, one at a time, while the interface keeps answering.
import {readdirSync} from 'node:fs';
import {parse as parsePath} from 'node:path';
import {resolveRef} from '../app/add_remove.ts';
import {generate, writeOutputs} from '../app/build.ts';
import {checkMirrors, isOutdated, type MirrorCheck} from '../app/check.ts';
import {
  addAndCommit,
  bumpAndCommit,
  bumpCommit,
  bumpQueue,
  commitPending,
  disableAndCommit,
  editMirrorAndCommit,
  enableAndCommit,
  inferCatalogCommit,
  type MutationOutcome,
  outcomeSummary,
  type QueueReport,
  removeAndCommit,
  syncAndCommit,
  toggleHooksAndCommit,
  undoLastCommit,
} from '../app/commit_flow.ts';
import {compareUpstream} from '../app/diff.ts';
import {diagnose, fixBranches} from '../app/doctor.ts';
import {licenseTexts} from '../app/load.ts';
import {recommendationsText} from '../app/recommendations.ts';
import {
  executePr,
  executeRelease,
  nextStep,
  type PrPlan,
  planPr,
  planRelease,
  planUnfinishedRelease,
  type ReleasePlan,
  releaseOverview,
} from '../app/release_flow.ts';
import type {Remote} from '../app/sync.ts';
import {planUpdate, planUpdates, type UpdatePlan} from '../app/update.ts';
import type {Catalog, Mirror} from '../domain/catalog.ts';
import {errorsOf, type Finding, findingLine} from '../domain/finding.ts';
import {compareText, messageOf, ownerOf, parseCategory, parseSlug, repoOf, type Slug} from '../domain/ids.ts';
import {type Pins, upstreamUrl} from '../domain/manifest.ts';
import {calVerText, commitSubject, isWorkBranch} from '../domain/release.ts';
import {textLines} from '../domain/text.ts';
import {copyToClipboard} from '../infra/clipboard.ts';
import {today} from '../infra/clock.ts';
import {readIfExists, writeAtomic} from '../infra/fs.ts';
import {GitCli, type GitOps} from '../infra/git.ts';
import {GhApi, type GitHubApi} from '../infra/github.ts';
import {type Downloader, Http} from '../infra/http.ts';
import {checkCachePath, themesDir, userConfigPath} from '../infra/paths.ts';
import {run} from '../infra/process.ts';
import type {UserConfig} from '../infra/user_config.ts';
import {resolveTheme, type Theme} from '../theme.ts';
import {editedSettings, editOverlay, editPress, movedFocus, type Press, typed, uninstallIndex} from './dialogs.ts';
import {type Action, actionFor, paletteActions, TABS, type Tab} from './keys.ts';
import {type Overlay, State, type Target} from './state.ts';

export interface Services {
  git: GitOps;
  github: GitHubApi;
  downloader: Downloader;
}

/** Checks older than this are asked again before a whole batch relies on them. */
const FRESH_SECONDS = 3600;
const UNCOMMITTED = 'working tree has uncommitted changes; commit or clean first';
const DISABLED = 'mirror is disabled: press space to enable it first';

export class Session {
  readonly state: State;
  readonly #services: Services;
  /** Called whenever the screen may have to change. */
  onChange = () => {};
  onQuit = () => {};
  /** Hands the terminal to `$EDITOR`; set by whoever owns the terminal. */
  openEditor?: (path: string) => Promise<void>;
  #releaseRequest = 0;

  constructor(root: string, theme: Theme, symbols?: UserConfig['symbols'], services?: Services) {
    this.state = new State(root, theme, symbols);
    this.state.previewTheme = name => this.#setTheme(name);
    this.#services = services ?? {git: new GitCli(), github: new GhApi(), downloader: new Http()};
  }

  /** Loads everything a session starts with. */
  async start(): Promise<void> {
    const {state} = this;
    state.reload();
    state.checkCache = checkCachePath(state.root);
    state.loadRememberedChecks();
    state.foldCategories();
    await this.#refreshGit();
    const count = state.catalog?.mirrors.length ?? 0;
    state.log = `${count} mirrors loaded; ctrl-r checks upstream, ctrl-b bumps selected, f1 shows keys`;
  }

  /** Finds the branch's open PR for the title bar. */
  async findOpenPr(): Promise<void> {
    const {root, branch} = this.state;
    if (!isWorkBranch(branch)) return;
    // Only a badge: without GitHub it is simply not shown.
    const pr = await this.#services.github.findOpenPr(root, branch, 'main').catch(() => undefined);
    this.state.openPr = pr?.number;
    this.onChange();
  }

  /** Handles one key; whatever fails is shown, never thrown. */
  async press(press: Press): Promise<void> {
    try {
      await this.#handle(press);
    } catch (error) {
      this.state.notify('error', messageOf(error));
    }
    this.onChange();
  }

  async #handle(press: Press): Promise<void> {
    const {state} = this;
    const {overlay} = state;
    const global = actionFor('global', press.key === 'ctrl-c' ? 'ctrl-q' : press.key);
    if (global === 'quit') return this.onQuit();

    // Typing into a dialog takes everything else.
    if (overlay?.kind === 'add' || overlay?.kind === 'edit' || overlay?.kind === 'palette') {
      if (press.key === 'esc') return state.back();
      if (overlay.kind === 'add') return this.#addPress(overlay, press);
      if (overlay.kind === 'edit') return this.#editPress(overlay, press);
      if (press.text !== undefined || press.key === 'backspace') {
        overlay.query = typed(overlay.query, press);
        overlay.cursor = 0;
        return;
      }
    }
    if (overlay?.kind === 'preview' && press.key.toLowerCase() === 'v') return this.#chooseTarget(overlay);
    if (overlay?.kind === 'queue' && press.key === 'ctrl-d') {
      return this.#showDiff(overlay.items[overlay.cursor].plan.slug);
    }

    const action = actionFor(overlay ? 'overlay' : state.tab, press.key) ?? (global === 'build' && overlay ? undefined : global);
    if (action) return this.#execute(action);
    if (overlay) return;
    if (press.key === 'esc') return state.back();
    if (press.key === 'enter' && state.tab === 'hooks') return state.toggleFold();
    if (state.canFilter()) state.setFilter(typed(state.filter, press));
  }

  /** Runs one action against the current state. */
  async #execute(action: Action): Promise<void> {
    const {state} = this;
    const selected = state.selectedMirror();
    switch (action) {
      case 'quit':
        return this.onQuit();
      case 'back':
        return state.back();
      case 'help':
        return state.open({kind: 'help', scroll: 0});
      case 'palette':
        return state.open({kind: 'palette', query: '', cursor: 0});
      case 'theme':
        state.open();
        return state.open({kind: 'themes', names: themeNames(), cursor: 0, original: state.theme});
      case 'tab_mirrors':
        return this.openTab('mirrors');
      case 'tab_hooks':
        return this.openTab('hooks');
      case 'tab_doctor':
        return this.openTab('doctor');
      case 'tab_release':
        return this.openTab('release');
      case 'next_tab':
      case 'previous_tab': {
        const by = action === 'next_tab' ? 1 : TABS.length - 1;
        return this.openTab(TABS[(TABS.indexOf(state.tab) + by) % TABS.length]);
      }
      case 'down':
      case 'up':
      case 'home':
      case 'end':
      case 'page_down':
      case 'page_up':
        return state.move(action);
      case 'toggle':
        return this.#toggle();
      case 'open':
        return this.#open();
      case 'collapse':
        return state.collapse();
      case 'expand':
        return state.expand();
      case 'check_selected':
        if (selected) await this.#check([selected]);
        return;
      case 'check_all':
        await this.#check(state.catalog?.mirrors.filter(mirror => mirror.entry.enabled) ?? []);
        return;
      case 'bump':
        return this.#bumpSelected();
      case 'bump_queue':
        return this.#reviewQueue();
      case 'diff':
        return selected && this.#showDiff(selected.slug);
      case 'sync':
        return this.#confirmSync();
      case 'add_mirror':
        return state.open({kind: 'add', fields: ['', '', ''], focus: 0});
      case 'remove_mirror':
        return selected && this.#confirmUninstall(selected);
      case 'edit_mirror':
        return selected ? state.open(editOverlay(selected)) : state.notify('warning', 'no mirror selected');
      case 'edit_manifest':
        return this.#editManifest();
      case 'build':
        return this.#build();
      case 'open_upstream':
        if (!selected) return;
        return this.#openUrl(upstreamUrl(selected.entry, selected.slug));
      case 'copy':
        return this.#copy();
      case 'doctor_run':
        return this.#runDoctor();
      case 'doctor_fix':
        return this.#fixDoctor();
      case 'next_step':
        return this.#nextStep();
      case 'release_refresh':
        return this.#refreshRelease();
      case 'commit_change':
        return this.#confirmCommit();
      case 'undo_commit':
        return this.#confirmUndo();
      case 'finalize_branch':
        return this.#previewPr();
      case 'generate_release':
        return this.#generateRelease();
    }
  }

  /** `enter` on what is on top, or on a finding. */
  async #open(): Promise<void> {
    const {state} = this;
    const {overlay} = state;
    switch (overlay?.kind) {
      case undefined: {
        const finding = state.doctor?.[state.cursors.doctor];
        if (state.tab === 'doctor' && finding) {
          state.open({kind: 'reader', title: finding.subject, lines: findingDetail(finding), scroll: 0});
        }
        return;
      }
      case 'palette': {
        const action = paletteActions(overlay.query)[overlay.cursor];
        if (!action) return;
        state.open();
        return this.#execute(action);
      }
      case 'themes': {
        const name = overlay.names[overlay.cursor];
        state.open();
        this.#setTheme(name);
        persistTheme(name);
        state.log = `theme set to ${name} in config.toml`;
        return;
      }
      case 'targets':
        return this.#previewBump(overlay.slug, overlay.options[overlay.cursor], overlay.options);
      case 'preview': {
        const accepted = overlay.bumps.filter(bump => bump.accepted);
        state.open();
        return this.#bump(overlay.slug, overlay.target.name, accepted.length === 0 ? undefined : new Map(accepted.map(({hook, to}) => [hook, to])));
      }
      case 'prs': {
        const {number} = overlay.prs[overlay.cursor];
        state.open();
        return this.#previewRelease(number);
      }
      case 'queue': {
        if (this.#isBusy()) return;
        const plans = overlay.items.filter(item => item.accepted).map(item => item.plan);
        state.open();
        return this.#runQueue(plans);
      }
      case 'confirm':
        if (this.#isBusy()) return;
        state.open();
        return overlay.run();
    }
  }

  async openTab(tab: Tab): Promise<void> {
    const {state} = this;
    state.open();
    state.tab = tab;
    if (tab === 'doctor' && !state.doctor) await this.#runDoctor();
    if (tab === 'release') await this.#refreshRelease();
  }

  async #refreshGit(): Promise<void> {
    const {state} = this;
    const {git} = this.#services;
    state.branch = await git.currentBranch(state.root).catch(() => '');
    state.dirty = await git.isDirty(state.root).catch(() => false);
    const working = isWorkBranch(state.branch);
    state.aheadCommits = working ? await git.aheadCount(state.root, 'main').catch(() => 0) : 0;
    if (!working) state.openPr = undefined;
  }

  // --- Operations ---------------------------------------------------------

  #isBusy(): boolean {
    if (this.state.busy !== undefined) this.state.notify('warning', 'an operation is already running');
    return this.state.busy !== undefined;
  }

  /**
   * Runs one operation, marking the interface busy, and reports how it ended.
   * Resolves to nothing when it could not start or failed.
   */
  async #run<T>(label: string, operation: () => Promise<T>, summary: (result: T) => string): Promise<T | undefined> {
    const {state} = this;
    if (this.#isBusy()) return undefined;
    state.busy = label;
    this.onChange();
    try {
      const result = await operation();
      state.notify('success', summary(result));
      return result;
    } catch (error) {
      state.notify('error', messageOf(error));
      return undefined;
    } finally {
      state.busy = undefined;
      state.cancel = undefined;
    }
  }

  /** Runs an operation that changes the repository, then reads it again. */
  async #change(label: string, operation: (root: string, catalog: Catalog) => Promise<string>): Promise<void> {
    const {state} = this;
    const {catalog, root} = state;
    if (!catalog || this.#isBusy()) return;
    await this.#run(label, () => operation(root, catalog), text => text);
    try {
      state.reload();
    } catch (error) {
      state.log = messageOf(error);
    }
    await this.#refreshGit();
    if (state.tab === 'release') await this.#refreshRelease();
  }

  #progress = (line: string): void => {
    this.state.log = line;
    if (this.state.busy !== undefined) this.state.busy = line.slice(0, 50);
    this.onChange();
  };

  #remote(): Remote {
    const {github, downloader} = this.#services;
    return {github, downloader, progress: this.#progress};
  }

  // --- Mirrors and hooks --------------------------------------------------

  async #toggle(): Promise<void> {
    const {state} = this;
    const {git} = this.#services;
    const {overlay} = state;
    if (overlay) {
      const item =
        overlay.kind === 'queue'
          ? overlay.items[overlay.cursor]
          : overlay.kind === 'preview'
            ? overlay.bumps[overlay.cursor]
            : undefined;
      if (item) item.accepted = !item.accepted;
      return;
    }
    if (this.#isBusy()) return;
    if (state.tab === 'hooks') {
      const toggle = state.hooksToggle();
      if (!toggle) return;
      const {targets, enabled} = toggle;
      return this.#change(enabled ? 'enabling hooks' : 'disabling hooks', (root, catalog) =>
        toggleHooksAndCommit(root, catalog, targets, enabled, today(), git).then(settle),
      );
    }
    const mirror = state.selectedMirror();
    if (!mirror) return;
    const {slug, dir} = mirror;
    if (!mirror.entry.enabled) {
      return this.#change(`enabling ${slug}`, (root, catalog) =>
        enableAndCommit(root, catalog, slug, today(), git, this.#remote()).then(settle),
      );
    }
    this.#confirm(
      `disable ${slug}`,
      [`deletes the local files in ${dir}/,`, 'keeps the config/mirrors.yaml entry, regenerates the catalog and commits.'],
      () =>
        this.#change(`disabling ${slug}`, (root, catalog) =>
          disableAndCommit(root, catalog, slug, today(), git).then(settle),
        ),
    );
  }

  /** Asks before running something, on top of whatever is open. */
  #confirm(title: string, lines: string[], action: () => Promise<void>): void {
    this.state.overlays.push({kind: 'confirm', title, lines, scroll: 0, run: action});
  }

  #confirmUninstall({slug, dir}: Mirror): void {
    this.#confirm(
      `uninstall ${slug}`,
      ['deletes the entry permanently from config/mirrors.yaml,', `deletes ${dir}/, regenerates the catalog and commits.`],
      () =>
        this.#change(`uninstalling ${slug}`, (root, catalog) =>
          removeAndCommit(root, catalog, slug, today(), this.#services.git).then(settle),
        ),
    );
  }

  #confirmSync(): void {
    const mirror = this.state.selectedMirror();
    if (!mirror) return;
    if (!mirror.entry.enabled) return this.state.notify('info', DISABLED);
    const {slug, reference} = mirror;
    this.#confirm(
      `sync ${slug}`,
      [`re-downloads the verbatim files at \`${reference}\``, 'and commits if lock checksums changed.'],
      () =>
        this.#change(`syncing ${slug}`, (root, catalog) =>
          syncAndCommit(root, catalog, slug, today(), this.#services.git, this.#remote()).then(settle),
        ),
    );
  }

  async #addPress(overlay: Extract<Overlay, {kind: 'add'}>, press: Press): Promise<void> {
    if (movedFocus(overlay, press, overlay.fields.length)) return;
    if (press.key !== 'enter') {
      overlay.fields[overlay.focus] = typed(overlay.fields[overlay.focus], press);
      return;
    }
    const [slug, category, reference] = overlay.fields.map(field => field.trim());
    try {
      parseSlug(slug);
      parseCategory(category);
    } catch (error) {
      overlay.error = messageOf(error);
      return;
    }
    // Refused while busy, so what was typed is not lost.
    if (this.#isBusy()) return;
    this.state.open();
    const {git, github} = this.#services;
    await this.#change(`adding ${slug}`, async (root, catalog) => {
      const added = {slug, category, reference: await resolveRef(github, slug, reference || undefined)};
      return settle(await addAndCommit(root, catalog, added, today(), git, this.#remote()));
    });
  }

  async #editPress(overlay: Extract<Overlay, {kind: 'edit'}>, press: Press): Promise<void> {
    const {state} = this;
    const mirror = state.mirror(overlay.slug);
    if (!mirror) return state.open();
    const uninstall = overlay.focus === uninstallIndex(overlay);
    if (press.key === 'ctrl-x' || (press.key === 'enter' && uninstall)) return this.#confirmUninstall(mirror);
    if (press.key !== 'enter') return editPress(overlay, press);
    let settings: ReturnType<typeof editedSettings>;
    try {
      settings = editedSettings(overlay, mirror);
    } catch (error) {
      overlay.error = messageOf(error);
      return;
    }
    if (this.#isBusy()) return;
    state.open();
    await this.#change(`editing ${mirror.slug}`, (root, catalog) =>
      editMirrorAndCommit(root, catalog, mirror.slug, settings, today(), this.#services.git, this.#remote()).then(settle),
    );
  }

  /** Asks upstream about some mirrors and remembers the answers. */
  async #check(mirrors: Mirror[]): Promise<MirrorCheck[] | undefined> {
    const {catalog} = this.state;
    if (!catalog || mirrors.length === 0) return undefined;
    const slugs = mirrors.map(mirror => mirror.slug);
    const label = slugs.length === 1 ? `checking ${slugs[0]}` : `checking ${slugs.length} mirrors`;
    return this.#run(
      label,
      async () => {
        const checks = await checkMirrors(catalog, this.#services.github, slugs);
        this.state.recordChecks(checks);
        return checks;
      },
      checks => `checked ${slugs.length} mirror${slugs.length === 1 ? '' : 's'}, ${checks.filter(isOutdated).length} outdated`,
    );
  }

  /** `ctrl-b`: previews the bump, asking upstream first when it has to. */
  async #bumpSelected(): Promise<void> {
    const {state} = this;
    const mirror = state.selectedMirror();
    if (!mirror) return;
    if (state.dirty) return state.notify('warning', UNCOMMITTED);
    if (!mirror.entry.enabled) return state.notify('info', DISABLED);
    if (!state.statusOf(mirror.slug) && !(await this.#check([mirror]))) return;
    const status = state.statusOf(mirror.slug);
    switch (status?.decision) {
      case 'update_available':
        return this.#previewBump(mirror.slug, {name: status.target, commit: status.commit ?? undefined}, []);
      case 'up_to_date':
        return state.notify('info', 'already up to date');
      case 'unreachable':
        return state.notify('error', status.reason);
    }
  }

  #previewBump(slug: Slug, target: Target, options: Target[]): void {
    const mirror = this.state.mirror(slug);
    if (!mirror) return this.state.open();
    const plan = planUpdate(mirror, target.name, target.commit);
    const bumps = plan.pinBumps.map(bump => ({...bump, accepted: true}));
    this.state.open({kind: 'preview', slug, target, subject: commitSubject(bumpCommit(plan)), bumps, cursor: 0, options});
  }

  /** `v` in the preview: any other upstream tag. */
  async #chooseTarget({slug, options}: Extract<Overlay, {kind: 'preview'}>): Promise<void> {
    let targets: Target[] | undefined = options;
    if (targets.length === 0) {
      targets = await this.#run(
        `fetching tags for ${slug}`,
        async () => {
          const tags = await this.#services.github.tags(ownerOf(slug), repoOf(slug));
          return tags.slice(0, 30).map(({name, sha}) => ({name, commit: sha || undefined}));
        },
        tags => (tags.length === 0 ? 'no upstream tags found' : 'tags loaded'),
      );
    }
    if (targets?.length) this.state.overlays.push({kind: 'targets', slug, options: targets, cursor: 0});
  }

  /** Bumps one mirror, moving only the pins that were accepted. */
  async #bump(slug: Slug, target: string, accepted?: Pins): Promise<void> {
    const {git} = this.#services;
    await this.#change(`bumping ${slug}`, async (root, catalog) => {
      const mirror = this.state.mirror(slug);
      if (!mirror) throw new Error(`\`${slug}\` is not in config/mirrors.yaml`);
      const pinsAfter = accepted && new Map([...mirror.entry.pins, ...accepted]);
      const plan = {...planUpdate(mirror, target), pinsAfter};
      return settle(await bumpAndCommit(root, catalog, plan, today(), git, this.#remote()));
    });
  }

  /** `ctrl-a`: lists every outdated mirror, all of them accepted. */
  async #reviewQueue(): Promise<void> {
    const {state} = this;
    if (state.dirty) return state.notify('warning', UNCOMMITTED);
    const stale = state.catalog?.mirrors.filter(({slug, entry}) => {
      const checked = state.checks.get(slug);
      return entry.enabled && (!checked || state.now() - checked.at > FRESH_SECONDS);
    });
    if (stale?.length && !(await this.#check(stale))) return;
    if (!state.catalog) return;
    const plans = planUpdates(
      state.catalog,
      [...state.checks.values()].map(checked => checked.check),
    );
    if (plans.length === 0) return state.notify('info', 'no mirror has an update');
    plans.sort((a, b) => compareText(a.slug, b.slug));
    state.open({kind: 'queue', items: plans.map(plan => ({plan, accepted: true})), cursor: 0});
  }

  async #runQueue(plans: UpdatePlan[]): Promise<void> {
    if (plans.length === 0) return this.state.notify('info', 'no mirror selected');
    const cancel = new AbortController();
    this.state.cancel = cancel;
    await this.#change(`bumping ${plans.length} mirrors`, async root =>
      queueSummary(await bumpQueue(root, plans, today(), this.#services.git, this.#remote(), cancel.signal)),
    );
  }

  async #showDiff(slug: Slug): Promise<void> {
    const {state} = this;
    const {catalog} = state;
    const status = state.statusOf(slug);
    if (status?.decision === 'up_to_date') return state.notify('info', 'already up to date: nothing to compare');
    // A tag cannot tell what is newer; the last check can.
    const to = status?.decision === 'update_available' ? status.target : undefined;
    if (!catalog) return;
    const found = await this.#run(
      'fetching the compare',
      () => compareUpstream(catalog, this.#services.github, slug, to),
      () => 'compare fetched',
    );
    if (!found) return;
    const lines = [
      `compare: ${found.htmlUrl}`,
      ...found.commits.slice(0, 60).map(({sha, date = '', subject}) => `${sha.slice(0, 12)} ${date} ${subject}`),
      ...(found.truncated ? ['… more commits exist; open the compare URL'] : []),
      '',
      ...found.files.map(file => `  ${file.status} ${file.name}`),
    ];
    state.overlays.push({kind: 'reader', title: slug, lines, scroll: 0});
  }

  async #editManifest(): Promise<void> {
    const {state} = this;
    if (!this.openEditor || !(process.env.EDITOR || process.env.VISUAL)) {
      return state.notify('warning', 'set $EDITOR to use this');
    }
    await this.openEditor(`${state.root}/config/mirrors.yaml`);
    state.log = 'config/mirrors.yaml edited';
    await this.#refreshGit();
    state.reload();
  }

  async #openUrl(url: string): Promise<void> {
    const openers: Partial<Record<NodeJS.Platform, string[][]>> = {
      darwin: [['open']],
      win32: [['rundll32', 'url.dll,FileProtocolHandler']],
    };
    for (const [program, ...args] of openers[process.platform] ?? [['xdg-open'], ['wslview']]) {
      const opened = await run(undefined, program, [...args, url]).catch(() => undefined);
      if (opened?.ok) {
        this.state.log = `opened ${url}`;
        return;
      }
    }
    this.state.notify('error', `no browser: ${url}`);
  }

  #copy(): void {
    const {state} = this;
    const row = state.selectedTreeRow();
    const mirror = state.selectedMirror();
    let text: string | undefined;
    if (state.tab === 'mirrors' && mirror) text = `  - id: ${repoOf(mirror.slug)}`;
    if (state.tab === 'hooks' && row?.kind === 'hook') text = `      - id: ${row.hook.id}`;
    if (text === undefined) return state.notify('pending', 'nothing to copy');
    copyToClipboard(text);
    state.notify('success', `copied: ${text.trim()}`);
  }

  #setTheme(name: string): void {
    try {
      this.state.theme = resolveTheme(name, {symbols: 'unicode', colors: {}}, themesDir());
    } catch (error) {
      this.state.log = messageOf(error);
    }
  }

  // --- Catalog ------------------------------------------------------------

  async #build(): Promise<void> {
    await this.#change('building', async (root, catalog) => {
      const generation = generate(catalog, licenseTexts(root, catalog), recommendationsText(root));
      const errors = errorsOf(generation.findings);
      if (errors.length > 0) throw new Error(errors.map(findingLine).join('\n'));
      const written = writeOutputs(root, generation).length;
      return written === 0 ? 'catalog is up to date' : `rebuilt ${written} outputs`;
    });
  }

  async #runDoctor(): Promise<void> {
    const {state} = this;
    const {catalog} = state;
    if (!catalog) return;
    const findings = await this.#run(
      'running the checks',
      () => diagnose(state.root, catalog),
      found => {
        const errors = errorsOf(found).length;
        return `${errors} errors, ${found.length - errors} warnings`;
      },
    );
    if (!findings) return;
    state.doctor = findings;
    state.cursors.doctor = 0;
  }

  async #fixDoctor(): Promise<void> {
    await this.#change('applying fixes', async (root, catalog) => {
      const fixed = await fixBranches(root, catalog, this.#services.github, this.#progress);
      return fixed.length === 0 ? 'nothing to fix' : `filled the branch for ${fixed.join(', ')}`;
    });
  }

  async #confirmCommit(): Promise<void> {
    const {state} = this;
    const {git} = this.#services;
    if (!state.catalog || this.#isBusy()) return;
    if (!(await git.isDirty(state.root))) return state.notify('info', 'working tree is clean: nothing to commit');
    const commit = await inferCatalogCommit(state.root, state.catalog, git);
    this.#confirm(
      'Commit catalog change',
      ['runs `build` + `verify`, ensures `feat/YYYYMMDD`, and commits:', '', `  ${commitSubject(commit)}`],
      () => this.#change('committing catalog change', root => commitPending(root, today(), git).then(settle)),
    );
  }

  async #confirmUndo(): Promise<void> {
    const {state} = this;
    const {git} = this.#services;
    const {root, branch} = state;
    if (this.#isBusy()) return;
    if (!isWorkBranch(branch)) return state.notify('warning', 'undo is only available on a `feat/*` work branch');
    if (state.dirty) {
      return state.notify('warning', 'working tree has uncommitted changes; discard or commit them first');
    }
    const last = (await git.commitSubjectsSince(root, 'main')).at(-1);
    if (last === undefined) return state.notify('info', 'no commits ahead of `main` to undo');
    if (await git.isHeadPushed(root, branch)) {
      return state.notify('warning', 'latest commit was already pushed to origin and cannot be undone');
    }
    this.#confirm('Undo last catalog commit', [`reverts \`HEAD~1\` on \`${branch}\`:`, '', `  ${last}`], () =>
      this.#change('reverting last commit', () => undoLastCommit(root, git)),
    );
  }

  // --- Release ------------------------------------------------------------

  /** Reads the batch state without blocking operations. */
  async #refreshRelease(): Promise<void> {
    const {state} = this;
    const {git, github} = this.#services;
    // Answers to an older request are ignored.
    this.#releaseRequest += 1;
    const request = this.#releaseRequest;
    state.releaseLoading = true;
    this.onChange();
    const overview = await releaseOverview(state.root, today(), git, github).catch(error => {
      if (request === this.#releaseRequest) state.notify('error', messageOf(error));
      return undefined;
    });
    if (request !== this.#releaseRequest) return;
    state.releaseLoading = false;
    state.release = overview;
    state.cursors.release = 0;
    if (overview && overview.githubError === undefined) {
      state.openPr = overview.openPrs.find(pr => pr.headRef === overview.branch)?.number;
    }
  }

  async #nextStep(): Promise<void> {
    const {state} = this;
    if (state.releaseLoading) return state.notify('info', 'still reading the release state');
    if (!state.release) return this.#refreshRelease();
    const step = nextStep(state.release);
    switch (step.kind) {
      case 'commit_pending':
        return this.#confirmCommit();
      case 'finalize_branch':
        return this.#previewPr();
      case 'publish_unfinished':
      case 'choose_release':
        return this.#generateRelease();
      case 'release':
        return this.#previewRelease(step.number);
      case 'blocked':
        return state.notify('warning', step.reason);
      case 'nothing':
        return state.notify('info', 'nothing to release yet');
    }
  }

  async #previewPr(): Promise<void> {
    const {root} = this.state;
    const {git, github} = this.#services;
    const plan = await this.#run(
      'preparing pull request preview',
      () => planPr(root, git, github),
      ({branch}) => `PR preview ready for ${branch}`,
    );
    if (!plan) return;
    this.state.open();
    this.#confirm(`Finalize branch \`${plan.branch}\``, prPreview(plan), () =>
      this.#change(`finalizing ${plan.branch}`, async () => {
        const {number, url, updatedExisting} = await executePr(root, plan, git, github, this.#progress);
        this.state.openPr = number;
        return `${updatedExisting ? 'updated' : 'opened'} PR #${number}: ${url}`;
      }),
    );
  }

  /** Finishes an unfinished release, or lets the user choose a PR. */
  async #generateRelease(): Promise<void> {
    const {state} = this;
    const {git, github} = this.#services;
    if (state.dirty) return state.notify('warning', UNCOMMITTED);
    const found = await this.#run(
      'listing open PRs targeting main',
      async () => {
        const plan = await planUnfinishedRelease(state.root, git, github);
        return plan ? {plan, prs: []} : {prs: await github.openPrs(state.root, 'main')};
      },
      ({plan, prs}) =>
        plan ? `release ${calVerText(plan.version)} is unfinished` : `${prs.length} open PR(s) targeting \`main\``,
    );
    if (found?.plan) this.#confirmRelease(found.plan);
    else if (found?.prs.length) state.open({kind: 'prs', prs: found.prs, cursor: 0});
  }

  async #previewRelease(number: number): Promise<void> {
    const {git, github} = this.#services;
    const plan = await this.#run(
      `preparing release for PR #${number}`,
      () => planRelease(this.state.root, number, today(), git, github),
      ({version}) => `release ${calVerText(version)} ready to review`,
    );
    if (plan) this.#confirmRelease(plan);
  }

  #confirmRelease(plan: ReleasePlan): void {
    const {git, github} = this.#services;
    const version = calVerText(plan.version);
    const lines = [
      `PR:      #${plan.pr.number} (\`${plan.pr.headRef}\` by @${plan.pr.author})`,
      `version: ${version}`,
      plan.mergedSha === undefined
        ? `commit:  chore(release): ${version}`
        : 'resume:  PR already merged; publishes the missing tag and release',
      '',
      ...textLines(plan.changelogSection),
    ];
    this.state.open();
    this.#confirm(`Generate Release ${version}`, lines, () =>
      this.#change(`releasing ${version}`, async root => {
        const done = await executeRelease(root, plan, git, github, this.#progress);
        this.state.openPr = undefined;
        return `released ${version} (merged PR #${done.prNumber}) -> ${done.releaseUrl}`;
      }),
    );
  }
}

/** A deferred commit still needs the user, so it reports like an error. */
function settle(outcome: MutationOutcome): string {
  if (outcome.kind === 'deferred') throw new Error(outcomeSummary(outcome));
  return outcomeSummary(outcome);
}

/** A stopped queue is an error only when a mirror failed. */
export function queueSummary({done, failed, remaining}: QueueReport): string {
  if (!failed) {
    return remaining.length === 0
      ? `${done.length} mirrors bumped, one commit each`
      : `queue stopped: ${done.length} bumped, ${remaining.length} left`;
  }
  const list = (title: string, slugs: Slug[]) =>
    slugs.length === 0 ? [] : ['', `${title}:`, ...slugs.map(slug => `  ${slug}`)];
  throw new Error(
    [
      `queue stopped at ${failed.slug}`,
      '',
      failed.problem,
      ...list('already committed', done),
      ...list('not started', remaining),
      '',
      'If the title bar shows `*`, this mirror left files uncommitted: finish them with `Commit catalog change` or discard them before going on.',
    ].join('\n'),
  );
}

function prPreview({branch, title, body, existingPr}: PrPlan): string[] {
  const action = existingPr
    ? `update existing PR #${existingPr.number} (${existingPr.url})`
    : 'push branch & open new PR -> main';
  return [`branch: ${branch}`, `title:  ${title}`, `action: ${action}`, '', ...textLines(body)];
}

/** Everything a finding has to say, for the side pane and the reader. */
export function findingDetail({severity, code, subject, message, hint}: Finding): string[] {
  const lines = [`severity: ${severity}`, `code:     ${code}`, `subject:  ${subject}`, '', ...textLines(message)];
  return hint === undefined ? lines : [...lines, '', `hint: ${hint}`];
}

function themeNames(): string[] {
  let files: string[] = [];
  try {
    files = readdirSync(themesDir()).filter(name => name.endsWith('.toml'));
  } catch {
    // No themes directory: only the built-in ones.
  }
  return ['dark', 'light', ...files.map(name => parsePath(name).name)];
}

/** Sets `theme` in the user's configuration, keeping every other line. */
export function persistTheme(name: string, path = userConfigPath()): void {
  const line = `theme = ${JSON.stringify(name)}`;
  const text = readIfExists(path) ?? '';
  const current = /^[ \t]*theme[ \t]*=.*$/m;
  writeAtomic(path, current.test(text) ? text.replace(current, () => line) : `${line}\n${text}`);
}
