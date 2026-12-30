import {EventEmitter} from 'node:events';
import {stripVTControlCharacters} from 'node:util';
import {render, renderToString, type Key} from 'ink';
import {beforeEach, describe, expect, test} from 'vitest';
import {rebuildOutputs} from '../src/app/add_remove.ts';
import type {Decision} from '../src/domain/check.ts';
import {isWorkBranch} from '../src/domain/release.ts';
import {editedSettings, editOverlay, editPress, type Press} from '../src/tui/dialogs.ts';
import {BINDINGS, footerActions, keyOf, paletteActions} from '../src/tui/keys.ts';
import {wrap} from '../src/tui/pane.tsx';
import {Interface, pressOf} from '../src/tui/run.tsx';
import {persistTheme, queueSummary, Session} from '../src/tui/session.ts';
import {type Overlay, State} from '../src/tui/state.ts';
import {Frame} from '../src/tui/views.tsx';
import {plainTheme} from '../src/theme.ts';
import {
  archiveUrlOf,
  CHECK_HOOK,
  CONFIG,
  catalogFixture,
  FakeGit,
  FakeGitHub,
  MIT,
  mirrorFiles,
  pullRequest,
  readIn,
  serving,
  tempDir,
  writeTree,
} from './support.ts';

const outdated = (target: string): Decision => ({decision: 'update_available', target, commit: null, date: null});

/** A state over a small catalog written from path to text. */
function stateOf(files: Record<string, string>): State {
  const root = tempDir();
  writeTree(root, {'config/catalog.yaml': CONFIG, ...files});
  const state = new State(root, plainTheme());
  state.reload();
  return state;
}

const mirrorOf = (slug: string, category: string, extra = '') =>
  `  ${slug}:\n    category: ${category}\n    ref: v1.0.0\n${extra}`;
const lock = {reference: 'v1.0.0', commit: '1'.repeat(40)};

describe('state', () => {
  const two = () => stateOf({'config/mirrors.yaml': `mirrors:\n${mirrorOf('org/beta', 'rust')}${mirrorOf('org/alpha', 'python')}`});

  test('the filter narrows the list and the cursor stays in range', () => {
    const state = two();
    expect(state.mirrorRows().map(row => row.mirror.slug)).toEqual(['org/alpha', 'org/beta']);
    for (const by of ['down', 'down', 'down'] as const) state.move(by);
    expect(state.cursors.mirrors).toBe(1);
    state.setFilter('ALPHA');
    expect([state.mirrorRows().length, state.cursors.mirrors]).toEqual([1, 0]);
    state.setFilter('nothing');
    state.move('end');
    expect(state.cursors.mirrors).toBe(0);
  });

  test('outdated mirrors come first and the cursor follows its mirror', () => {
    const state = two();
    state.recordChecks([{slug: 'org/beta', kind: 'tag', status: outdated('v2.1.0'), latest_release: null}]);
    expect(state.mirrorRows()[0].mirror.slug).toBe('org/beta');
    expect(state.selectedMirror()?.slug).toBe('org/alpha');
    expect(state.age(state.now() - 10)).toBe('just now');
    expect(state.age(state.now() - 7200)).toBe('2h ago');
  });

  const hooks = () => {
    const state = stateOf({
      'config/mirrors.yaml': `disabled_hooks: [orig-b]\nmirrors:\n${mirrorOf('zeta/rs', 'rust')}${mirrorOf('acme/py', 'python', '    pins:\n      hook-a: a==1.0.0\n    disabled_hooks: [hook-a]\n')}`,
      ...mirrorFiles('pre_commit_hooks/rust/zeta/rs', '- id: hook-r\n  language: python\n', lock),
      ...mirrorFiles('pre_commit_hooks/python/acme/py', '- id: hook-a\n  language: python\n', lock),
      'pre_commit_hooks/python/originals/.pre-commit-hooks.yaml': '- id: orig-a\n- id: orig-b\n',
    });
    state.tab = 'hooks';
    return state;
  };
  const labels = (state: State) => state.hooksTree().map(row => (row.kind === 'group' ? row.label : row.hook.id));

  test('the hooks tree groups by category, then source, disabled hooks included', () => {
    const state = hooks();
    expect(labels(state)).toEqual([
      'python',
      'acme/py',
      'hook-a',
      'originals',
      'orig-a',
      'orig-b',
      'rust',
      'zeta/rs',
      'hook-r',
    ]);
    expect(state.exported?.hooks.flat()).toHaveLength(2);
    expect(state.hooksToggle()).toEqual({
      targets: [{slug: 'acme/py', hook: 'hook-a'}, {hook: 'orig-a'}, {hook: 'orig-b'}],
      enabled: false,
    });
    state.cursors.hooks = 1;
    expect(state.hooksToggle()).toEqual({targets: [{slug: 'acme/py', hook: 'hook-a'}], enabled: true});
    state.cursors.hooks = 5;
    expect(state.hooksToggle()).toEqual({targets: [{hook: 'orig-b'}], enabled: true});
  });

  test('folding jumps outwards, unfolding steps inwards, and the cursor reaches every row', () => {
    const state = hooks();
    state.move('end');
    state.reload();
    expect(state.cursors.hooks).toBe(8);
    const collapse = () => {
      state.collapse();
      return [state.cursors.hooks, state.hooksTree().length];
    };
    expect(collapse()).toEqual([7, 9]);
    expect(collapse()).toEqual([7, 8]);
    expect(collapse()).toEqual([6, 8]);
    expect(collapse()).toEqual([6, 7]);
    state.foldCategories();
    expect(labels(state)).toEqual(['python', 'rust']);
    state.setFilter('orig');
    expect(labels(state)).toEqual(['python', 'originals', 'orig-a', 'orig-b']);
    state.setFilter('');
    state.move('home');
    state.expand();
    expect(state.hooksTree()).toHaveLength(7);
    state.expand();
    expect(state.cursors.hooks).toBe(1);
  });

  test('a long error opens in full, anything else stays in the title bar', () => {
    const state = two();
    state.notify('error', 'short');
    state.notify('success', 'done\ncommitted');
    expect(state.overlay).toBeUndefined();
    expect(state.notice?.text).toBe('done…');
    state.notify('error', 'verify failed\nthe actual cause');
    expect(state.overlay).toMatchObject({kind: 'reader', lines: ['verify failed', 'the actual cause']});
  });
});

describe('keys', () => {
  test('no key means two things in one place', () => {
    for (const context of ['mirrors', 'hooks', 'doctor', 'release', 'overlay'] as const) {
      const keys = [...BINDINGS[context], ...BINDINGS.global].map(keyOf);
      expect(new Set(keys).size, context).toBe(keys.length);
    }
  });

  test('workflow actions are palette-only', () => {
    expect(BINDINGS.workflow.map(keyOf)).toEqual(['', '', '', '']);
    expect(paletteActions('')).toEqual(expect.arrayContaining(BINDINGS.workflow));
    expect(paletteActions('undo last')).toEqual(['undo_commit']);
    expect(footerActions('doctor')).toEqual(['doctor_run', 'open', 'doctor_fix']);
  });

  test('terminal input gets the names of the registry', () => {
    const key = (input: string, flags: Partial<Key> = {}) => pressOf(input, flags as Key);
    expect(key('b', {ctrl: true})).toEqual({key: 'ctrl-b'});
    expect(key('1', {meta: true})).toEqual({key: 'alt-1'});
    expect(key('', {tab: true, shift: true})).toEqual({key: 'shift-tab'});
    expect(key(' ')).toEqual({key: 'space', text: ' '});
    expect(key('v1.0\nrm')).toEqual({key: 'v1.0', text: 'v1.0'});
    expect(key('')).toBeUndefined();
  });
});

describe('the mirror editor', () => {
  const PINS = '    pins:\n      a: tool==1\n      b: [x==1, y==2]\n    license: MIT\n';
  const mirror = () => stateOf({'config/mirrors.yaml': `mirrors:\n${mirrorOf('org/tool', 'python', PINS)}`}).catalog!.mirrors[0];
  const presses = (edit: ReturnType<typeof editOverlay>, ...keys: (string | Press)[]) => {
    for (const key of keys) editPress(edit, typeof key === 'string' ? {key} : key);
  };
  const type = (text: string): Press => ({key: text, text});

  test('an untouched editor changes nothing, pin lists included', () => {
    expect(editedSettings(editOverlay(mirror()), mirror())).toEqual({});
  });

  test('fields, pins and the scratch row become settings', () => {
    const edit = editOverlay(mirror());
    presses(edit, 'backspace', type('1'), 'tab', 'backspace', 'backspace', 'backspace', 'tab', 'ctrl-d');
    presses(edit, '↓', type('c: z==3'), 'ctrl-n', '↓', type('d: w==4'));
    expect(edit.hooks).toEqual(['b', 'c']);
    expect(editedSettings(edit, mirror())).toEqual({
      reference: 'v1.0.1',
      license: null,
      pins: new Map<string, string | string[]>([['b', ['x==1', 'y==2']], ['c', 'z==3'], ['d', 'w==4']]),
    });
  });

  test('what cannot be read is refused', () => {
    const edit = editOverlay(mirror());
    edit.fields[4] = 'no colon';
    expect(() => editedSettings(edit, mirror())).toThrow('expected `hook: requirement`');
    edit.fields[0] = ' ';
    expect(() => editedSettings(edit, mirror())).toThrow('cannot be empty');
  });
});

describe('a session', () => {
  let root: string;
  let git: FakeGit;
  let github: FakeGitHub;
  let session: Session;
  const press = async (...keys: string[]) => {
    for (const key of keys) await session.press({key, text: key === 'space' ? ' ' : /^.$/.test(key) ? key : undefined});
  };
  const type = async (text: string) => session.press({key: text, text});
  const top = () => session.state.overlay;
  const topAs = <K extends Overlay['kind']>(kind: K) => {
    expect(top()?.kind).toBe(kind);
    return top() as Extract<Overlay, {kind: K}>;
  };
  const screen = (columns = 120, rows = 38) =>
    stripVTControlCharacters(renderToString(<Frame state={session.state} size={{columns, rows}} />, {columns}));

  beforeEach(async () => {
    root = tempDir();
    process.env.XDG_CACHE_HOME = tempDir();
    process.env.XDG_CONFIG_HOME = tempDir();
    catalogFixture(root);
    writeTree(root, {
      'config/mirrors.yaml': readIn(root, 'config/mirrors.yaml').replace('check: tool==2.0.0', 'branchy-check: tool==2.0.0'),
      ...mirrorFiles('pre_commit_hooks/rust/org/branchy', '- id: branchy-check\n  language: python\n', {
        reference: 'main',
        commit: '2'.repeat(40),
      }),
    });
    rebuildOutputs(root);
    git = new FakeGit('main');
    git.headFiles.set('config/mirrors.yaml', readIn(root, 'config/mirrors.yaml'));
    github = new FakeGitHub({
      tagNames: {'org/tagged': ['v1.0.0', 'v1.1.0']},
      commits: {'org/branchy:main': '2'.repeat(40), 'v1.1.0': '9'.repeat(40)},
      repos: {'org/tagged': {defaultBranch: 'main'}},
    });
    const archive = {'x/.pre-commit-hooks.yaml': CHECK_HOOK, 'x/LICENSE': MIT};
    const downloader = serving({
      [archiveUrlOf('org/tagged', 'v1.1.0')]: archive,
      [archiveUrlOf('org/branchy', 'main')]: {
        'x/.pre-commit-hooks.yaml': '- id: branchy-check\n  language: python\n',
        'x/LICENSE': MIT,
      },
    });
    session = new Session(root, plainTheme(), 'unicode', {git, github, downloader});
    await session.start();
  });

  test('destructive actions ask first, then commit on a work branch', async () => {
    const {state} = session;
    await press('space');
    expect(topAs('confirm').title).toBe('disable org/branchy');
    expect(git.commits).toEqual([]);
    await press('enter');
    expect(top()).toBeUndefined();
    expect(isWorkBranch(state.branch)).toBe(true);
    expect(state.aheadCommits).toBe(1);
    expect(state.mirror('org/branchy')?.entry.enabled).toBe(false);
    expect(state.notice?.role).toBe('success');
  });

  test('esc steps back one level at a time and never quits', async () => {
    let quit = false;
    session.onQuit = () => {
      quit = true;
    };
    await press('enter', '↑', 'enter');
    expect(topAs('confirm').title).toBe('uninstall org/branchy');
    await press('esc');
    topAs('edit');
    await press('esc', 'esc');
    expect([top(), quit]).toEqual([undefined, false]);
    await press('ctrl-q');
    expect(quit).toBe(true);
  });

  test('plain characters filter, backspace edits and esc clears', async () => {
    await press('j', 'G', 'a', 'backspace');
    expect(session.state.filter).toBe('jG');
    await press('esc');
    await type('tagged');
    expect(session.state.selectedMirror()?.slug).toBe('org/tagged');
    expect(screen()).toContain('mirrors /tagged█');
  });

  test('ctrl-b checks, previews and bumps with the pins that track the ref', async () => {
    await type('tagged');
    await press('ctrl-b');
    expect(topAs('preview')).toMatchObject({
      subject: 'feat(mirror): bump org/tagged from v1.0.0 to v1.1.0',
      bumps: [{hook: 'check', to: 'tool==1.1.0', accepted: true}],
    });
    expect(screen()).toContain('[x] check tool==1.0.0 → tool==1.1.0');
    await press('v');
    expect(topAs('targets').options.map(option => option.name)).toEqual(['v1.0.0', 'v1.1.0']);
    await press('esc', 'space', 'enter');
    expect(git.commits.map(commit => commit.subject)).toEqual(['feat(mirror): bump org/tagged from v1.0.0 to v1.1.0']);
    const {entry} = session.state.mirror('org/tagged')!;
    expect([entry.reference, entry.pins.get('check')]).toEqual(['v1.1.0', 'tool==1.0.0']);
    expect(session.state.statusOf('org/tagged')?.decision).toBe('up_to_date');
  });

  test('ctrl-a reviews the outdated mirrors and bumps the accepted ones', async () => {
    await press('ctrl-a');
    expect(topAs('queue').items.map(item => item.plan.slug)).toEqual(['org/tagged']);
    expect(screen()).toContain('bump queue — 1 of 1 mirrors, one commit each');
    await press('space', 'enter');
    expect(git.commits).toEqual([]);
    await press('ctrl-a', 'ctrl-d');
    expect(topAs('reader').lines[0]).toContain('...v1.1.0');
    await press('esc', 'enter');
    expect(git.commits).toHaveLength(1);
    expect(session.state.notice?.text).toBe('1 mirrors bumped, one commit each');
  });

  test('esc stops a running queue after the current mirror', async () => {
    github.commits['org/branchy:main'] = '3'.repeat(40);
    const commit = git.stageAndCommit.bind(git);
    git.stageAndCommit = async (...args) => {
      await press('esc');
      return commit(...args);
    };
    await press('ctrl-a');
    expect(topAs('queue').items.map(item => item.plan.slug)).toEqual(['org/branchy', 'org/tagged']);
    await press('enter');
    expect(git.commits.map(({subject}) => subject)).toEqual(['fix(mirror): configure org/branchy (sync)']);
    expect(session.state.notice?.text).toBe('queue stopped: 1 bumped, 1 left');
    expect(session.state.mirror('org/tagged')?.reference).toBe('v1.0.0');
  });

  test('the title bar counts the commits of the batch and names its PR', async () => {
    git.branch = 'feat/20261202';
    for (const name of ['a', 'b', 'c']) await git.stageAndCommit(root, [], `feat(mirror): remove org/${name}`);
    github.prs = [pullRequest(10)];
    await session.start();
    await session.findOpenPr();
    expect(screen()).toContain('feat/20261202 (+3 commits) · PR #10');
  });

  test('the add dialog validates before anything runs', async () => {
    await press('ctrl-n');
    await type('no-slash');
    await press('enter');
    expect(topAs('add').error).toContain('is not a mirror slug');
    expect(screen()).toContain('> <owner>/<repo>  no-slash█');
    await press('esc');
    expect(top()).toBeUndefined();
  });

  test('the palette runs what it finds and the theme picker can be cancelled', async () => {
    await press('ctrl-p');
    await type('theme');
    await press('enter');
    expect(topAs('themes').names).toEqual(['dark', 'light']);
    await press('↓');
    expect(session.state.theme.name).toBe('light');
    await press('esc');
    expect(session.state.theme.name).toBe('plain');
    await press('ctrl-t', '↓', 'enter');
    expect(session.state.theme.name).toBe('light');
    expect(readIn(process.env.XDG_CONFIG_HOME!, 'harness-tui/config.toml')).toBe('theme = "light"\n');
  });

  test('the release tab walks from commits to a published release', async () => {
    git.branch = 'feat/20261202';
    await git.stageAndCommit(root, [], 'feat(mirror): bump org/tagged from v1.0.0 to v1.1.0');
    github.viewer = 'alice';
    await press('alt-4');
    expect(screen()).toContain('enter → push the branch and open a PR with 1 commit(s)');
    await press('enter');
    expect(topAs('confirm').title).toBe('Finalize branch `feat/20261202`');
    expect(github.prs).toEqual([]);
    await press('enter');
    expect(session.state.openPr).toBe(10);
    github.prs[0].commitSubjects = git.commits.map(commit => commit.subject);
    await press('enter');
    expect(topAs('confirm').title).toMatch(/^Generate Release v\d{4}(\.\d\d){2}\.1$/);
    expect(github.merged).toEqual([]);
    await press('enter');
    expect([github.merged.length, github.releases.length]).toEqual([1, 1]);
  });

  test('a second operation is refused while one runs', async () => {
    const {promise, resolve} = Promise.withResolvers<undefined>();
    github.commitOf = () => promise;
    const running = press('ctrl-r');
    await expect.poll(() => session.state.busy).toBe('checking 2 mirrors');
    await press('ctrl-g');
    expect(session.state.notice?.text).toBe('an operation is already running');
    expect(screen()).toContain('⠋ checking 2 mirrors');
    resolve(undefined);
    await running;
    expect(session.state.busy).toBeUndefined();
  });

  test('every tab and overlay fits the screen, however small', async () => {
    for (const tab of ['mirrors', 'hooks', 'doctor', 'release'] as const) {
      await session.openTab(tab);
      for (const keys of [[], ['f1'], ['ctrl-p'], ['ctrl-n'], ['enter']]) {
        await press(...keys);
        for (const [columns, rows] of [[120, 38], [80, 24], [40, 12]]) {
          const lines = screen(columns, rows).split('\n');
          expect(lines.length, `${tab} ${keys}`).toBeLessThanOrEqual(rows);
          expect(Math.max(...lines.map(line => line.length)), `${tab} ${keys}`).toBeLessThanOrEqual(columns);
        }
        session.state.open();
      }
    }
  });

  test('the footer keeps help visible on narrow terminals', async () => {
    for (const [width, filter] of [[60, ''], [80, 'org'], [120, '']] as const) {
      session.state.setFilter(filter);
      const footer = screen(width, 20).split('\n')[19];
      for (const key of ['f1 help', 'ctrl-p palette', 'ctrl-q quit']) expect(footer).toContain(key);
    }
  });

  test('real key sequences reach the session, F1 included', async () => {
    const stdin = Object.assign(new EventEmitter(), {
      isTTY: true,
      queue: [] as string[],
      setEncoding() {},
      setRawMode() {},
      ref() {},
      unref() {},
      read(): string | null {
        return this.queue.shift() ?? null;
      },
    });
    const stdout = Object.assign(new EventEmitter(), {
      columns: 100,
      rows: 30,
      isTTY: true,
      write(_text: string, done?: () => void) {
        done?.();
        return true;
      },
    });
    const app = render(<Interface session={session} />, {
      stdin: stdin as unknown as NodeJS.ReadStream,
      stdout: stdout as unknown as NodeJS.WriteStream,
      exitOnCtrlC: false,
      interactive: true,
      patchConsole: false,
    });
    const send = async (sequence: string, expected: string | undefined) => {
      stdin.queue.push(sequence);
      stdin.emit('readable');
      await expect.poll(() => session.state.overlay?.kind, {message: JSON.stringify(sequence)}).toBe(expected);
    };
    await expect.poll(() => stdin.listenerCount('readable')).toBe(1);
    for (const f1 of ['\x1bOP', '\x1b[11~']) {
      await send(f1, 'help');
      await send('\x1b', undefined);
    }
    await send('\x10', 'palette');
    await send('\x1b2', undefined);
    expect(session.state.tab).toBe('hooks');
    stdin.queue.push('\x11');
    stdin.emit('readable');
    await app.waitUntilExit();
  });
});

test('a failed queue says what was kept and what is left', () => {
  const report = {done: ['a/one'], remaining: ['c/three']};
  expect(queueSummary(report)).toBe('queue stopped: 1 bumped, 1 left');
  const failed = {...report, failed: {slug: 'b/two', problem: 'download failed'}};
  for (const part of ['b/two', 'download failed', 'a/one', 'c/three']) expect(() => queueSummary(failed)).toThrow(part);
});

test('choosing a theme keeps the rest of the configuration', () => {
  const dir = tempDir();
  writeTree(dir, {'config.toml': '# mine\ntheme = "dark"\n\n[colors]\nerror = "red"\n'});
  persistTheme('light', `${dir}/config.toml`);
  expect(readIn(dir, 'config.toml')).toBe('# mine\ntheme = "light"\n\n[colors]\nerror = "red"\n');
});

test('long lines wrap at spaces', () => {
  const texts = (text: string) => wrap([{text}], 10).map(row => row.map(span => span.text).join(''));
  expect(texts('one two three four')).toEqual(['one two ', 'three four']);
  expect(texts('abcdefghijklm')).toEqual(['abcdefghij', 'klm']);
  expect(texts('')).toEqual(['']);
});
