// The key bindings. One registry, used by the key handler, the footer, the help
// overlay and the palette, so a key can never be documented differently from
// what it does.

/** Every action: its key as shown to the user (empty when palette-only) and label. */
const ACTIONS = {
  quit: ['ctrl-q', 'quit'],
  back: ['esc', 'back'],
  help: ['f1', 'help'],
  palette: ['ctrl-p', 'palette'],
  tab_mirrors: ['alt-1', 'mirrors tab'],
  tab_hooks: ['alt-2', 'hooks tab'],
  tab_doctor: ['alt-3', 'doctor tab'],
  tab_release: ['alt-4', 'release tab'],
  next_tab: ['tab', 'next tab'],
  previous_tab: ['shift-tab', 'previous tab'],
  down: ['↓', 'cursor down'],
  up: ['↑', 'cursor up'],
  home: ['home', 'cursor to top'],
  end: ['end', 'cursor to end'],
  page_down: ['pgdn', 'page down'],
  page_up: ['pgup', 'page up'],
  toggle: ['space', 'toggle'],
  open: ['enter', 'details'],
  check_selected: ['ctrl-f', 'check selected'],
  check_all: ['ctrl-r', 'check all'],
  bump: ['ctrl-b', 'bump'],
  bump_queue: ['ctrl-a', 'bump queue'],
  diff: ['ctrl-d', 'diff'],
  sync: ['ctrl-s', 'sync'],
  add_mirror: ['ctrl-n', 'install'],
  remove_mirror: ['ctrl-x', 'uninstall mirror'],
  edit_mirror: ['enter', 'edit'],
  edit_manifest: ['ctrl-e', 'edit yaml'],
  build: ['ctrl-g', 'build'],
  theme: ['ctrl-t', 'theme'],
  open_upstream: ['ctrl-o', 'open url'],
  copy: ['ctrl-y', 'copy'],
  doctor_fix: ['ctrl-f', 'apply fix'],
  collapse: ['←', 'fold group'],
  expand: ['→', 'unfold group'],
  doctor_run: ['ctrl-r', 'run checks'],
  next_step: ['enter', 'next release step'],
  release_refresh: ['ctrl-r', 'refresh'],
  commit_change: ['', 'Commit catalog change'],
  undo_commit: ['', 'Undo last catalog commit'],
  finalize_branch: ['', 'Finalize branch'],
  generate_release: ['', 'Generate Release'],
} as const;

export type Action = keyof typeof ACTIONS;

export const keyOf = (action: Action): string => ACTIONS[action][0];
export const labelOf = (action: Action): string => ACTIONS[action][1];

export const TABS = ['mirrors', 'hooks', 'doctor', 'release'] as const;
export type Tab = (typeof TABS)[number];

/** Where a binding is live: always, on one tab, or inside overlays. */
export type Context = Tab | 'global' | 'workflow' | 'overlay';

const MOVES: Action[] = ['down', 'up', 'home', 'end', 'page_down', 'page_up'];

/** The bindings of each context, in display order. */
export const BINDINGS: Record<Context, Action[]> = {
  global: [
    'next_tab',
    'previous_tab',
    'tab_mirrors',
    'tab_hooks',
    'tab_doctor',
    'tab_release',
    'build',
    'help',
    'palette',
    'theme',
    'quit',
  ],
  overlay: ['back', ...MOVES, 'toggle', 'open'],
  mirrors: [
    ...MOVES,
    'toggle',
    'bump',
    'bump_queue',
    'edit_mirror',
    'add_mirror',
    'remove_mirror',
    'check_all',
    'check_selected',
    'diff',
    'sync',
    'edit_manifest',
    'open_upstream',
    'copy',
  ],
  hooks: [...MOVES, 'collapse', 'expand', 'toggle', 'copy'],
  doctor: [...MOVES, 'doctor_run', 'open', 'doctor_fix'],
  release: [...MOVES, 'next_step', 'release_refresh'],
  workflow: ['commit_change', 'undo_commit', 'finalize_branch', 'generate_release'],
};

/** Obvious navigation and secondary keys, kept out of the one-line footer. */
const NOT_IN_FOOTER = new Set<Action>([
  ...MOVES,
  'collapse',
  'expand',
  'check_selected',
  'remove_mirror',
  'edit_manifest',
  'open_upstream',
]);

export function footerActions(context: Context): Action[] {
  return BINDINGS[context].filter(action => !NOT_IN_FOOTER.has(action));
}

/** The action `key` triggers in `context`. */
export function actionFor(context: Context, key: string): Action | undefined {
  return BINDINGS[context].find(action => keyOf(action) === key);
}

/** The palette: every action whose key or label contains `query`. */
export function paletteActions(query: string): Action[] {
  const actions = Object.keys(ACTIONS) as Action[];
  return actions.filter(action => ACTIONS[action].join(' ').toLowerCase().includes(query.toLowerCase()));
}
