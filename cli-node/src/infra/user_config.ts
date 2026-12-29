// The user's configuration: `~/.config/harness-tui/config.toml`.
//
//   theme = "dark"          # a built-in name or a theme file
//   symbols = "unicode"     # or "ascii", for terminals without them
//
//   [colors]                # overrides on top of the chosen theme
//   error = "red"
import {parse} from 'smol-toml';
import {messageOf} from '../domain/ids.ts';
import {readIfExists} from './fs.ts';
import {userConfigPath} from './paths.ts';

export interface UserConfig {
  /** A built-in theme name or a theme file. */
  theme?: string;
  /** How status is drawn in lists. */
  symbols: 'unicode' | 'ascii';
  /** Color role overrides, as written in a theme file. */
  colors: Record<string, string>;
}

export function parseUserConfig(text: string): UserConfig {
  const {theme, symbols = 'unicode', colors = {}, ...unknown} = parse(text);
  const [extra] = Object.keys(unknown);
  if (extra !== undefined) throw new Error(`unknown field \`${extra}\`, expected \`theme\`, \`symbols\` or \`colors\``);
  if (theme !== undefined && typeof theme !== 'string') throw new Error('`theme` must be a string');
  if (symbols !== 'unicode' && symbols !== 'ascii') throw new Error('`symbols` must be "unicode" or "ascii"');
  if (typeof colors !== 'object' || Object.values(colors).some(color => typeof color !== 'string')) {
    throw new Error('`colors` must be a table of strings');
  }
  return {theme, symbols, colors: colors as Record<string, string>};
}

/** The configuration, or the defaults when there is no file. */
export function loadUserConfig(path = userConfigPath()): UserConfig {
  try {
    return parseUserConfig(readIfExists(path) ?? '');
  } catch (error) {
    throw new Error(`${path}: ${messageOf(error)}`);
  }
}
