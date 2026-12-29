import {join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {afterEach, beforeEach, describe, expect, test, vi} from 'vitest';
import {run} from '../src/infra/process.ts';
import {main} from '../src/main.ts';
import {
  ansi,
  builtinTheme,
  parseColor,
  plainTheme,
  resolveTheme,
  ROLE_NAMES,
  themeFromFile,
  themeToml,
} from '../src/theme.ts';
import {catalogFixture, readIn, tempDir, writeTree} from './support.ts';

let output: {out: string; err: string};

beforeEach(() => {
  output = {out: '', err: ''};
  vi.spyOn(process.stdout, 'write').mockImplementation(text => Boolean((output.out += text)));
  vi.spyOn(process.stderr, 'write').mockImplementation(text => Boolean((output.err += text)));
});
afterEach(() => {
  vi.restoreAllMocks();
});

describe('the command line', () => {
  test.each([
    [['bump']],
    [['bump', 'a/b', 'c/d']],
    [['update']],
    [['add', 'a/b']],
    [['release', '--pr', 'x']],
    [['list', '--json', '--yaml']],
    [['list', '--nope']],
  ])('%j is a usage error', async args => expect(await main(args)).toBe(2));

  test('help and version succeed', async () => {
    expect(await main(['--version'])).toBe(0);
    expect(output.out).toBe('harness-tui 0.1.0\n');
    expect(await main(['bump', '--help'])).toBe(0);
  });

  test.each([
    [['commit', '-m', 'fix edge case', '--yes']],
    [['undo', '--yes']],
    [['pr', '--dry-run']],
    [['release', '--pr', '14', '--yes']],
    [['sync', '--commit', 'a/b=1', '--commit', 'c/d=2', '--no-resolve']],
  ])('%j parses, then fails for lack of a repository', async args => {
    expect(await main([...args, '--root', tempDir()])).toBe(1);
    expect(output.err).toContain('is not the repository root');
  });

  test('list and verify print one JSON document', async () => {
    const root = tempDir();
    catalogFixture(root);
    expect(await main(['--root', root, 'list', 'tagged', '--json'])).toBe(0);
    expect(JSON.parse(output.out)).toMatchObject([{slug: 'org/tagged', ref: 'v1.0.0', hooks: 1, status: 'ok'}]);
    output.out = '';
    expect(await main(['verify', '--json', '--root', root])).toBe(1);
    expect(JSON.parse(output.out)).toMatchObject({mirrors: 2, findings: [{code: 'duplicate_hook_id'}]});
  });

  test('without --yes or a terminal nothing is done', async () => {
    const root = tempDir();
    catalogFixture(root);
    expect(await main(['--root', root, '--no-color', 'remove', 'tagged'])).toBe(2);
    expect(output.err).toContain('pass --yes');
  });
});

test('the installed command draws the interface from any directory', async () => {
  const root = tempDir();
  catalogFixture(root);
  const bin = fileURLToPath(new URL('../bin/harness-tui.mjs', import.meta.url));
  const result = await run(root, process.execPath, [bin, '--dump-frame', 'frame.txt', '--dump-tab', 'hooks']);
  expect(result.ok, result.details()).toBe(true);
  expect(readIn(root, 'frame.txt')).toContain('┌hooks (2)');
});

describe('themes', () => {
  const noConfig = {symbols: 'unicode' as const, colors: {}};

  test('built-in themes set every role but keep the terminal background', () => {
    expect(ROLE_NAMES).toHaveLength(25);
    for (const name of ['dark', 'light']) {
      const colors = Object.entries(builtinTheme(name)?.colors ?? {});
      expect(colors.filter(([, color]) => color === undefined)).toEqual([['bg', undefined]]);
    }
    expect(Object.values(plainTheme().colors).some(Boolean)).toBe(false);
  });

  test('colors parse from hex, names and none', () => {
    expect(parseColor('#89B4FA')).toBe('#89b4fa');
    expect(parseColor(' light_cyan ')).toBe('light-cyan');
    expect(parseColor('dark-grey')).toBe('dark-gray');
    expect(parseColor('none')).toBeUndefined();
    for (const bad of ['#fff', 'nope', 'toString']) expect(() => parseColor(bad)).toThrow();
  });

  test('a theme file reads back, inherits and names its problems', () => {
    const dir = tempDir();
    const dark = builtinTheme('dark');
    writeTree(dir, {
      'copy.toml': dark ? themeToml(dark) : '',
      'partial.toml': 'based_on = "light"\nerror = "#ff0000"\n',
      'bad.toml': 'error = "octarine"\n',
      'typo.toml': 'eror = "red"\n',
    });
    expect(themeFromFile(join(dir, 'copy.toml'))).toEqual({...dark, name: 'copy'});
    const partial = resolveTheme('partial', noConfig, dir);
    expect(partial.colors).toEqual({...builtinTheme('light')?.colors, error: '#ff0000'});
    expect(() => themeFromFile(join(dir, 'bad.toml'))).toThrow('octarine');
    expect(() => themeFromFile(join(dir, 'typo.toml'))).toThrow('`eror` is not a color role');
  });

  test('the command line wins over the configuration', () => {
    const config = {...noConfig, theme: 'light', colors: {error: 'red'}};
    expect(resolveTheme(undefined, noConfig, '').name).toBe('dark');
    expect(resolveTheme(undefined, config, '').name).toBe('light');
    expect(resolveTheme('dark', config, '')).toMatchObject({name: 'dark', colors: {error: 'red'}});
    expect(() => resolveTheme('nord', noConfig, '')).toThrow('unknown theme');
  });

  test('ANSI escapes distinguish reset, truecolor and named', () => {
    expect([ansi(undefined), ansi('#010203'), ansi('light-cyan')]).toEqual(['\x1b[0m', '\x1b[38;2;1;2;3m', '\x1b[96m']);
  });
});
