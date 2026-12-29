// Output conventions of the subcommands: results go to stdout, progress and
// diagnostics to stderr, so `harness-tui ... --json | jq` works; `--no-color`
// and `NO_COLOR` disable every escape.
import {createInterface} from 'node:readline';
import {type Finding, findingLine} from '../domain/finding.ts';
import {themesDir} from '../infra/paths.ts';
import {loadUserConfig} from '../infra/user_config.ts';
import {ansi, plainTheme, resolveTheme, type Role, type Theme} from '../theme.ts';

export function stdoutLine(text: string): void {
  process.stdout.write(`${text}\n`);
}

export function colorsDisabled(noColor: boolean): boolean {
  return noColor || Boolean(process.env.NO_COLOR);
}

export class Ui {
  readonly theme: Theme;
  readonly #color: boolean;
  readonly #quiet: boolean;

  constructor(themeChoice: string | undefined, noColor: boolean, quiet: boolean) {
    this.#color = !colorsDisabled(noColor);
    this.#quiet = quiet;
    this.theme = this.#color ? resolveTheme(themeChoice, loadUserConfig(), themesDir()) : plainTheme();
  }

  /** `text` in the role's color, plain when colors are off. */
  paint(role: Role, text: string): string {
    return this.#color ? `${ansi(this.theme.colors[role])}${text}\x1b[0m` : text;
  }

  /** A result line; suppressed by `--quiet`. */
  out(text: string): void {
    if (!this.#quiet) stdoutLine(text);
  }

  /** Progress or diagnostics; never suppressed. */
  err(text: string): void {
    process.stderr.write(`${text}\n`);
  }

  /** Every finding, one line plus its hint, colored by severity. */
  findings(findings: Finding[]): void {
    for (const finding of findings) {
      this.err(this.paint(finding.severity, findingLine(finding)));
      if (finding.hint !== undefined) this.err(`  hint: ${this.paint('muted', finding.hint)}`);
    }
  }

  /** Asks on the terminal; in scripts a missing `--yes` is a refusal. */
  async confirm(yes: boolean): Promise<boolean> {
    if (yes) return true;
    if (!process.stdin.isTTY) {
      this.err('not a terminal: pass --yes to proceed non-interactively');
      return false;
    }
    this.out(this.paint('key', 'proceed? [y/N]'));
    return ['y', 'yes'].includes((await readLine()).toLowerCase());
  }
}

/** One trimmed line typed on the terminal, empty at the end of input. */
export async function readLine(): Promise<string> {
  const lines = createInterface({input: process.stdin});
  try {
    for await (const line of lines) return line.trim();
    return '';
  } finally {
    lines.close();
  }
}
