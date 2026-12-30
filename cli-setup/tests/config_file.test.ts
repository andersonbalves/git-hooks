import {readFileSync} from 'node:fs';
import {join} from 'node:path';
import {describe, expect, test} from 'vitest';
import type {Config, Format} from '../src/domain/project.ts';
import {createConfig, editConfig, parseConfig} from '../src/infra/config_file.ts';
import {writeAll} from '../src/infra/write.ts';
import {readIn, tempDir, writeTree} from './support.ts';

const NEW: Config = {
  minimum_prek_version: '0.6.1',
  default_stages: ['pre-commit'],
  default_language_version: {python: 'system'},
  repos: [
    {repo: 'builtin', hooks: [{id: 'check-yaml', args: ['--allow "x"']}]},
    {repo: 'https://x/hooks', rev: 'v1', hooks: [{id: 'typos'}, {id: 'task-run', alias: 't', args: ['--', 'a b', 'C:\\d', 'yes', '1.0', '/p:T=1;2']}]},
  ],
};

describe('a new configuration', () => {
  test('in TOML', () => {
    expect(createConfig('toml', NEW)).toBe(`minimum_prek_version = "0.6.1"
default_stages = ["pre-commit"]
default_language_version = { python = "system" }

[[repos]]
repo = "builtin"
hooks = [
  { id = "check-yaml", args = ["--allow \\"x\\""] },
]

[[repos]]
repo = "https://x/hooks"
rev = "v1"
hooks = [
  { id = "typos" },
  { id = "task-run", alias = "t", args = ["--", "a b", "C:\\\\d", "yes", "1.0", "/p:T=1;2"] },
]
`);
  });

  test('in YAML', () => {
    expect(createConfig('yaml', NEW)).toBe(`minimum_prek_version: 0.6.1
default_stages: [pre-commit]
default_language_version: {python: system}

repos:
  - repo: builtin
    hooks:
      - id: check-yaml
        args: [--allow "x"]

  - repo: https://x/hooks
    rev: v1
    hooks:
      - id: typos
      - id: task-run
        alias: t
        args: [--, a b, C:\\d, yes, "1.0", /p:T=1;2]
`);
  });

  test.each(['toml', 'yaml'] as const)('%s means what was asked', format => {
    expect(parseConfig(format, createConfig(format, NEW))).toEqual(NEW);
    expect(parseConfig(format, createConfig(format, {repos: []}))).toEqual({repos: []});
  });
});

/** Applies a change and returns the lines that went and the ones that came. */
function edit(format: Format, text: string, change: (config: Config) => void) {
  const data = parseConfig(format, text);
  const next = structuredClone(data);
  change(next);
  const path = format === 'toml' ? 'prek.toml' : '.pre-commit-config.yaml';
  const result = editConfig({path, format, text, data}, next);
  expect(parseConfig(format, result)).toEqual(next);
  const [before, after] = [text.split('\n'), result.split('\n')];
  return {result, gone: before.filter(line => !after.includes(line)), come: after.filter(line => !before.includes(line))};
}

const YAML = `# my hooks
default_stages: [pre-commit]   # not on push

repos:
  # house rules
  - repo: https://other/hooks
    rev: 1.0.0  # frozen
    hooks:
      - id: theirs
        files: ^src/

  - repo: https://x/hooks
    rev: v1 # the catalog
    hooks:
      - id: ruff-check   # fast
        args: [--fix, "--exit"]
      # keep me
      - id: typos
        exclude: |
          (?x)^(a)$
      - {id: knip, stages: [pre-push]}
`;

describe('editing YAML', () => {
  test('only the revision changes', () => {
    const {gone, come} = edit('yaml', YAML, ({repos}) => {
      repos[1].rev = 'v2';
    });
    expect([gone, come]).toEqual([['    rev: v1 # the catalog'], ['    rev: v2 # the catalog']]);
  });

  test('a hook is added after the last one', () => {
    const {result, gone, come} = edit('yaml', YAML, ({repos}) => {
      repos[1].hooks.push({id: 'new', args: ['a b']});
    });
    expect([gone, come]).toEqual([[], ['      - id: new', '        args: [a b]']]);
    expect(result.endsWith('stages: [pre-push]}\n      - id: new\n        args: [a b]\n')).toBe(true);
  });

  test('a hook is added in the middle of the file', () => {
    const {result} = edit('yaml', YAML, ({repos}) => {
      repos[0].hooks.push({id: 'new'});
    });
    expect(result).toContain('        files: ^src/\n      - id: new\n\n  - repo: https://x/hooks');
  });

  test('removing a hook keeps the comments around it', () => {
    const {gone, come} = edit('yaml', YAML, ({repos}) => {
      repos[1].hooks.splice(1, 1);
    });
    expect([gone, come]).toEqual([['      - id: typos', '        exclude: |', '          (?x)^(a)$'], []]);
  });

  test('settings of a hook, in block and in flow style', () => {
    const {result, gone} = edit('yaml', YAML, ({repos}) => {
      const [ruff, typos, knip] = repos[1].hooks;
      ruff.args = ['--fix', '--all'];
      ruff.stages = ['pre-push'];
      delete typos.exclude;
      knip.args = ['x'];
      delete knip.stages;
    });
    expect(gone).toHaveLength(4);
    expect(result).toContain('- id: ruff-check   # fast\n        args: [--fix, --all]\n        stages: [pre-push]\n      # keep me\n      - id: typos\n      - {id: knip, args: [x]}\n');
  });

  test('a repository is added and another removed', () => {
    const {result} = edit('yaml', YAML, ({repos}) => {
      repos.splice(1, 1);
      repos.push({repo: 'builtin', hooks: [{id: 'a'}]});
    });
    expect(result.endsWith('        files: ^src/\n\n  - repo: builtin\n    hooks:\n      - id: a\n')).toBe(true);
    expect(result.startsWith('# my hooks\n')).toBe(true);
  });

  test('a hook is replaced by others, next to a hook that gains a setting', () => {
    const {result} = edit('yaml', YAML, ({repos}) => {
      repos[1].hooks[0].stages = ['pre-push'];
      repos[1].hooks.splice(1, 1, {id: 'n1'}, {id: 'n2'});
    });
    expect(result).toContain("        stages: [pre-push]\n      # keep me\n      - id: n1\n      - id: n2\n      - {id: knip");
  });

  test('any change to a list in one line', () => {
    const text = 'repos:\n  - repo: a\n    hooks:\n      - id: x\n        args: [a, "b", c]  # why\n        stages: [z]\n';
    const values = ['a', 'b', 'c', 'd', 'e'];
    // Every list of up to three of them, in any order.
    const lists = [[], ...values.flatMap(a => [[a], ...values.flatMap(b => [[a, b], ...values.map(c => [a, b, c])])])];
    for (const args of lists) {
      const {result} = edit('yaml', text, ({repos}) => {
        repos[0].hooks[0].args = args;
      });
      expect(result).toContain(']  # why\n        stages: [z]\n');
    }
  });

  test('a new setting goes at the end', () => {
    const {result} = edit('yaml', YAML, config => {
      config.default_install_hook_types = ['pre-commit', 'pre-push'];
    });
    expect(result).toBe(`${YAML}default_install_hook_types: [pre-commit, pre-push]\n`);
  });

  test('Windows line endings stay', () => {
    const {result} = edit('yaml', YAML.replaceAll('\n', '\r\n'), ({repos}) => {
      repos[1].rev = 'v2';
      repos[1].hooks.push({id: 'new', args: ['a']});
      repos[1].hooks.splice(1, 1);
    });
    expect(result.replaceAll('\r\n', '')).not.toContain('\n');
  });

  test.each(['repos: []\n', 'repos:\n', 'repos:', '# only a comment\n', ''])('an empty list of repositories: %j', text => {
    const {result} = edit('yaml', text, ({repos}) => {
      repos.push({repo: 'builtin', hooks: [{id: 'a'}, {id: 'b'}]});
    });
    expect(result).toContain('repos:\n  - repo: builtin\n    hooks:\n      - id: a\n      - id: b\n'.trimEnd());
  });

  test('a file without a final line break', () => {
    const {result} = edit('yaml', YAML.trimEnd(), ({repos}) => {
      repos[1].hooks.push({id: 'new'});
    });
    expect(result.endsWith('[pre-push]}\n      - id: new\n')).toBe(true);
  });

  test('a list that is not indented', () => {
    const {result} = edit('yaml', 'repos:\n- repo: a\n  hooks:\n  - id: x\n  - id: y\n', ({repos}) => {
      repos[0].hooks.push({id: 'z'});
      repos[0].hooks.shift();
    });
    expect(result).toBe('repos:\n- repo: a\n  hooks:\n  - id: y\n  - id: z\n');
  });

  const ANCHORS = 'repos:\n  - repo: a\n    hooks:\n      - id: x\n        args: &shared [--one]\n      - id: y\n        args: *shared\n';
  test('an alias can be replaced', () => {
    expect(edit('yaml', ANCHORS, ({repos}) => {
      repos[0].hooks[1].args = ['--two'];
    }).come).toEqual(['        args: [--two]']);
  });

  test('a change that would leak through an anchor is refused, by name', () => {
    expect(() => edit('yaml', ANCHORS, ({repos}) => {
      repos[0].hooks[0].args = ['--two'];
    })).toThrow(/\.pre-commit-config\.yaml was not changed.*by hand: hook x/);
  });
});

const TOML = `# my hooks
default_stages = ["pre-commit"]   # not on push

# house rules
[[repos]]
repo = "https://other/hooks"
rev = "1.0.0"  # frozen
hooks = [{ id = "theirs", files = "^src/" }]

[[repos]]
repo = "https://x/hooks"
rev = "v1" # the catalog
hooks = [
  { id = "ruff-check", args = ["--fix"] }, # fast
  # keep me
  { id = "typos" },
]
`;

const TABLES = `[[repos]]
repo = "https://x/hooks"
rev = "v1"

[[repos.hooks]]
id = "one"  # first

[[repos.hooks]]
id = "two"

[[repos]]
repo = "local"

[[repos.hooks]]
id = "mine"
name = "Mine"
language = "system"
entry = "true"
`;

describe('editing TOML', () => {
  test('only the revision changes', () => {
    const {gone, come} = edit('toml', TOML, ({repos}) => {
      repos[1].rev = 'v2';
    });
    expect([gone, come]).toEqual([['rev = "v1" # the catalog'], ['rev = "v2" # the catalog']]);
  });

  test('a hook is added and another removed', () => {
    const {gone, come} = edit('toml', TOML, ({repos}) => {
      repos[1].hooks.push({id: 'new', args: ['a b']});
    });
    expect([gone, come]).toEqual([[], ['  { id = "new", args = [ "a b" ] },']]);
    // The comment right above a hook belongs to it, and goes with it.
    expect(edit('toml', TOML, ({repos}) => repos[1].hooks.pop()).gone).toEqual(['  # keep me', '  { id = "typos" },']);
  });

  test('a repository is added at the end, whatever the style of the others', () => {
    for (const text of [TOML, TABLES]) {
      const {result, gone} = edit('toml', text, config => {
        config.repos.push({repo: 'builtin', hooks: [{id: 'a'}]});
        config.default_install_hook_types = ['pre-commit', 'pre-push'];
      });
      expect(gone).toEqual([]);
      expect(result.endsWith('\n\n[[repos]]\nrepo = "builtin"\nhooks = [\n  { id = "a" },\n]\n')).toBe(true);
    }
  });

  test('hooks written as tables', () => {
    const {result, gone} = edit('toml', TABLES, ({repos}) => {
      repos[0].hooks.push({id: 'three', stages: ['pre-push']});
      repos[0].hooks[0].args = ['x'];
    });
    expect(gone).toEqual([]);
    expect(result).toContain('id = "one"  # first\n');
    expect(edit('toml', TABLES, ({repos}) => repos[0].hooks.shift()).gone).toEqual(['id = "one"  # first']);
  });

  test('an empty list of repositories', () => {
    for (const text of ['repos = []\n', '', 'default_stages = ["pre-commit"]\nrepos = []\n']) {
      edit('toml', text, ({repos}) => {
        repos.push({repo: 'builtin', hooks: [{id: 'a'}]});
      });
    }
  });

  test('repositories in one inline list', () => {
    const {gone} = edit('toml', 'repos = [\n  { repo = "a", hooks = [{ id = "x" }] }, # c\n]\n', ({repos}) => {
      repos.push({repo: 'builtin', hooks: [{id: 'a'}]});
    });
    expect(gone).toEqual([]);
  });

  test('Windows line endings stay', () => {
    const {result} = edit('toml', TOML.replaceAll('\n', '\r\n'), ({repos}) => {
      repos[1].hooks.push({id: 'new'});
      repos.push({repo: 'builtin', hooks: [{id: 'a'}]});
    });
    expect(result.replaceAll('\r\n', '')).not.toContain('\n');
  });

  test('a table the library cannot place is refused, by name', () => {
    const mixed = `${TOML}\n[[repos]]\nrepo = "local"\n\n[[repos.hooks]]\nid = "mine"\n`;
    const data = parseConfig('toml', mixed);
    const next = structuredClone(data);
    next.repos[2].hooks.push({id: 'three', stages: ['pre-push']});
    expect(() => editConfig({path: 'prek.toml', format: 'toml', text: mixed, data}, next)).toThrow(/prek\.toml was not changed.*hook three/);
  });
});

test('what is not a configuration is an error', () => {
  expect(() => parseConfig('yaml', 'repos: [')).toThrow();
  expect(() => parseConfig('yaml', '- a\n')).toThrow('table');
  expect(() => parseConfig('toml', 'repos = "x"')).toThrow('`repos`');
});

describe('writing', () => {
  test('a failure restores what was already written', () => {
    const root = tempDir();
    writeTree(root, {a: 'old\n', 'dir/keep': ''});
    const changes = [
      {path: 'a', before: 'old\n', after: 'new\n'},
      {path: 'b', after: 'new\n'},
      {path: 'missing/c', after: 'new\n'},
    ];
    expect(() => writeAll(root, changes)).toThrow('every file was left as it was');
    expect(readIn(root, 'a')).toBe('old\n');
    expect(() => readFileSync(join(root, 'b'))).toThrow();
  });

  test('a file edited meanwhile is not overwritten', () => {
    const root = tempDir();
    writeTree(root, {a: 'theirs\n'});
    expect(() => writeAll(root, [{path: 'a', before: 'old\n', after: 'new\n'}])).toThrow('changed while');
    expect(readIn(root, 'a')).toBe('theirs\n');
  });
});
