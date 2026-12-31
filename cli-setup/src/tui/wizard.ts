// The guided flow without a terminal: screens on a stack, keys in, lines out.
// Every screen answers to the same keys: arrows move, space selects, enter
// continues and escape goes back.
import {diffOf} from '../app/diff.ts';
import {missingTools} from '../app/environment.ts';
import {isConfigured, openQuestions, planSetup, relevantCategories, selectedOf, type Setup} from '../app/setup.ts';
import {dropMissing, planUpdate, type Update} from '../app/update.ts';
import {type Definition, type HooksCatalog, keyOf, type Level, LEVELS} from '../domain/catalog.ts';
import {messageOf} from '../domain/errors.ts';
import {changeLevel, type Choice, describe, fitted, isAdjusted, labelOf, mainStage, nameOf, needOf, type Project, recommendationOf} from '../domain/project.ts';
import {
  argsOf,
  coverageStack,
  hasUnapprovedStage,
  joinArgs,
  resetHook,
  setArgs,
  setCoverage,
  setExclude,
  setStage,
  setToolVersion,
  splitArgs,
  stageOptions,
  toolOf,
} from '../domain/settings.ts';

/** One row of a screen. `accent` is the only color; meaning is always in the text. */
export interface Line {
  text: string;
  accent?: boolean;
  dim?: boolean;
  bold?: boolean;
  /** A sentence: continues on the next row instead of being cut. */
  wrap?: boolean;
}

export interface View {
  title: string;
  /** Right side of the title. */
  status: string;
  /** Lines that stay in place above the list. */
  head: Line[];
  body: Line[];
  /** The line of `body` that must be visible. */
  focus: number;
  keys: string;
}

export interface Release {
  rev: string;
  catalog: HooksCatalog;
}

type Screen =
  | {kind: 'level'; cursor: number; project?: Project}
  | {kind: 'projects'; cursor: number}
  | {kind: 'hooks'; cursor: number; project: Project; search?: string; typing?: boolean; category?: string}
  | {kind: 'settings'; cursor: number; project: Project; choice: Choice; input?: string}
  | {kind: 'missing'; cursor: number; update: Update}
  | {kind: 'review'; cursor: number; lines: Line[]; empty: boolean};

const LEVEL_TEXT: Record<Level, string> = {
  light: 'Hygiene, secrets and formatting',
  default: 'Light + linting, commit messages, and tests on push',
  strict: 'Default + types, minimum coverage, vulnerable dependencies',
};

const STAGE_TEXT: Record<string, string> = {'pre-commit': 'Before commit', 'commit-msg': 'Commit message', 'pre-push': 'Before push', manual: 'Only when called'};
const stageText = (stage: string) => STAGE_TEXT[stage] ?? stage;

/** A row of the hooks screen. */
type Row = {kind: 'choice'; choice: Choice} | {kind: 'other'; definition: Definition} | {kind: 'category'; name: string; text: string};

/** A row of the settings screen. */
interface Setting {
  label: string;
  value: string;
  /** Applies at once, for the ones without text to type. */
  pick?: () => void;
  /** What the input starts from, and what to do with it. */
  edit?: {from: string; save: (text: string) => void};
}

export class Wizard {
  setup: Setup;
  /** `write` when the user confirmed the review. */
  outcome?: 'write' | 'cancel';
  /** The newer release to offer. */
  offer?: Release;
  /** Cells available for a line, kept current by whoever draws. */
  width = 76;
  /** Something to tell on the current screen. */
  notice = '';
  onChange = () => {};
  /** What an accepted update kept, for the review. */
  #notes: string[] = [];
  readonly #screens: Screen[];

  constructor(setup: Setup, offer?: Release) {
    this.setup = setup;
    this.offer = offer;
    this.notice = setup.warnings.join('; ');
    this.#screens = setup.configured ? [this.#main()] : [{kind: 'level', cursor: LEVELS.indexOf('default')}];
  }

  get #screen(): Screen {
    return this.#screens[this.#screens.length - 1];
  }

  get #several(): boolean {
    return this.setup.projects.length > 1;
  }

  /** The hooks, or the index of projects when there are several. */
  #main(): Screen {
    return this.#several ? {kind: 'projects', cursor: 0} : {kind: 'hooks', cursor: 0, project: this.setup.projects[0]};
  }

  // -------------------------------------------------------------------- keys

  /** `key` is a name such as `up` or `enter`, or the text that was typed. */
  async press(key: string): Promise<void> {
    const screen = this.#screen;
    this.notice = '';
    try {
      if (key === 'ctrl-c') this.outcome = 'cancel';
      else if (screen.kind === 'settings' && screen.input !== undefined) this.#type(screen, key);
      else if (screen.kind === 'hooks' && screen.typing && this.#search(screen, key)) return;
      else if (key === 'up' || key === 'down' || key === 'pageup' || key === 'pagedown') this.#move(key);
      else if (key === 'escape') this.#back();
      else await this.#act(screen, key);
    } catch (error) {
      this.notice = messageOf(error);
    } finally {
      this.onChange();
    }
  }

  #move(key: string): void {
    const step = {up: -1, down: 1, pageup: -10, pagedown: 10}[key] ?? 0;
    this.#screen.cursor = Math.max(0, Math.min(this.#size(this.#screen) - 1, this.#screen.cursor + step));
  }

  #size(screen: Screen): number {
    switch (screen.kind) {
      case 'level':
        return LEVELS.length;
      case 'projects':
        return this.setup.projects.length;
      case 'hooks':
        return this.#rows(screen).length;
      case 'settings':
        return this.#settings(screen).length;
      case 'missing':
        return 1;
      case 'review':
        return this.#reviewLines(screen).length;
    }
  }

  #back(): void {
    const screen = this.#screen;
    if (screen.kind === 'hooks' && (screen.search !== undefined || screen.category !== undefined)) {
      Object.assign(screen, {search: undefined, category: undefined, typing: false, cursor: 0});
    } else if (this.#screens.length > 1) this.#screens.pop();
    else this.outcome = 'cancel';
  }

  async #act(screen: Screen, key: string): Promise<void> {
    switch (screen.kind) {
      case 'level':
        if (key === 'enter') this.#chooseLevel(screen);
        return;
      case 'projects': {
        const project = this.setup.projects[screen.cursor];
        if (key === ' ') this.#toggleProject(project);
        else if (key === 'e') {
          if (project.included) this.#screens.push({kind: 'hooks', cursor: 0, project});
          else this.notice = 'include the project first, with space';
        } else if (key === 'l') this.#screens.push({kind: 'level', cursor: this.#levelIndex()});
        else if (key === 'u') this.#update();
        else if (key === 'enter') await this.#review();
        return;
      }
      case 'hooks': {
        const row = this.#rows(screen)[screen.cursor];
        if (key === ' ' && row) this.#select(screen, row);
        else if (key === 'e' && row?.kind === 'choice') {
          if (row.choice.selected) this.#screens.push({kind: 'settings', cursor: 0, project: screen.project, choice: row.choice});
          else this.notice = 'select the hook first, with space';
        } else if (key === '/') Object.assign(screen, {search: '', typing: true, cursor: 0});
        else if (key === 'l') this.#screens.push({kind: 'level', cursor: this.#levelIndex(screen.project), project: screen.project});
        else if (key === 'u') this.#update();
        else if (key === 'enter') {
          if (row?.kind === 'category') this.#select(screen, row);
          else if (this.#several) this.#screens.pop();
          else await this.#review();
        }
        return;
      }
      case 'settings': {
        const setting = this.#settings(screen)[screen.cursor];
        if (key === ' ') {
          if (setting?.pick) setting.pick();
          else if (setting?.edit) screen.input = setting.edit.from;
        } else if (key === 'enter') this.#back();
        return;
      }
      case 'missing':
        if (key === 'enter') {
          dropMissing(screen.update);
          this.#moveTo(screen.update);
        }
        return;
      case 'review':
        if (key === 'enter') this.outcome = screen.empty ? 'cancel' : 'write';
    }
  }

  /** Typing a filter; space still selects. Returns whether the key was used. */
  #search(screen: Screen & {kind: 'hooks'}, key: string): boolean {
    const text = screen.search ?? '';
    if (key === 'enter') screen.typing = false;
    else if (key === 'backspace') Object.assign(screen, {search: text.slice(0, -1), cursor: 0});
    else if (!NAMED_KEYS.has(key) && key !== ' ') Object.assign(screen, {search: text + key, cursor: 0});
    else return false;
    return true;
  }

  #type(screen: Screen & {kind: 'settings'}, key: string): void {
    const text = screen.input ?? '';
    if (key === 'escape') screen.input = undefined;
    else if (key === 'backspace') screen.input = [...text].slice(0, -1).join('');
    else if (key === 'enter') {
      // An invalid value throws before the input closes, so it can be corrected.
      this.#settings(screen)[screen.cursor].edit?.save(text);
      screen.input = undefined;
    } else if (!NAMED_KEYS.has(key)) screen.input = text + key;
  }

  // ----------------------------------------------------------------- actions

  #levelIndex(project = this.setup.projects.find(item => item.included && item.profiles.size > 0)): number {
    return LEVELS.indexOf(project?.level ?? 'default');
  }

  #chooseLevel({cursor, project}: Screen & {kind: 'level'}): void {
    const projects = project ? [project] : this.setup.projects;
    for (const item of projects) if (item.included || !this.setup.configured) changeLevel(item, LEVELS[cursor]);
    if (this.#screens.length > 1) this.#screens.pop();
    else this.#screens.push(this.#main());
  }

  #toggleProject(project: Project): void {
    if (project.dir === '') this.notice = 'the root always has a configuration: Git hooks are installed from it';
    else if (isConfigured(this.setup, project)) this.notice = 'already configured: press e to change its hooks';
    else project.included = !project.included;
  }

  #select(screen: Screen & {kind: 'hooks'}, row: Row): void {
    if (row.kind === 'category') Object.assign(screen, {category: row.name, cursor: 0});
    else if (row.kind === 'choice') row.choice.selected = !row.choice.selected;
    else screen.project.choices.push({source: 'catalog', hook: fitted(screen.project, {id: row.definition.id}), selected: true});
  }

  #update(): void {
    if (!this.offer) return;
    const update = planUpdate(this.setup, this.offer.rev, this.offer.catalog);
    if (update.missing.length > 0) this.#screens.push({kind: 'missing', cursor: 0, update});
    else this.#moveTo(update);
  }

  #moveTo(update: Update): void {
    this.setup = update.setup;
    this.offer = undefined;
    this.#screens.splice(0, this.#screens.length, this.#main());
    this.#notes = update.notes;
    this.notice = `now at ${update.rev}, not written yet${update.notes.length > 0 ? '; the review lists what was kept as you had it' : ''}`;
  }

  async #review(): Promise<void> {
    const {changes, notes, setup} = planSetup(this.setup);
    const lines: Line[] = [];
    const list = (title: string, items: string[]) => {
      if (items.length > 0) lines.push({text: title, bold: true}, ...items.map(text => ({text: `  - ${text}`, wrap: true})), {text: ''});
    };
    if (notes.length > 0) {
      lines.push({text: 'About the build', bold: true});
      for (const [first, ...snippet] of notes.map(note => note.split('\n'))) {
        lines.push({text: `  - ${first}`, wrap: true}, ...snippet.map(text => ({text: `      ${text}`})));
      }
      lines.push({text: ''});
    }
    if (changes.length > 0) {
      list('Notes about the update', this.#notes);
      list('Missing on this machine', await missingTools(setup));
      list('To settle with the owner of the repository', openQuestions(this.setup));
    } else lines.push({text: 'Nothing to change.'});
    for (const change of changes) {
      lines.push({text: `${change.before === undefined ? 'New file' : change.after === undefined ? 'Delete' : 'Change'}: ${change.path}`, bold: true});
      for (const {marker, text} of diffOf(change)) lines.push({text: `  ${marker === '@' ? ' ' : marker} ${text}`, dim: marker === ' ' || marker === '@'});
      lines.push({text: ''});
    }
    this.#screens.push({kind: 'review', cursor: 0, lines, empty: changes.length === 0});
  }

  #reviewLines({lines}: Screen & {kind: 'review'}): Line[] {
    return lines.flatMap(line => (line.wrap ? wrap(line.text, this.width - 4).map((text, i) => ({...line, text: i === 0 ? text : `    ${text}`})) : [line]));
  }

  // -------------------------------------------------------------------- rows

  #rows({project, search, category}: Screen & {kind: 'hooks'}): Row[] {
    const {catalog, choices} = project;
    if (search === undefined && category === undefined) {
      const groups = Map.groupBy(choices, choice => stageOrder(mainStage(project, choice.hook)));
      const rows: Row[] = [...groups].sort(([a], [b]) => a - b).flatMap(([, items]) => items.map(choice => ({kind: 'choice', choice}) as const));
      if (project.dir !== '') return rows;
      const others = relevantCategories(this.setup).map(({name, hooks, file}): Row => ({kind: 'category', name, text: `${hooks.length} ${hooks.length === 1 ? 'hook' : 'hooks'}, ${file}`}));
      return [...rows, ...others];
    }
    const words = (search ?? '').toLowerCase();
    const fits = (id: string, text: string, group: string | undefined) =>
      (category === undefined || group === category) && `${id} ${text} ${group ?? ''}`.toLowerCase().includes(words);
    const listed = choices.filter(({hook}) => fits(keyOf(hook), describe(project, hook), catalog.hooks.get(hook.id)?.category));
    const known = new Set(choices.map(({hook}) => keyOf(hook)));
    const rest = [...catalog.hooks.values()].filter(({id, description, category: group}) => !known.has(id) && fits(id, description, group));
    const rows: Row[] = [...listed.map(choice => ({kind: 'choice', choice}) as const), ...rest.map(definition => ({kind: 'other', definition}) as const)];
    const nameOfRow = (row: Row) => (row.kind === 'choice' ? keyOf(row.choice.hook) : row.kind === 'other' ? row.definition.id : '');
    // Names that match come before texts that do; a selection must not move rows.
    return rows.sort((a, b) => Number(nameOfRow(b).includes(words)) - Number(nameOfRow(a).includes(words)) || nameOfRow(a).localeCompare(nameOfRow(b)));
  }

  #settings({project, choice}: {project: Project; choice: Choice}): Setting[] {
    const {hook} = choice;
    const settings: Setting[] = [];
    const stage = mainStage(project, hook);
    const stages = stageOptions(project, hook);
    if (stages.length === 1) settings.push({label: 'Runs', value: `${stageText(stage)} (fixed)`});
    else {
      for (const option of stages) {
        settings.push({
          label: 'Runs',
          value: `(${option === stage ? 'x' : ' '}) ${stageText(option)}${option === stages[0] ? ', suggested' : ''}`,
          pick: () => setStage(project, choice, option),
        });
      }
    }
    const stack = coverageStack(project, hook);
    if (stack?.minimum !== undefined) {
      settings.push({label: 'Minimum coverage', value: `${stack.minimum}%, for every ${stack.name} hook here`, edit: {from: `${stack.minimum}`, save: text => setCoverage(project, choice, text)}});
    }
    if (stack?.file) settings.push({label: 'Total coverage', value: `kept in the project: change it in ${stack.file}`});
    const tool = toolOf(project, choice);
    if (tool) {
      const isFixed = hook.additional_dependencies !== undefined;
      settings.push({
        label: 'Tool version',
        value: `${tool.name} ${tool.version}${isFixed ? ', fixed: no longer follows the catalog' : ''}`,
        edit: {
          from: tool.version,
          save: text => {
            const names = setToolVersion(project, choice, text);
            if (choice.hook.additional_dependencies) this.notice = `${names.join(', ')}: no longer following the catalog`;
          },
        },
      });
    }
    settings.push({label: 'Arguments', value: joinArgs(argsOf(project, hook)) || '(none)', edit: {from: joinArgs(argsOf(project, hook)), save: text => setArgs(choice, splitArgs(text))}});
    settings.push({label: 'Ignored files', value: hook.exclude ?? '(none)', edit: {from: hook.exclude ?? '', save: text => setExclude(choice, text)}});
    if (isAdjusted(project, hook)) settings.push({label: 'Restore', value: 'what the catalog suggests', pick: () => resetHook(project, choice)});
    return settings;
  }

  // -------------------------------------------------------------------- view

  view(): View {
    const screen = this.#screen;
    const pointer = (index: number) => (index === screen.cursor ? '> ' : '  ');
    const at = (index: number, text: string, more: Partial<Line> = {}): Line => ({text: pointer(index) + text, accent: index === screen.cursor, ...more});
    const included = this.setup.projects.filter(project => project.included);
    const view: View = {title: 'git-hooks', status: '', head: [], body: [], focus: 0, keys: ''};
    const offer = this.offer ? [{text: `${this.offer.rev} is available: press u to update`}] : [];

    switch (screen.kind) {
      case 'level': {
        view.head = [{text: screen.project?.dir ? `How strict should ${screen.project.dir} be?` : 'How strict should the hooks be?'}, {text: ''}];
        view.body = LEVELS.map((level, i) => at(i, `${level.padEnd(9)} ${LEVEL_TEXT[level]}${level === 'default' ? ' (suggested)' : ''}`));
        view.focus = screen.cursor;
        view.keys = this.#screens.length > 1 ? 'up/down move   enter choose   esc back' : 'up/down move   enter continue   esc quit';
        break;
      }
      case 'projects': {
        view.status = `${this.setup.projects.length} projects`;
        view.head = offer;
        const width = Math.min(32, Math.max(...this.setup.projects.map(project => nameOf(project).length)));
        view.body = this.setup.projects.map((project, i) => {
          const stacks = [...project.profiles.keys()].filter(name => name !== 'base').join(', ');
          const count = selectedOf(project).length;
          const parent = project.coveredBy;
          const state = project.included ? `${count} ${count === 1 ? 'hook' : 'hooks'}` : parent === undefined ? 'not configured' : `covered by ${parent || 'the root'}`;
          const why = [...project.profiles.values()].find(Boolean);
          return at(i, `[${project.included ? 'x' : ' '}] ${nameOf(project).padEnd(width)}  ${stacks.padEnd(12)}  ${state}${why ? `  (${why})` : ''}`);
        });
        view.focus = screen.cursor;
        view.keys = `space include   e hooks   l level${this.offer ? '   u update' : ''}   enter review   esc ${this.#screens.length > 1 ? 'back' : 'quit'}`;
        break;
      }
      case 'hooks':
        this.#viewHooks(view, screen, at);
        if (screen.search === undefined && screen.category === undefined) view.head = [...offer, ...view.head];
        break;
      case 'settings': {
        view.title = `git-hooks: ${labelOf(screen.project, screen.choice)}`;
        view.status = isAdjusted(screen.project, screen.choice.hook) ? 'adjusted' : 'as suggested';
        view.head = [{text: describe(screen.project, screen.choice.hook), dim: true}, {text: ''}];
        if (hasUnapprovedStage(screen.project, screen.choice.hook)) {
          view.head.unshift({text: `Warning: ${mainStage(screen.project, screen.choice.hook)} is not approved for this hook, which may pass there without checking anything`});
        }
        view.body = this.#settings(screen).map(({label, value}, i, all) => {
          const isTyping = screen.input !== undefined && i === screen.cursor;
          return at(i, `${(all[i - 1]?.label === label ? '' : label).padEnd(17)} ${isTyping ? `${screen.input}_` : value}`);
        });
        view.focus = screen.cursor;
        view.keys = screen.input === undefined ? 'space change   enter done   esc back' : 'type the value   enter save   esc cancel';
        break;
      }
      case 'missing':
        view.head = [{text: `${screen.update.rev} no longer has these hooks:`}, {text: ''}];
        view.body = screen.update.missing.map(({project, choice}) => ({text: `  - ${labelOf(project, choice)}`}));
        view.keys = 'enter remove them and update   esc cancel the update';
        break;
      case 'review':
        view.title = 'git-hooks: review';
        view.status = `${included.flatMap(selectedOf).length} hooks`;
        view.body = this.#reviewLines(screen).map((line, i) => ({...line, accent: i === screen.cursor && !screen.empty}));
        view.focus = screen.cursor;
        view.keys = screen.empty ? 'enter close   esc back' : 'up/down scroll   enter write   esc back';
    }
    return view;
  }

  #viewHooks(view: View, screen: Screen & {kind: 'hooks'}, at: (index: number, text: string, more?: Partial<Line>) => Line): void {
    const {project, search, category, typing} = screen;
    const rows = this.#rows(screen);
    view.title = project.dir ? `git-hooks: ${project.dir}` : 'git-hooks';
    view.status = `${selectedOf(project).length} selected`;
    const filtered = search !== undefined || category !== undefined;
    if (search !== undefined) view.head = [{text: `Search: ${search}${typing ? '_' : ''}`}, {text: ''}];
    else if (category !== undefined) view.head = [{text: `Hooks for ${category}`}, {text: ''}];

    const names = rows.map(row => (row.kind === 'choice' ? keyOf(row.choice.hook) : row.kind === 'other' ? row.definition.id : row.name));
    const width = Math.min(28, Math.max(0, ...names.map(name => name.length)));
    let group = '';
    rows.forEach((row, i) => {
      const heading = filtered ? '' : row.kind === 'choice' ? stageText(mainStage(project, row.choice.hook)) : 'Also for this project';
      if (heading !== group) {
        view.body.push(...(view.body.length > 0 ? [{text: ''}] : []), {text: heading, bold: true});
        group = heading;
      }
      if (i === screen.cursor) view.focus = view.body.length;
      const name = names[i].padEnd(width);
      if (row.kind === 'category') view.body.push(at(i, `    ${name}  ${row.text}`));
      else if (row.kind === 'other') view.body.push(at(i, `[ ] ${name}  ${row.definition.description}`));
      else {
        const {selected, hook} = row.choice;
        // Before the text, so that a narrow terminal never cuts it.
        const note = this.#noteOf(project, row.choice);
        view.body.push(at(i, `[${selected ? 'x' : ' '}] ${name}  ${note ? `(${note}) ` : ''}${describe(project, hook)}`));
      }
    });
    if (rows.length === 0) view.body.push({text: '  No hook matches.'});
    // The heading of the first group comes along when the cursor is on top.
    if (screen.cursor === 0) view.focus = 0;
    const next = this.#several ? 'enter projects' : 'enter review';
    view.keys = typing
      ? 'type to search   space select   enter done   esc clear'
      : `space select   e adjust   / search${filtered ? '' : '   l level'}${this.offer && !filtered ? '   u update' : ''}   ${next}   esc ${filtered || this.#screens.length > 1 ? 'back' : 'quit'}`;
  }

  #noteOf(project: Project, {selected, hook, reason, isNew}: Choice): string {
    if (selected) {
      const need = needOf(project, hook);
      return hasUnapprovedStage(project, hook) ? 'stage not approved' : isAdjusted(project, hook) ? 'adjusted' : need ? `adds ${need.setup.tool}` : '';
    }
    const level = recommendationOf(project, keyOf(hook))?.level;
    if (isNew) return `new, ${level}`;
    return reason ?? (level && LEVELS.indexOf(level) > LEVELS.indexOf(project.level) ? level : '');
  }
}

/** What `press` takes besides typed text. */
const NAMED_KEYS = new Set(['up', 'down', 'pageup', 'pagedown', 'enter', 'escape', 'backspace', 'ctrl-c']);

/** Breaks a text into rows, at spaces unless told otherwise. */
export function wrap(text: string, width: number, at = /(?<=\S\s+)(?=\S)/): string[] {
  const rows = [''];
  for (const word of text.split(at)) {
    if (rows[rows.length - 1] !== '' && rows[rows.length - 1].length + word.trimEnd().length > width) rows.push('');
    rows[rows.length - 1] += word;
  }
  return rows.map(row => row.trimEnd());
}

const ORDER = ['pre-commit', 'commit-msg', 'pre-push'];
const stageOrder = (stage: string) => (ORDER.includes(stage) ? ORDER.indexOf(stage) : ORDER.length);
