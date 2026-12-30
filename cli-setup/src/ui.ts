// Output of the commands: results on stdout, questions and problems on stderr.
import {createInterface} from 'node:readline/promises';
import {diffOf} from './app/diff.ts';
import {UsageError} from './domain/errors.ts';
import type {Change} from './infra/write.ts';

export const out = (text: string): boolean => process.stdout.write(`${text}\n`);
export const err = (text: string): boolean => process.stderr.write(`${text}\n`);

export const colorsAllowed = (): boolean => !process.env.NO_COLOR;

const COLORS = {'+': 32, '-': 31, '@': 2, ' ': 0};

export function printChanges(changes: Change[]): void {
  const color = colorsAllowed() && process.stdout.isTTY;
  for (const change of changes) {
    out(`\n${change.before === undefined ? 'new file' : change.after === undefined ? 'delete' : 'change'}: ${change.path}`);
    for (const {marker, text} of diffOf(change)) {
      const line = marker === '@' ? '  ...' : `${marker} ${text}`;
      out(color && COLORS[marker] ? `\x1b[${COLORS[marker]}m${line}\x1b[0m` : line);
    }
  }
}

export function printList(title: string, items: string[]): void {
  if (items.length > 0) out(`\n${title}\n${items.map(item => `  - ${item}`).join('\n')}`);
}

/** Asks once; a script has to say `--yes`. */
export async function confirm(yes: boolean | undefined): Promise<void> {
  if (yes) return;
  if (!process.stdin.isTTY) throw new UsageError('this needs a confirmation: pass `--yes` to write, or `--dry-run` to only look');
  const lines = createInterface({input: process.stdin, output: process.stderr});
  try {
    const answer = await lines.question('\nWrite these changes? [y/N] ');
    if (!/^y(es)?$/i.test(answer.trim())) throw new UsageError('nothing was written');
  } finally {
    lines.close();
  }
}
