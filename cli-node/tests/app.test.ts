import {rmSync} from 'node:fs';
import {join} from 'node:path';
import {describe, expect, test} from 'vitest';
import {generate, writeOutputs} from '../src/app/build.ts';
import {checkMirrors} from '../src/app/check.ts';
import {loadChecks, rememberCheck, revalidate, saveChecks} from '../src/app/check_cache.ts';
import {compareUpstream} from '../src/app/diff.ts';
import {diagnose, fixBranches} from '../src/app/doctor.ts';
import {type Change, planEdit} from '../src/app/edit.ts';
import {licenseTexts, loadCatalog} from '../src/app/load.ts';
import {checkRecommendations, RECOMMENDATIONS_FILE, recommendationsText} from '../src/app/recommendations.ts';
import {HOOKS_CATALOG_FILE} from '../src/app/render/hooks_catalog.ts';
import {banner, header, splice} from '../src/app/render/manifest.ts';
import {renderNotices} from '../src/app/render/notices.ts';
import {renderReadme} from '../src/app/render/readme.ts';
import {diffLines} from '../src/app/text_diff.ts';
import {passes, verify} from '../src/app/verify.ts';
import {findMirror, type Mirror} from '../src/domain/catalog.ts';
import type {Decision} from '../src/domain/check.ts';
import {warningFinding} from '../src/domain/finding.ts';
import {dependenciesOf, descriptionOf} from '../src/domain/hook.ts';
import {type MirrorEntry, newEntry} from '../src/domain/manifest.ts';
import {rowOf} from '../src/headless/list.ts';
import {exportCatalog} from '../src/domain/policy.ts';
import {writeAtomic} from '../src/infra/fs.ts';
import {parseConfig, parseHooks, parseManifest} from '../src/infra/yaml/parse.ts';
import {
  CONFIG,
  catalogFixture,
  FakeGitHub,
  MIT,
  mirrorFiles,
  readIn,
  TAGGED_DIR,
  tempDir,
  writeTree,
} from './support.ts';

const mirrorOf = (fields: Partial<Mirror> & {slug: string}): Mirror => ({
  entry: newEntry('python'),
  reference: 'v1.0.0',
  dir: `pre_commit_hooks/python/${fields.slug}`,
  lock: {reference: 'v1.0.0', commit: '9026c9127e153371d7a78dfcb0c45ae2046a3d10', license: 'MIT', files: new Map()},
  ...fields,
});

describe('splicing hooks files', () => {
  const adapt = (text: string, entry: Partial<MirrorEntry>) => splice(text, {...newEntry('python'), ...entry});
  const pinned = (text: string, pin: string | string[]) => adapt(text, {pins: new Map([['a', pin]])});

  test('an unadapted file is kept, without a leading document marker', () => {
    const text = '- id: a\n  language: python # why\n  args: ["x"]\n';
    expect(splice(text)).toBe(text);
    expect(splice(`---\n${text}`)).toBe(text);
    expect(() => splice('language: python\n')).toThrow('no hook entries');
  });

  test('pins rewrite the dependencies in place, in one line', () => {
    const expected = '- id: a\n  additional_dependencies: [t==1, u==2]\n  name: A\n';
    expect(pinned('- id: a\n  additional_dependencies: [tool]\n  name: A\n', ['t==1', 'u==2'])).toBe(expected);
    expect(pinned('- id: a\n  additional_dependencies:\n    - t\n    - u\n  name: A\n', ['t==1', 'u==2'])).toBe(
      expected,
    );
  });

  test('missing keys go after the last setting, in the indentation of the file', () => {
    expect(pinned('-   id: a\n    # note\n    files: .*\n', 't==1')).toBe(
      '-   id: a\n    # note\n    files: .*\n    additional_dependencies: [t==1]\n',
    );
  });

  test('dropped and disabled hooks leave as whole blocks', () => {
    const text = '- id: a\n  language: docker\n- id: b\n  language: python\n- id: c\n  language: system\n';
    expect(adapt(text, {drop: [{id: 'b'}], disabledHooks: ['c']})).toBe('- id: a\n  language: docker\n');
    expect(splice(text, undefined, ['a', 'c'])).toBe('- id: b\n  language: python\n');
  });

  test('overrides replace or add keys, and the result parses back', () => {
    const text = '- id: a\n  args:\n    - --check\n- id: b\n  description: >\n    folded\n    text\n';
    const out = adapt(text, {
      pins: new Map([['a', 't==1']]),
      overrides: new Map([['a', {stages: ['pre-push'], args: ['--fix']}]]),
    });
    expect(out).toContain('  args: [--fix]\n  additional_dependencies: [t==1]\n  stages: [pre-push]\n');
    const [a, b] = parseHooks(out);
    expect(dependenciesOf(a)).toEqual(['t==1']);
    expect(descriptionOf(b)).toBe('folded text\n');
  });

  test('the header states ownership and the banner provenance', () => {
    const catalog = catalogFixture(tempDir());
    expect(header(catalog.config)).toContain('owned by ACME.');
    const [mirror] = catalog.sources;
    expect(banner(catalog, mirror)).toContain('# Ref:       v1.0.0 (111111111111)\n# License:   MIT\n');
    const original = {...mirror, kind: 'original' as const, slug: undefined, rel: 'hooks/python/originals'};
    expect(banner(catalog, original)).toContain('# Source:    hooks/python/originals (original, proprietary)');
  });
});

describe('notices', () => {
  test('everything is sorted ignoring case, with each license text', () => {
    const slugs = ['Yelp/detect-secrets', 'astral-sh/ruff-pre-commit', 'DavidAnson/markdownlint-cli2'];
    const texts = new Map<string, [string, string][]>(slugs.map(slug => [slug, [['LICENSE-MIT', MIT]]]));
    texts.get('astral-sh/ruff-pre-commit')?.push(['LICENSE-APACHE', 'Apache License\n']);
    const out = renderNotices('ACME', slugs.map(slug => mirrorOf({slug})), texts);
    expect(out).toContain(`## Table Of Contents

- [Summary of Third-Party Components](#summary-of-third-party-components)
- [License Notices](#license-notices)
  - [astral-sh/ruff-pre-commit](#astral-shruff-pre-commit)
  - [DavidAnson/markdownlint-cli2](#davidansonmarkdownlint-cli2)
  - [Yelp/detect-secrets](#yelpdetect-secrets)

## Summary`);
    expect(out.match(/^#### .*/gm)?.slice(0, 2)).toEqual(['#### LICENSE-APACHE', '#### LICENSE-MIT']);
    expect(out.match(/MIT License/g)).toHaveLength(3);
    expect(out.endsWith('```\n')).toBe(true);
  });

  test('colliding anchors are numbered in document order', () => {
    const out = renderNotices('ACME', [mirrorOf({slug: 'ab/cd'}), mirrorOf({slug: 'abc/d'})], new Map());
    expect(out).toContain('  - [ab/cd](#abcd)\n  - [abc/d](#abcd-1)\n');
  });
});

describe('mirror READMEs', () => {
  test('a mirror without adaptations says so', () => {
    const lock = {reference: 'v1.0.0', branch: 'main', files: new Map([['LICENSE-MIT', 'x']])};
    const out = renderReadme(mirrorOf({slug: 'org/tool', lock}));
    expect(out).toContain('- **Diff since last sync:** https://github.com/org/tool/compare/v1.0.0...main\n');
    expect(out).toContain('- `LICENSE-MIT` — verbatim copy from upstream `v1.0.0`.');
    expect(out).toContain('None: the exported manifest is the verbatim upstream definition.');
  });

  test('pins, drops and overrides are listed', () => {
    const entry = {
      ...newEntry('python'),
      pins: new Map([
        ['nbqa', ['black==25.1.0', 'flake8==7.0.0']],
        ['a', []],
      ]),
      drop: [{id: 'lychee'}],
      overrides: new Map([['nbqa', {stages: ['pre-push'], args: ['--x']}]]),
    };
    const out = renderReadme(mirrorOf({slug: 'org/tool', entry}));
    expect(out).toContain('### Pins\n\n- `nbqa`: `black==25.1.0`, `flake8==7.0.0`\n- `a`: (none)\n');
    expect(out).toContain('### Dropped hooks\n\n- `lychee` — no reason given\n');
    expect(out).toContain('### Overrides\n\n- `nbqa`: `args`, `stages`\n');
    expect(out).not.toContain('None: the exported');
  });
});

describe('manifest edits', () => {
  const MANIFEST = `# Mirror catalog.
default_ref: main
mirrors:
  # Ruff ships its hook in its own repository.
  astral-sh/ruff:
    category: python
    ref: v0.17.6
    pins:
      ruff-check: ruff==0.17.6
`;
  const slug = 'astral-sh/ruff';

  test('a ref bump keeps comments and reads as a diff', () => {
    const {before, after} = planEdit(MANIFEST, [{kind: 'set_ref', slug, reference: 'v0.18.0'}]);
    expect(after).toBe(MANIFEST.replace('ref: v0.17.6', 'ref: v0.18.0'));
    expect(diffLines(before, after).map(line => line.marker).join('')).toBe('      -+  ');
  });

  test('pins are replaced and the license override cleared', () => {
    const text = 'mirrors:\n  a/b:\n    category: python\n    license: MIT\n    pins: {}\n';
    const changes: Change[] = [
      {kind: 'set_pins', slug: 'a/b', pins: new Map([['x', 'x==1.0.0']])},
      {kind: 'set_license', slug: 'a/b'},
    ];
    expect(planEdit(text, changes).after).toBe('mirrors:\n  a/b:\n    category: python\n    pins:\n      x: x==1.0.0\n');
  });

  test('adding and removing a mirror round-trip', () => {
    const entry = {...newEntry('rust'), reference: '0.22.2', pins: new Map([['deny', 'cli:deny:0.22.2']]), drop: [{id: 'x', reason: undefined}]};
    const added = planEdit('mirrors: {}\n', [{kind: 'add', slug: 'a/deny', entry}]).after;
    expect(parseManifest(added).mirrors.get('a/deny')).toEqual(entry);
    expect(planEdit(added, [{kind: 'remove', slug: 'a/deny'}]).after).toBe('mirrors: {}\n');
  });

  test('conflicts are refused', () => {
    expect(() => planEdit(MANIFEST, [{kind: 'remove', slug: 'a/ghost'}])).toThrow('is not in config/mirrors.yaml');
    expect(() => planEdit(MANIFEST, [{kind: 'set_ref', slug: 'a/ghost', reference: 'v1'}])).toThrow('is not in');
    expect(() => planEdit(MANIFEST, [{kind: 'add', slug, entry: newEntry('python')}])).toThrow('is already in');
  });

  test('toggles are written only while they differ from the default', () => {
    const toggles = (enabled: boolean): Change[] => [
      {kind: 'set_enabled', slug, enabled},
      {kind: 'set_disabled_hooks', slug, hooks: enabled ? [] : ['ruff-format']},
      {kind: 'set_original_disabled_hooks', hooks: enabled ? [] : ['own-hook']},
    ];
    const disabled = planEdit(MANIFEST, toggles(false)).after;
    expect(disabled).toContain('    enabled: false\n    disabled_hooks: [ruff-format]\n');
    expect(disabled).toContain('\ndisabled_hooks: [own-hook]\n');
    expect(planEdit(disabled, toggles(true)).after).toBe(MANIFEST);
  });
});

describe('text diffs', () => {
  const markers = (before: string, after: string) => diffLines(before, after).map(line => line.marker).join('');

  test('removals come before additions', () => {
    expect(markers('a\nb\n', 'a\nb\n')).toBe('  ');
    expect(markers('a\nb\nc\n', 'a\nB\nc\n')).toBe(' -+ ');
    expect(markers('b\n', 'a\nb\n')).toBe('+ ');
    expect(markers('a\nb\n', 'a\n')).toBe(' -');
    expect(markers('', 'x\n')).toBe('+');
  });
});

describe('recommendations', () => {
  const PLAIN = `minimum_prek_version: "0.6.1"
profiles:
  python:
    detect: [pyproject.toml]
    ask: {strict: [Which minimum?]}
    light: {catalog: [{id: check}]}
    default: {catalog: [{id: task-run, alias: tests, args: [--, pytest]}]}
    strict: {catalog: [{id: task-run, alias: tests, args: [--, pytest, --min=80]}]}
`;
  const HOOKS = `- id: check
  description: Checks things
- id: task-run
  description: >
    Runs
    a command
  stages: [pre-push, manual]
`;
  const repository = (text: string, hooks = HOOKS) => {
    const root = tempDir();
    writeTree(root, {
      'config/catalog.yaml': CONFIG,
      'config/mirrors.yaml': 'mirrors: {}\n',
      [RECOMMENDATIONS_FILE]: text,
      'pre_commit_hooks/python/originals/.pre-commit-hooks.yaml': hooks,
    });
    return root;
  };
  const messages = (text: string, hooks = HOOKS) =>
    verify(repository(text, hooks), {skipGenerated: true}).findings.map(finding => finding.message);

  test('sound recommendations have no findings', () => {
    expect(messages(`${PLAIN}categories: {python: ["*.py"]}\nhooks: {tests: {stages: [pre-commit, pre-push]}}\n`)).toEqual([]);
  });

  test.each([
    ['a profile names an unknown hook', PLAIN.replace('{id: check}', '{id: gone}'), 'python.light: the catalog exports no hook `gone`'],
    ['a hook is listed twice', PLAIN.replace('[{id: check}]', '[{id: check}, {id: check}]'), 'python.light: `check` is listed twice'],
    ['a fact names an unknown hook', `${PLAIN}hooks: {ghost: {summary: x}}\n`, 'hooks: the catalog exports no hook `ghost`'],
    ['a category does not exist', `${PLAIN}categories: {cobol: ["*.cbl"]}\n`, 'categories: the catalog has no category `cobol`'],
    [
      'the recommended stage is not approved',
      `${PLAIN}hooks: {tests: {stages: [pre-commit]}}\n`,
      '`tests` is recommended in `pre-push`, which is not one of its approved stages',
    ],
    ['a stage is misspelled', `${PLAIN}hooks: {tests: {stages: [push]}}\n`, 'unknown stage `push`'],
    [
      'a coverage argument matches nothing',
      PLAIN.replace('    light:', '    coverage: {args: {tests: "--limit={}"}}\n    light:'),
      'python: the coverage argument `--limit={}` does not match `tests`',
    ],
    ['the minimum prek version is missing', PLAIN.replace(/^.*\n/, ''), 'missing field `minimum_prek_version`'],
    ['the minimum prek version is malformed', PLAIN.replace('0.6.1', 'new'), 'expected a version'],
    ['a key is misspelled', PLAIN.replace('light:', 'lite:'), 'unknown field `lite`'],
  ])('%s', (_name, text, message) => {
    expect(messages(text)).toContainEqual(expect.stringContaining(message));
  });

  test('a hook without any description needs a summary', () => {
    const hooks = `${HOOKS}- id: silent\n`;
    expect(messages(PLAIN, hooks)).toEqual(['the hook `silent` has no description']);
    expect(messages(`${PLAIN}hooks: {silent: {summary: Speaks}}\n`, hooks)).toEqual([]);
  });

  describe('what a hook adds to a build', () => {
    const withSetup = (setup: string, builds = '{gradle: "//@ lint\\nx\\n//@ end\\n"}') => `${PLAIN}builds: ${builds}\nhooks: {tests: {setup: {${setup}}}}\n`;

    test('is published with the recommendation', () => {
      const root = repository(withSetup('tool: Lint, detect: [org.lint], drop: [pytest], build: gradle, part: lint, arg: --min=80'));
      expect(verify(root, {skipGenerated: true}).findings).toEqual([]);
      const catalog = loadCatalog(root);
      writeOutputs(root, generate(catalog, licenseTexts(root, catalog), recommendationsText(root)));
      const file = JSON.parse(readIn(root, HOOKS_CATALOG_FILE));
      expect(file.builds).toEqual({gradle: '//@ lint\nx\n//@ end\n'});
      expect(file.profiles[0].hooks[2].setup).toEqual({
        tool: 'Lint',
        detect: ['org.lint'],
        optional: false,
        drop: ['pytest'],
        adds: {build: 'gradle', part: 'lint', arg: '--min=80'},
      });
    });

    test.each([
      ['tool: Lint', 'hooks.tests.setup: missing field `detect`'],
      ['tool: Lint, detect: []', 'hooks.tests.setup: `detect` is empty'],
      ['tool: Lint, detect: [x], build: ant, part: lint, arg: pytest', 'hooks.tests.setup: unknown build tool `ant`'],
      ['tool: Lint, detect: [x], build: gradle, part: other, arg: pytest', '`tests` adds `other`'],
      ['tool: Lint, detect: [x], build: gradle, part: lint, arg: -P', 'no recommendation of `tests` has the argument `-P`'],
      ['tool: Lint, detect: [x], drop: [gone]', 'no recommendation of `tests` has the argument `gone`'],
    ])('%s is refused, naming the hook', (setup, message) => {
      expect(messages(withSetup(setup)).join()).toContain(message);
    });
  });

  test('build publishes every hook with the recommendations and verify protects the file', () => {
    const root = repository(
      `${PLAIN.replace('    light:', '    coverage: {args: {tests: "--min={}"}}\n    light:')}hooks: {tests: {summary: Runs the tests, stages: [pre-push]}}\n`,
      `${HOOKS}- id: extra\n  description: Nobody recommends it\n`,
    );
    const build = () => {
      const catalog = loadCatalog(root);
      return writeOutputs(root, generate(catalog, licenseTexts(root, catalog), recommendationsText(root)));
    };
    expect(build()).toContain(HOOKS_CATALOG_FILE);
    expect(build()).toEqual([]);
    const file = JSON.parse(readIn(root, HOOKS_CATALOG_FILE));
    expect(file).toMatchObject({format: 2, minimum_prek_version: '0.6.1'});
    expect(file.hooks.map((hook: {id: string}) => hook.id)).toEqual(['check', 'extra', 'task-run']);
    expect(file.hooks[2]).toMatchObject({category: 'python', description: 'Runs a command', stages: ['pre-push', 'manual']});
    expect(file.profiles[0]).toMatchObject({
      ask: {light: [], default: [], strict: ['Which minimum?']},
      coverage: {args: {tests: '--min={}'}, file: null},
    });
    expect(file.profiles[0].hooks[2]).toEqual({
      level: 'strict',
      source: 'catalog',
      summary: 'Runs the tests',
      approved_stages: ['pre-push'],
      needs: [],
      unless: [],
      setup: null,
      hook: {id: 'task-run', alias: 'tests', args: ['--', 'pytest', '--min=80']},
    });

    writeTree(root, {[HOOKS_CATALOG_FILE]: '{}\n'});
    expect(verify(root).findings).toMatchObject([{code: 'generated_out_of_date', subject: HOOKS_CATALOG_FILE}]);
  });

  test('a repository without the file recommends nothing', () => {
    const catalog = catalogFixture(tempDir());
    expect(checkRecommendations(undefined, catalog, exportCatalog(catalog))).toEqual({findings: []});
  });
});

describe('verify', () => {
  const TOOL_DIR = 'pre_commit_hooks/python/org/tool';
  const HOOKS = '- id: check\n  language: python\n- id: docker\n  language: docker\n';
  const lock = {reference: 'v1.0.0', commit: '9'.repeat(40)};
  const repository = (drop = '    drop:\n      - id: docker\n') => {
    const root = tempDir();
    writeTree(root, {
      'config/catalog.yaml': CONFIG,
      'config/mirrors.yaml': `mirrors:\n  org/tool:\n    category: python\n    ref: v1.0.0\n    pins:\n      check: tool==1.0.0\n${drop}`,
      'pre_commit_hooks/python/originals/.pre-commit-hooks.yaml': '- id: mine\n  language: system\n',
      ...mirrorFiles(TOOL_DIR, HOOKS, lock),
    });
    return root;
  };
  const codes = (root: string, options = {}) => verify(root, options).findings.map(finding => finding.code);

  test('a tampered mirror file is an error', () => {
    const root = repository('');
    writeTree(root, {[`${TOOL_DIR}/LICENSE`]: 'edited\n'});
    expect(codes(root)).toEqual(expect.arrayContaining(['file_checksum_mismatch', 'repo_dependent_language']));
  });

  test('a sound catalog passes once generated and fails when outputs are stale', () => {
    const root = repository();
    expect(codes(root)).toEqual(Array(3).fill('generated_out_of_date'));
    const catalog = loadCatalog(root);
    const generation = generate(catalog, licenseTexts(root, catalog), recommendationsText(root));
    expect(writeOutputs(root, generation)).toHaveLength(3);
    expect(writeOutputs(root, generation)).toEqual([]);
    expect(verify(root)).toEqual({findings: [], mirrors: 1, hooks: 2, verifiedFiles: 2});

    writeTree(root, {'.pre-commit-hooks.yaml': '# edited by hand\n'});
    expect(codes(root)).toEqual(['generated_out_of_date']);
    expect(codes(root, {skipGenerated: true})).toEqual([]);
  });

  test('a mirror never synced says what to run', () => {
    const root = repository();
    rmSync(join(root, TOOL_DIR, 'sync.lock.yaml'));
    expect(verify(root).findings).toContainEqual(
      expect.objectContaining({code: 'lock_missing', subject: 'org/tool', hint: 'run `harness-tui sync org/tool`'}),
    );
  });

  test('an unmanaged license file is flagged', () => {
    const root = repository();
    writeTree(root, {[`${TOOL_DIR}/NOTICE`]: 'notice\n'});
    expect(codes(root)).toContain('unexpected_mirrored_file');
  });

  test('strict fails on warnings', () => {
    const report = {findings: [warningFinding('synced_long_ago', 'a/b', 'old')], mirrors: 1, hooks: 0, verifiedFiles: 0};
    expect(passes(report, {})).toBe(true);
    expect(passes(report, {strict: true})).toBe(false);
  });
});

describe('asking upstream', () => {
  test('tags drive the decision, branches read the head, outages are answers', async () => {
    const catalog = catalogFixture(tempDir());
    const github = new FakeGitHub({
      tagNames: {'org/tagged': ['v1.0.0', 'v1.1.0']},
      commits: {'org/branchy:main': '2'.repeat(40), 'v1.1.0': '9'.repeat(40)},
      repos: {'org/tagged': {}},
    });
    const answers = await checkMirrors(catalog, github);
    expect(answers).toMatchObject([
      {slug: 'org/tagged', kind: 'tag', status: {target: 'v1.1.0', commit: '9'.repeat(40), date: '2026-11-30'}},
      {slug: 'org/branchy', kind: 'branch', status: {decision: 'up_to_date'}, latest_release: null},
    ]);
    expect(answers[0].latest_release).toContain('org/tagged/releases');

    github.failing = {'org/tagged': 'down'};
    const [failed] = await checkMirrors(catalog, github, ['tagged']);
    expect(failed.status).toEqual({decision: 'unreachable', reason: 'down'});
    await expect(checkMirrors(catalog, github, ['nope'])).rejects.toThrow('is not a mirror');
  });

  test('answers survive a session but not a moved mirror', () => {
    const root = tempDir();
    const mirror = findMirror(catalogFixture(root), 'org/tagged') as Mirror;
    const answer = (status: Decision) =>
      rememberCheck({slug: 'org/tagged', kind: 'tag', status, latest_release: null}, mirror, 100);
    const checked = answer({decision: 'update_available', target: 'v1.1.0', commit: null, date: null});
    const path = join(root, 'cache/checks.json');
    saveChecks(path, [checked, answer({decision: 'unreachable', reason: 'down'})]);
    expect(loadChecks(path)).toEqual([checked]);
    expect(revalidate(checked, mirror)).toEqual(checked);
    expect(revalidate(checked, {...mirror, reference: 'v1.1.0'})?.check.status).toEqual({decision: 'up_to_date'});
    expect(revalidate(checked, {...mirror, reference: 'v0.9.0'})).toBeUndefined();
    for (const broken of ['not json', '{}', '[{"at": 1}]']) {
      writeAtomic(path, broken);
      expect(loadChecks(path)).toEqual([]);
    }
  });

  test('a diff starts at the locked commit and needs a target for tags', async () => {
    const catalog = catalogFixture(tempDir());
    const github = new FakeGitHub({tagNames: {'org/tagged': ['v1.0.0']}});
    const {htmlUrl} = await compareUpstream(catalog, github, 'org/branchy');
    expect(htmlUrl).toContain(`${'2'.repeat(40)}...main`);
    await expect(compareUpstream(catalog, github, 'org/tagged')).rejects.toThrow('--to');
    expect((await compareUpstream(catalog, github, 'org/tagged', 'v2')).htmlUrl).toContain('...v2');
  });
});

describe('doctor', () => {
  test('stale syncs and placeholders are warnings, missing branches are filled', async () => {
    const root = tempDir();
    catalogFixture(root);
    const path = `${TAGGED_DIR}/sync.lock.yaml`;
    writeTree(root, {[path]: readIn(root, path).replace(/branch: main\n/, 'synced: 2020-01-01\n')});
    const findings = await diagnose(root, loadCatalog(root));
    expect(findings.map(finding => finding.code)).toEqual(
      expect.arrayContaining(['synced_long_ago', 'placeholder_configured', 'lock_branch_missing']),
    );
    const github = new FakeGitHub({repos: {'org/tagged': {defaultBranch: 'trunk'}}});
    expect(await fixBranches(root, loadCatalog(root), github, () => {})).toEqual(['org/tagged']);
    expect(readIn(root, path)).toContain('branch: trunk\n');
  });
});

test('list rows tell what is wrong with a mirror', () => {
  const catalog = catalogFixture(tempDir());
  const exported = exportCatalog(catalog);
  const [tagged] = catalog.mirrors;
  expect(rowOf(catalog, exported, tagged)).toEqual({
    slug: 'org/tagged',
    category: 'python',
    ref: 'v1.0.0',
    commit: '111111111111',
    license: 'MIT',
    upstream: 'https://github.com/org/tagged',
    hooks: 1,
    synced: null,
    status: 'ok',
  });
  const statusOf = (fields: Partial<Mirror>) => rowOf(catalog, exported, {...tagged, ...fields}).status;
  expect(statusOf({entry: {...tagged.entry, enabled: false}})).toBe('disabled');
  expect(statusOf({source: undefined})).toBe('no hooks file');
  expect(statusOf({lock: undefined})).toBe('unsynced');
  expect(statusOf({reference: 'v2'})).toBe('stale lock');
  expect(parseConfig(CONFIG)).toEqual(catalog.config);
});
