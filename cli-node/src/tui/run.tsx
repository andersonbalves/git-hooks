// Puts the interface on the terminal, or one frame of it into a file.
import {spawn} from 'node:child_process';
import {writeFileSync} from 'node:fs';
import {stripVTControlCharacters} from 'node:util';
import {type Key, render, renderToString, useApp, useInput, useStdin, useWindowSize} from 'ink';
import {useEffect, useReducer} from 'react';
import type {UserConfig} from '../infra/user_config.ts';
import type {Theme} from '../theme.ts';
import type {Press} from './dialogs.ts';
import {TABS, type Tab} from './keys.ts';
import {Session} from './session.ts';
import {Frame} from './views.tsx';

export async function runInterface(root: string, theme: Theme, symbols: UserConfig['symbols']): Promise<void> {
  if (!process.stdin.isTTY || !process.stdout.isTTY) {
    throw new Error('the interface needs a terminal; `harness-tui --help` lists the commands that do not');
  }
  const session = new Session(root, theme, symbols);
  await session.start();
  void session.findOpenPr();
  const app = render(<Interface session={session} />, {
    alternateScreen: true,
    exitOnCtrlC: false,
    incrementalRendering: true,
  });
  await app.waitUntilExit();
}

const SPINNER_MS = 80;
/** How often an idle screen refreshes "5m ago". */
const IDLE_MS = 30_000;

export function Interface({session}: {session: Session}) {
  const [tick, redraw] = useReducer((count: number) => count + 1, 0);
  const {columns, rows} = useWindowSize();
  const {exit, suspendTerminal} = useApp();
  const {state} = session;
  const press = (key: Press) => void session.press(key);

  useEffect(() => {
    session.onChange = redraw;
    session.onQuit = () => exit();
    session.openEditor = path => suspendTerminal(() => edit(path));
  }, [session, exit, suspendTerminal]);

  const busy = state.busy !== undefined;
  useEffect(() => {
    const timer = setInterval(redraw, busy ? SPINNER_MS : IDLE_MS);
    return () => clearInterval(timer);
  }, [busy]);

  useInput((input, key) => {
    const name = pressOf(input, key);
    if (name) press(name);
  });
  useF1(() => press({key: 'f1'}));

  state.viewport = rows;
  return <Frame state={state} size={{columns, rows}} tick={tick} />;
}

/** The registry's name for a key as Ink reports it. */
export function pressOf(input: string, key: Key): Press | undefined {
  if (key.upArrow) return {key: '↑'};
  if (key.downArrow) return {key: '↓'};
  if (key.leftArrow) return {key: '←'};
  if (key.rightArrow) return {key: '→'};
  if (key.pageUp) return {key: 'pgup'};
  if (key.pageDown) return {key: 'pgdn'};
  if (key.home) return {key: 'home'};
  if (key.end) return {key: 'end'};
  if (key.return) return {key: 'enter'};
  if (key.escape) return {key: 'esc'};
  if (key.tab) return {key: key.shift ? 'shift-tab' : 'tab'};
  if (key.backspace) return {key: 'backspace'};
  if (key.delete) return {key: 'delete'};
  if (input === '') return undefined;
  if (key.ctrl) return {key: `ctrl-${input.toLowerCase()}`};
  if (key.meta) return {key: `alt-${input}`};
  // A paste arrives whole; only its first line can be typed into a field.
  const text = stripVTControlCharacters(input.split(/[\r\n]/)[0]).replaceAll('\t', ' ');
  return {key: text === ' ' ? 'space' : text, text};
}

const F1 = new Set(['\x1bOP', '\x1b[P', '\x1b[11~', '\x1b[[A']);

/** `useInput` reports function keys as nothing at all, so F1 is read apart. */
function useF1(handler: () => void): void {
  // shortcut: an Ink internal, check it on every Ink upgrade (tests/tui.test.tsx does).
  const {internal_eventEmitter: events} = useStdin() as unknown as {internal_eventEmitter: NodeJS.EventEmitter};
  useEffect(() => {
    const listen = (sequence: string) => {
      if (F1.has(sequence)) handler();
    };
    events.on('input', listen);
    return () => {
      events.off('input', listen);
    };
  });
}

/** Opens a file in the user's editor, which may come with arguments. */
function edit(path: string): Promise<void> {
  const [program, ...args] = (process.env.EDITOR || process.env.VISUAL || '').trim().split(/\s+/);
  return new Promise((resolve, reject) => {
    const child = spawn(program, [...args, path], {stdio: 'inherit'});
    child.on('error', reject);
    child.on('close', () => resolve());
  });
}

/** Renders one frame into a file, without a terminal (`--dump-frame`). */
export async function dumpFrame(root: string, theme: Theme, path: string, tab?: string): Promise<void> {
  const session = new Session(root, theme);
  await session.start();
  session.state.log = '';
  if (tab !== undefined && TABS.includes(tab as Tab)) await session.openTab(tab as Tab);
  session.state.notice = undefined;
  const size = {columns: 120, rows: 38};
  const frame = renderToString(<Frame state={session.state} size={size} />, {columns: size.columns});
  writeFileSync(path, `${stripVTControlCharacters(frame)}\n`);
}
