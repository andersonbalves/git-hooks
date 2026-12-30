// The `theme` subcommand: inspect and export the color themes.
import {themesDir} from '../infra/paths.ts';
import {ansi, describeRole, resolveTheme, ROLE_NAMES, type Theme, themeToml} from '../theme.ts';
import {stdoutLine, type Ui} from './ui.ts';

export function listTheme(ui: Ui): void {
  stdoutLine(`${'role'.padEnd(16)} ${'value'.padEnd(22)} what it is for`);
  for (const role of ROLE_NAMES) {
    const color = ui.theme.colors[role];
    // A swatch, so the terminal itself shows the color.
    const value = color === undefined ? 'none' : `${ansi(color)}  ${color}`;
    stdoutLine(`${ui.paint('key', role).padEnd(16)} ${value.padEnd(22)} ${describeRole(role)}`);
  }
  stdoutLine(`\nactive theme: ${ui.theme.name}`);
}

export function showTheme(ui: Ui, name?: string): void {
  const theme = namedOrActive(ui, name);
  const lines = ROLE_NAMES.map(role => `${role.padEnd(16)} ${theme.colors[role] ?? 'none'}`);
  stdoutLine([`theme: ${theme.name}`, ...lines].join('\n'));
}

export function dumpTheme(ui: Ui, name?: string): void {
  process.stdout.write(themeToml(namedOrActive(ui, name)));
}

function namedOrActive(ui: Ui, name?: string): Theme {
  return name === undefined ? ui.theme : resolveTheme(name, {symbols: 'unicode', colors: {}}, themesDir());
}
