// Colors. Every color the tool uses is one of the roles below, resolved
// through a theme, so a theme changes everything at once.
import {join, parse as parsePath} from 'node:path';
import {parse as parseToml} from 'smol-toml';
import {messageOf} from './domain/ids.ts';
import {isFile, readText} from './infra/fs.ts';
import type {UserConfig} from './infra/user_config.ts';

/** Role: group, what it is for, and its built-in `dark` and `light` colors. */
const ROLES = {
  base: ['text', 'default text', '#cdd6f4', '#4c4f69'],
  muted: ['text', 'labels, secondary text, inactive hints', '#6c7086', '#9ca0b0'],
  title: ['text', 'pane and dialog titles', '#cdd6f4', '#4c4f69'],
  header: ['text', 'table headers and the title bar', '#89b4fa', '#1e66f5'],
  border: ['chrome', 'pane and dialog borders', '#45475a', '#bcc0cc'],
  border_focus: ['chrome', 'border of the pane that has the focus', '#89b4fa', '#1e66f5'],
  bg: ['chrome', "background of every pane (none keeps the terminal's)", 'none', 'none'],
  bg_title: ['chrome', 'background of titles and of the tab bar', '#313244', '#ccd0da'],
  accent: ['chrome', 'background of the selected row and of highlights', '#3b4261', '#bcc0cc'],
  accent_fg: ['chrome', 'text drawn on top of `accent`', '#cdd6f4', '#4c4f69'],
  tab: ['tabs and lists', 'inactive tabs', '#6c7086', '#9ca0b0'],
  tab_active: ['tabs and lists', 'active tab and its underline', '#89b4fa', '#1e66f5'],
  tab_active_fg: ['tabs and lists', 'text of the active tab', '#1e1e2e', '#eff1f5'],
  match: ['tabs and lists', 'search matches inside rows', '#f9e2af', '#df8e1d'],
  scrollbar_thumb: ['tabs and lists', 'scrollbar handles', '#585b70', '#9ca0b0'],
  success: ['status', 'up to date, passed, written', '#a6e3a1', '#40a02b'],
  warning: ['status', 'update available, warning', '#f9e2af', '#df8e1d'],
  error: ['status', 'failure, error', '#f38ba8', '#d20f39'],
  info: ['status', 'progress and informational messages', '#94e2d5', '#179299'],
  pending: ['status', 'not checked yet, disabled', '#6c7086', '#9ca0b0'],
  diff_add: ['diff', 'added lines', '#a6e3a1', '#40a02b'],
  diff_remove: ['diff', 'removed lines', '#f38ba8', '#d20f39'],
  diff_meta: ['diff', 'diff file headers and line numbers', '#89b4fa', '#1e66f5'],
  key: ['help', 'key names in footers and in the help', '#a6e3a1', '#40a02b'],
  help_group: ['help', 'group headings in the help', '#94e2d5', '#179299'],
} as const;

export type Role = keyof typeof ROLES;

/** Every role, in documentation order. */
export const ROLE_NAMES = Object.keys(ROLES) as Role[];

export function describeRole(role: Role): string {
  return ROLES[role][1];
}

/** `#rrggbb` or a color name; absent leaves whatever the terminal shows. */
export type Color = string | undefined;

export interface Theme {
  name: string;
  colors: Record<Role, Color>;
}

/** Foreground codes of the terminal's own colors. */
const NAMED: Record<string, number> = {
  reset: 0,
  black: 30,
  red: 31,
  green: 32,
  yellow: 33,
  blue: 34,
  magenta: 35,
  cyan: 36,
  gray: 37,
  'dark-gray': 90,
  'light-red': 91,
  'light-green': 92,
  'light-yellow': 93,
  'light-blue': 94,
  'light-magenta': 95,
  'light-cyan': 96,
  white: 97,
};

function fill(name: string, colorOf: (role: Role) => Color): Theme {
  return {name, colors: Object.fromEntries(ROLE_NAMES.map(role => [role, colorOf(role)])) as Record<Role, Color>};
}

export function builtinTheme(name: string): Theme | undefined {
  if (name !== 'dark' && name !== 'light') return undefined;
  return fill(name, role => parseColor(ROLES[role][name === 'dark' ? 2 : 3]));
}

/** A theme without any color, for `--no-color` and `NO_COLOR`. */
export function plainTheme(): Theme {
  return fill('plain', () => undefined);
}

/** `#rrggbb`, a color name, or `none`; fails on anything else. */
export function parseColor(text: string): Color {
  const value = text.trim().toLowerCase();
  if (value === '' || value === 'none') return undefined;
  if (/^#[0-9a-f]{6}$/.test(value)) return value;
  const name = value.replaceAll('_', '-').replace('grey', 'gray');
  if (!Object.hasOwn(NAMED, name)) throw new Error('not a color');
  return name;
}

/** Overrides one role with a color written as in theme files. */
function setColor(theme: Theme, role: string, value: string): void {
  try {
    if (!Object.hasOwn(ROLES, role)) throw new Error('not a role');
    theme.colors[role as Role] = parseColor(value);
  } catch {
    throw new Error(`\`${value}\` is not a color for \`${role}\`: use "#rrggbb", a color name or "none"`);
  }
}

/**
 * The theme in force: the one named on the command line, else the configured
 * one, else `dark`. The configuration's `[colors]` apply on top.
 */
export function resolveTheme(choice: string | undefined, config: UserConfig, themesDir: string): Theme {
  const theme = loadNamed(choice ?? config.theme ?? 'dark', themesDir);
  for (const [role, value] of Object.entries(config.colors)) setColor(theme, role, value);
  return theme;
}

function loadNamed(name: string, themesDir: string): Theme {
  const builtin = builtinTheme(name);
  if (builtin) return builtin;
  const path = [name, join(themesDir, name), join(themesDir, `${name}.toml`)].find(isFile);
  if (path === undefined) {
    throw new Error(`unknown theme \`${name}\`: built-in themes are \`dark\` and \`light\`, or pass a theme file`);
  }
  return themeFromFile(path);
}

/** A theme file: `role = "color"` lines over the built-in in `based_on`. */
export function themeFromFile(path: string): Theme {
  try {
    const {based_on: base = 'dark', ...colors} = parseToml(readText(path));
    const theme = builtinTheme(String(base));
    if (!theme) throw new Error(`unknown \`based_on\` theme \`${base}\``);
    for (const [role, value] of Object.entries(colors)) {
      if (typeof value !== 'string') continue;
      if (!Object.hasOwn(ROLES, role)) throw new Error(`\`${role}\` is not a color role`);
      setColor(theme, role, value);
    }
    return {...theme, name: parsePath(path).name};
  } catch (error) {
    throw new Error(`${path}: ${messageOf(error)}`);
  }
}

/** The whole theme as a commented TOML file, every role included. */
export function themeToml({name, colors}: Theme): string {
  const lines = [
    `# harness-tui theme "${name}".`,
    '# Values: "#rrggbb", a color name (black, red, green, yellow, blue, magenta,',
    '# cyan, gray, light-red ... light-cyan, white) or "none".',
    '# Roles you leave out are inherited from `based_on`.',
    'based_on = "dark"',
  ];
  let group = '';
  for (const role of ROLE_NAMES) {
    if (ROLES[role][0] !== group) {
      group = ROLES[role][0];
      lines.push('', `# ${group.toUpperCase()}`);
    }
    lines.push(`# ${describeRole(role)}`, `${role} = "${colors[role] ?? 'none'}"`);
  }
  return `${lines.join('\n')}\n`;
}

/** A foreground color as an ANSI escape; absent resets to the default. */
export function ansi(color: Color): string {
  if (color === undefined) return '\x1b[0m';
  if (!color.startsWith('#')) return `\x1b[${NAMED[color]}m`;
  const [red, green, blue] = [1, 3, 5].map(at => Number.parseInt(color.slice(at, at + 2), 16));
  return `\x1b[38;2;${red};${green};${blue}m`;
}
