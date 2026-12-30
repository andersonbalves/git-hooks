// Puts the guided flow on the terminal.
import {stripVTControlCharacters} from 'node:util';
import {Box, type Key, render, Text, useApp, useInput, useWindowSize} from 'ink';
import {useEffect, useReducer} from 'react';
import type {Setup} from '../app/setup.ts';
import {newerRelease} from '../app/update.ts';
import {messageOf} from '../domain/errors.ts';
import {colorsAllowed} from '../ui.ts';
import {type Line, type Release, type View, Wizard, wrap} from './wizard.ts';

/** The guided flow, offering a newer release when the catalog can be reached. */
export async function openWizard(setup: Setup): Promise<Wizard> {
  let offer: Release | undefined;
  let problem = '';
  if (setup.configured) {
    try {
      const rev = await newerRelease(setup);
      if (rev !== undefined) offer = {rev, catalog: await setup.source.require(rev)};
    } catch (error) {
      problem = `could not look for a newer release: ${messageOf(error)}`;
    }
  }
  const wizard = new Wizard(setup, offer);
  if (problem) wizard.notice = problem;
  return wizard;
}

/** The setup to write, or nothing when the user left. */
export async function runInterface(setup: Setup): Promise<Setup | undefined> {
  const wizard = await openWizard(setup);
  const app = render(<Interface wizard={wizard} />, {alternateScreen: true, exitOnCtrlC: false});
  await app.waitUntilExit();
  return wizard.outcome === 'write' ? wizard.setup : undefined;
}

export function Interface({wizard}: {wizard: Wizard}) {
  const [, redraw] = useReducer((count: number) => count + 1, 0);
  const {columns, rows} = useWindowSize();
  const {exit} = useApp();
  useEffect(() => {
    wizard.onChange = () => {
      redraw();
      if (wizard.outcome) exit();
    };
  }, [wizard, exit]);
  useInput((input, key) => {
    const name = keyName(input, key);
    if (name) void wizard.press(name);
  });
  wizard.width = columns - 4;
  return <Frame view={wizard.view()} notice={wizard.notice} columns={columns} rows={rows} />;
}

function keyName(input: string, key: Key): string {
  if (key.upArrow) return 'up';
  if (key.downArrow) return 'down';
  if (key.pageUp) return 'pageup';
  if (key.pageDown) return 'pagedown';
  if (key.return) return 'enter';
  if (key.escape) return 'escape';
  if (key.backspace || key.delete) return 'backspace';
  if (key.ctrl) return input === 'c' ? 'ctrl-c' : '';
  if (key.tab || key.meta || key.leftArrow || key.rightArrow || key.home || key.end) return '';
  return stripVTControlCharacters(input).replace(/[\r\n]+/g, ' ');
}

/** Keeps a key and what it does on the same row. */
const BETWEEN_KEYS = /(?<= {3})(?=\S)/;

interface FrameProps {
  view: View;
  notice: string;
  columns: number;
  rows: number;
}

/** One column: title, list, and the keys at the bottom. */
export function Frame({view, notice, columns, rows}: FrameProps) {
  const width = Math.max(20, columns - 4);
  const notices = notice ? clip(notice, width, 3) : [];
  const keys = wrap(view.keys, width, BETWEEN_KEYS);
  const fixed = 3 + view.head.length + notices.length + keys.length + 1;
  const height = Math.max(1, rows - fixed - 1);
  // Keeps the cursor inside the window, away from its edges when possible.
  const top = Math.max(0, Math.min(view.focus - Math.floor(height / 2), view.body.length - height));
  const more = view.body.length > height ? ` ${Math.min(top + height, view.body.length)}/${view.body.length}` : '';
  return (
    <Box flexDirection="column" paddingX={2}>
      <Box justifyContent="space-between" width={width}>
        <Row line={{text: view.title, bold: true}} />
        <Row line={{text: `${view.status}${more}`}} />
      </Box>
      <Text> </Text>
      {view.head.map((line, i) => (
        <Row key={`head-${i}`} line={line} />
      ))}
      {view.body.slice(top, top + height).map((line, i) => (
        <Row key={top + i} line={line} />
      ))}
      <Text> </Text>
      {notices.map((text, i) => (
        <Row key={`notice-${i}`} line={{text}} />
      ))}
      {keys.map((text, i) => (
        <Row key={`keys-${i}`} line={{text, dim: true}} />
      ))}
    </Box>
  );
}

function Row({line: {text, accent, dim, bold}}: {line: Line}) {
  const style = colorsAllowed() ? {color: accent ? 'cyan' : undefined, dimColor: dim && !accent, bold} : {};
  return (
    <Text wrap="truncate-end" {...style}>
      {text === '' ? ' ' : text}
    </Text>
  );
}

/** The first rows of a text, the last one saying that there is more. */
function clip(text: string, width: number, most: number): string[] {
  const rows = wrap(text, width);
  return rows.length <= most ? rows : [...rows.slice(0, most - 1), `${rows[most - 1].slice(0, width - 3)}...`];
}
