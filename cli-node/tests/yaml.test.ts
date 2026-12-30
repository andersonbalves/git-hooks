import {expect, test} from 'vitest';
import {newEntry} from '../src/domain/manifest.ts';
import {Editor} from '../src/infra/yaml/edit.ts';
import {entryLines, lockText, scalar} from '../src/infra/yaml/emit.ts';
import {parseHookMaps, parseHooks, parseLock, parseManifest, parseYaml} from '../src/infra/yaml/parse.ts';

const MANIFEST = `# Mirror catalog.
github_mirror_url: https://artifactory.example.com # corp mirror
mirrors:
  # Ruff ships its hook in its own repository.
  astral-sh/ruff-pre-commit:
    category: python
    ref: v0.17.6
    pins:
      ruff-check: ruff==0.17.6
      ruff-format: ruff==0.17.6
  crate-ci/typos:
    category: commons
    pins: {}
    drop:
      - id: typos-docker
        reason: needs docker
`;
const RUFF = ['mirrors', 'astral-sh/ruff-pre-commit'];
const TYPOS = ['mirrors', 'crate-ci/typos'];

function edited(text: string, edit: (editor: Editor) => void): string {
  const editor = new Editor(text);
  edit(editor);
  return editor.finish();
}

test('hooks need an id and a list', () => {
  expect(parseHooks('- id: a\n  language: python\n- id: b\n').map(hook => hook.id)).toEqual(['a', 'b']);
  expect(() => parseHooks('- language: python\n')).toThrow();
  expect(() => parseHooks('not: a list\n')).toThrow();
});

test('YAML 1.1 booleans read as pre-commit reads them', () => {
  const [hook] = parseHookMaps('- {id: a, always_run: yes, verbose: Off, name: "no"}\n');
  expect([...hook.values()]).toEqual(['a', true, false, 'no']);
});

test('broken YAML is refused with a short message', () => {
  for (const text of ['mirrors: [\n', 'mirrors: {}\nmirrors: {}\n', 'mirrors: {}\n---\nmirrors: {}\n', '']) {
    try {
      parseManifest(text);
      expect.unreachable(text);
    } catch (error) {
      expect((error as Error).message.length).toBeLessThan(600);
    }
  }
});

test('scalars are quoted only when YAML could misread them', () => {
  for (const plain of ['v0.17.6', 'ruff==0.17.6', 'Apache-2.0 OR MIT', 'https://github.com/a/b', 'cli:x:1.52.2', '--format']) {
    expect(scalar(plain)).toBe(plain);
  }
  for (const quoted of ['1.0', 'no', '', 'a: b', 'x #y', '- item', '-']) expect(scalar(quoted)).toBe(`"${quoted}"`);
  const values = ['v1.0', '1.0', '0644', 'no', 'NULL', '0x1f', 'a b', 'x:', '#c', '1e3', 'é'];
  const text = values.map(value => `- ${scalar(value)}\n`).join('');
  expect(parseYaml(text, root => root.list().map(item => item.text()))).toEqual(values);
});

test('a lock round-trips through its own text', () => {
  const lock = {
    reference: 'v1.0.0',
    commit: '9026c9127e153371d7a78dfcb0c45ae2046a3d10',
    synced: '2026-11-30',
    branch: 'main',
    license: 'MIT',
    files: new Map([
      ['.pre-commit-hooks.yaml', 'de4d'],
      ['LICENSE', 'cfc7'],
    ]),
  };
  const text = lockText(lock);
  expect(text).toMatch(/^# Managed by `harness-tui sync`[^]* {2}LICENSE: cfc7\n$/);
  expect(parseLock(text)).toEqual(lock);
});

test('a manifest entry round-trips with every setting', () => {
  const entry = {
    ...newEntry('commons'),
    reference: 'v1.52.2',
    license: 'Apache-2.0 OR MIT',
    pins: new Map<string, string | string[]>([
      ['typos', 'typos==1.52.2'],
      ['nbqa', ['a==1', 'b==2']],
    ]),
    drop: [{id: 'typos-docker', reason: 'needs docker'}],
    overrides: new Map([['typos', {args: ['--format', 'long']}]]),
    extraFiles: ['setup.py'],
  };
  const text = edited('mirrors: {}\n', editor => editor.setMapping(['mirrors', 'a/b'], entryLines(entry)));
  expect(parseManifest(text).mirrors.get('a/b')).toEqual(entry);
  expect(text).toContain('nbqa: [a==1, b==2]\n');
  expect(text).toContain('    overrides:\n      typos:\n        args: [--format, long]\n');
});

test('setting a scalar leaves every other byte alone', () => {
  const out = edited(MANIFEST, editor => editor.setScalar([...RUFF, 'ref'], 'v0.18.0'));
  expect(out).toBe(MANIFEST.replace('ref: v0.17.6', 'ref: v0.18.0'));
});

test('a missing scalar is added after the last child', () => {
  const out = edited(MANIFEST, editor => {
    editor.setScalar([...TYPOS, 'license'], 'MIT');
    editor.setScalar(['default_ref'], 'develop');
  });
  expect(out).toBe(`${MANIFEST}    license: MIT\ndefault_ref: develop\n`);
});

test('mappings are filled, replaced and added', () => {
  const out = edited(MANIFEST, editor => {
    editor.setMapping([...TYPOS, 'pins'], ['typos: typos==1.52.2']);
    editor.setMapping([...RUFF, 'pins'], ['ruff-check: ruff==0.18.0']);
    editor.setMapping(['mirrors', 'acme/tool'], ['category: rust', 'pins:', '  check: x==1.0.0']);
  });
  expect(out).toContain('    pins:\n      typos: typos==1.52.2\n');
  expect(out).toContain('# Ruff ships its hook in its own repository.');
  const {mirrors} = parseManifest(out);
  expect(mirrors.get('astral-sh/ruff-pre-commit')?.pins).toEqual(new Map([['ruff-check', 'ruff==0.18.0']]));
  expect([...mirrors.keys()].at(-1)).toBe('acme/tool');
  expect(edited('mirrors: {}\n', editor => editor.setMapping(['mirrors', 'a/b'], ['category: rust']))).toBe(
    'mirrors:\n  a/b:\n    category: rust\n',
  );
});

test('removing a block keeps the comment that introduces the next one', () => {
  const out = edited(MANIFEST, editor => editor.remove(RUFF));
  expect(out).toContain('# Ruff ships its hook in its own repository.\n  crate-ci/typos:');
  expect(parseManifest(out).mirrors.size).toBe(1);
});

test('removing a block takes the comment that only repeats its name', () => {
  const text = 'mirrors:\n  # a/one\n  a/one:\n    ref: v1\n  # why b\n  b/two:\n    ref: v2\n';
  expect(edited(text, editor => editor.remove(['mirrors', 'a/one']))).toBe(
    'mirrors:\n  # why b\n  b/two:\n    ref: v2\n',
  );
  expect(edited(text, editor => editor.remove(['mirrors', 'b/two']))).toBe(
    'mirrors:\n  # a/one\n  a/one:\n    ref: v1\n  # why b\n',
  );
});

test('errors name the missing key and change nothing', () => {
  const editor = new Editor(MANIFEST);
  expect(() => editor.setScalar(['mirrors', 'acme/tool', 'ref'], 'v1')).toThrow('mirrors.acme/tool');
  expect(() => editor.setScalar([...RUFF, 'ref', 'x'], '1')).toThrow('rather than a mapping');
  expect(editor.finish()).toBe(MANIFEST);
  expect(editor.has(RUFF)).toBe(true);
  expect(editor.has(['mirrors', 'acme/tool'])).toBe(false);
});

test('quoted keys and a missing final newline are kept', () => {
  const text = "\"mirrors\":\n  'acme/tool':\n    category: rust";
  expect(edited(text, editor => editor.setScalar(['mirrors', 'acme/tool', 'category'], 'golang'))).toBe(
    text.replace('rust', 'golang'),
  );
});
