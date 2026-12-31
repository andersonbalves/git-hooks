import {execFileSync} from 'node:child_process';
import {existsSync} from 'node:fs';
import {join} from 'node:path';
import {beforeAll, describe, expect, test} from 'vitest';
import {planChanges, relevantCategories, selectedOf, type Setup} from '../src/app/setup.ts';
import {closest, compareReleases, keyOf, LEVELS, newestRelease, parseCatalog} from '../src/domain/catalog.ts';
import {changeLevel, type Project} from '../src/domain/project.ts';
import {resetHook, setArgs, setCoverage, setExclude, setStage, setToolVersion, splitArgs, joinArgs, stageOptions, toolOf, coverageStack} from '../src/domain/settings.ts';
import {CatalogSource, resolveAddress} from '../src/infra/source.ts';
import {writeAll} from '../src/infra/write.ts';
import {commandExists} from '../src/infra/process.ts';
import {CATALOG, CATALOG_TEXT, changedCatalog, cli, git, readIn, release, repository, REV, setupOf, tempDir, writeTree} from './support.ts';

/** One catalog for the tests that only read it. */
let address: string;
beforeAll(async () => {
  const {mkdtempSync} = await import('node:fs');
  const {tmpdir} = await import('node:os');
  address = mkdtempSync(join(tmpdir(), 'git-hooks-catalog-'));
  git(address, 'init', '-q');
  release(address, REV, CATALOG_TEXT);
  return async () => (await import('node:fs')).rmSync(address, {recursive: true, force: true});
});

const projectOf = (setup: Setup, dir: string) => setup.projects.find(project => project.dir === dir) as Project;
const keys = (project: Project) => selectedOf(project).map(({hook}) => keyOf(hook));
const choiceOf = (project: Project, key: string) => {
  const choice = project.choices.find(({hook}) => keyOf(hook) === key);
  if (!choice) throw new Error(`no ${key}`);
  return choice;
};
const setup = (files: Record<string, string>) => setupOf(repository(files), address);

describe('the catalog', () => {
  test('this repository publishes a file the tool can read', () => {
    expect(CATALOG.hooks.size).toBeGreaterThan(200);
    expect(CATALOG.profiles.map(({name}) => name)).toContain('base');
    for (const {id, description} of CATALOG.hooks.values()) expect(description, id).not.toBe('');
  });

  test('an unknown format asks for an update of the tool', () => {
    expect(() => parseCatalog('{"format": 3}')).toThrow('update git-hooks');
  });

  test('releases are ordered by their numbers', () => {
    expect(newestRelease(['v2026.12.21.3', 'v2026.12.21.10', 'v2025.12.31.99', 'nightly'])).toBe('v2026.12.21.10');
    expect(compareReleases('v2026.12.21.3', 'v2026.12.21.10')).toBeLessThan(0);
    expect(newestRelease(['1.0.0'])).toBeUndefined();
  });

  test('is read at its newest release, at a tag, and at what moves as a commit', async () => {
    const dir = tempDir();
    git(dir, 'init', '-q');
    const old = release(dir, 'v2026.12.21.3');
    release(dir, 'v2026.12.21.10', CATALOG_TEXT);
    git(dir, 'commit', '-q', '--allow-empty', '-m', 'later');
    const head = git(dir, 'rev-parse', 'HEAD');
    // A `file://` address goes through the network code of Git.
    for (const place of [dir, `file://${dir}`]) {
      const source = new CatalogSource(place);
      expect(await source.pin(undefined)).toBe('v2026.12.21.10');
      expect(await source.pin('v2026.12.21.3')).toBe('v2026.12.21.3');
      expect(await source.pin('HEAD')).toBe(head);
      expect(await source.pin('main')).toBe(head);
      expect(await source.pin(head.slice(0, 10))).toBe(head);
      expect((await source.read('v2026.12.21.10'))?.hooks.size).toBe(CATALOG.hooks.size);
      expect((await source.read(head))?.hooks.size).toBe(CATALOG.hooks.size);
      expect(await source.read('v2026.12.21.3')).toBeUndefined();
      await expect(source.require(old)).rejects.toThrow(`revision ${old} of the catalog does not publish`);
      await expect(source.read('v1999.01.01.1')).rejects.toThrow('has no revision v1999.01.01.1');
      await expect(source.pin('nothing')).rejects.toThrow('has no revision nothing');
    }
  });

  test('without a release or an address says what to do', async () => {
    const dir = tempDir();
    git(dir, 'init', '-q');
    await expect(new CatalogSource(dir).pin(undefined)).rejects.toThrow('--rev');
    expect(() => resolveAddress(undefined, dir)).toThrow(/--catalog.*GIT_HOOKS_CATALOG/);
    expect(resolveAddress('.', dir)).toBe(dir);
    expect(resolveAddress('https://git.example.com/a/b', dir)).toBe('https://git.example.com/a/b');
  });

  test('close ids are suggested', () => {
    expect(closest('rufcheck', CATALOG.hooks.keys())[0]).toBe('ruff-check');
    expect(closest('zzzzzz', CATALOG.hooks.keys())).toEqual([]);
  });
});

describe('analyzing a repository', () => {
  test('two stacks at the root', async () => {
    const {projects} = await setup({'pyproject.toml': '', 'package.json': '{}'});
    expect(projects).toHaveLength(1);
    expect(Object.fromEntries(projects[0].profiles)).toEqual({python: 'pyproject.toml', node: 'package.json', base: undefined});
  });

  test('projects in subfolders', async () => {
    const {projects} = await setup({'api/pyproject.toml': '', 'web/package.json': '{}'});
    expect(projects.map(({dir, profiles, included}) => [dir, [...profiles.keys()], included])).toEqual([
      ['', ['base'], true],
      ['api', ['python'], true],
      ['web', ['node'], true],
    ]);
  });

  test('ignored files, deleted files and folders in .prekignore do not count', async () => {
    const root = repository({
      '.gitignore': 'node_modules/\n',
      'node_modules/a/package.json': '{}',
      '.prekignore': 'vendor/\n',
      'vendor/x/package.json': '{}',
      'new/vendor/package.json': '{}',
      'gone/go.mod': '',
      'kept/go.mod': '',
    });
    git(root, 'add', '-A', '--', 'vendor', 'gone');
    execFileSync('rm', ['-r', join(root, 'gone')]);
    expect((await setupOf(root, address)).projects.map(({dir}) => dir)).toEqual(['', 'kept']);
  });

  test('no known stack gives only the base hooks', async () => {
    const {projects} = await setup({'notes.txt': ''});
    expect(projects.map(({profiles}) => [...profiles.keys()])).toEqual([['base']]);
    expect(keys(projects[0])).toContain('gitleaks');
  });

  test('outside a Git repository is an error', async () => {
    await expect(setupOf(tempDir(), address)).rejects.toThrow('not inside a Git repository');
  });

  test('a project covered by a parent is listed and not selected', async () => {
    const {projects} = await setup({'package.json': '{}', 'packages/ui/package.json': '{}', 'packages/ui/api/go.mod': '', 'packages/both/package.json': '{}', 'packages/both/go.mod': ''});
    const brief = projects.map(({dir, coveredBy, included, profiles}) => [dir, coveredBy, included, [...profiles.keys()].join()]);
    expect(brief).toEqual([
      ['', undefined, true, 'node,base'],
      ['packages/both', undefined, true, 'go'],
      ['packages/ui', '', false, 'node'],
      ['packages/ui/api', undefined, true, 'go'],
    ]);
  });

  test('categories with files and no hook are pointed out', async () => {
    const found = await setup({'deploy/Dockerfile': 'FROM x'});
    expect(relevantCategories(found)).toEqual([{name: 'docker', hooks: ['hadolint'], file: 'deploy/Dockerfile'}]);
    expect(keys(found.projects[0])).not.toContain('hadolint');
    found.projects[0].choices.push({source: 'catalog', hook: {id: 'hadolint'}, selected: true});
    expect(relevantCategories(found)).toEqual([]);
  });
});

describe('the suggested selection', () => {
  test('strict replaces the default tests', async () => {
    const [project] = (await setup({'pyproject.toml': ''})).projects;
    expect(choiceOf(project, 'tests-python').hook.args).not.toContain('--cov');
    expect(keys(project)).not.toContain('typos');
    changeLevel(project, 'strict');
    const tests = selectedOf(project).filter(({hook}) => keyOf(hook) === 'tests-python');
    expect(tests).toHaveLength(1);
    expect(tests[0].hook.args).toContain('--cov-fail-under=80');
  });

  test('conditions that do not hold leave the hook out, with the reason', async () => {
    const {projects} = await setup({'.prettierrc.json': '', 'pyproject.toml': '', 'web/package.json': '{}'});
    expect(choiceOf(projects[0], 'uv-lock')).toMatchObject({selected: false, reason: 'needs uv.lock'});
    // Prettier's configuration is inherited from the parent folder.
    expect(choiceOf(projects[1], 'biome-format')).toMatchObject({selected: false, reason: '.prettierrc.json is in use'});
    expect(choiceOf(projects[1], 'biome-lint').selected).toBe(true);
    const withLock = await setup({'pyproject.toml': '', 'uv.lock': ''});
    expect(keys(withLock.projects[0])).toContain('uv-lock');
  });

  test('a hook that comes from another repository is not selected twice', async () => {
    const root = repository({'.pre-commit-config.yaml': 'repos:\n  - repo: https://other\n    rev: v1\n    hooks:\n      - id: gitleaks\n'});
    const [project] = (await setupOf(root, address)).projects;
    expect(choiceOf(project, 'gitleaks')).toMatchObject({selected: false, reason: 'already configured from https://other'});
  });

  const hasPrek = commandExists('prek', '.');
  test.skipIf(!hasPrek)('prek accepts every profile at every level, in both formats', async () => {
    for (const format of ['toml', 'yaml'] as const) {
      const root = repository(Object.fromEntries(CATALOG.profiles.flatMap(({name, detect}) => (detect[0] ? [[`${name}/${detect[0].replace('*', 'x')}`, '']] : []))));
      const found = await setupOf(root, address);
      found.format = format;
      expect(found.projects).toHaveLength(CATALOG.profiles.length);
      for (const level of LEVELS) {
        for (const project of found.projects) changeLevel(project, level);
        const changes = planChanges(found).filter(({path}) => /prek\.toml$|\.yaml$/.test(path));
        const dir = tempDir();
        writeTree(dir, Object.fromEntries(changes.map(({path, after = ''}) => [path, after])));
        execFileSync('prek', ['validate-config', ...changes.map(({path}) => join(dir, path))], {stdio: 'pipe'});
      }
    }
  });
});

describe('changing the level', () => {
  test('keeps extra hooks, other repositories and adjustments', async () => {
    const root = repository({'pyproject.toml': '', '.pre-commit-config.yaml': 'repos:\n  - repo: https://other\n    rev: v1\n    hooks:\n      - id: theirs\n'});
    expect((await cli(root, address, 'init', '--level', 'strict', '--yes')).code).toBe(0);
    await cli(root, address, 'add', 'shellcheck', '--yes');
    await cli(root, address, 'edit', 'ruff-check', '--exclude', '^gen/', '--yes');
    await cli(root, address, 'edit', 'tests-python', '--min-coverage', '91', '--stage', 'pre-commit', '--yes');
    const {out, err, code} = await cli(root, address, 'edit', '--level', 'default', '--yes');
    expect([code, err]).toEqual([0, '']);
    expect(out).toContain('-       - id: typos');
    const text = readIn(root, '.pre-commit-config.yaml');
    expect(text).toContain('- id: shellcheck');
    expect(text).toContain('- id: theirs');
    expect(text).toContain('exclude: ^gen/');
    // The arguments follow the level; the stage was the user's.
    const [project] = (await setupOf(root, address)).projects;
    expect(project.level).toBe('default');
    expect(choiceOf(project, 'tests-python').hook).toEqual({id: 'task-run', alias: 'tests-python', args: ['--cwd', '.', '--', 'uv', 'run', 'pytest'], stages: ['pre-commit', 'manual']});

    await cli(root, address, 'edit', '--level', 'strict', '--yes');
    expect(choiceOf((await setupOf(root, address)).projects[0], 'tests-python').hook.args).toContain('--cov-fail-under=80');
  });
});

describe('hook settings', () => {
  const open = async (files: Record<string, string>, dir = '') => {
    const project = projectOf(await setup(files), dir);
    changeLevel(project, 'strict');
    return project;
  };

  test('a stage is chosen among the approved ones', async () => {
    const project = await open({'package.json': '{}', 'tsconfig.json': '{}'});
    const typescript = choiceOf(project, 'typescript');
    expect(stageOptions(project, typescript.hook)).toEqual(['pre-commit', 'pre-push']);
    setStage(project, typescript, 'pre-push');
    expect(typescript.hook.stages).toEqual(['pre-push']);
    setStage(project, typescript, 'pre-commit');
    expect(typescript.hook).toEqual({id: 'typescript'});
    // `manual` stays where the hook itself declares it.
    const tests = choiceOf(project, 'tests-node');
    setStage(project, tests, 'pre-commit');
    expect(tests.hook.stages).toEqual(['pre-commit', 'manual']);

    const gitleaks = choiceOf(project, 'gitleaks');
    expect(() => setStage(project, gitleaks, 'pre-push')).toThrow('has not approved');
    expect(gitleaks.hook).toEqual({id: 'gitleaks'});
    const hadolint = {source: 'catalog' as const, hook: {id: 'hadolint'}, selected: true};
    expect(stageOptions(project, hadolint.hook)).toHaveLength(1);
  });

  test('without a default stage, a hook gets its own', async () => {
    const root = repository({'.pre-commit-config.yaml': 'repos: []\n'});
    await cli(root, address, 'add', 'shellcheck', 'osv-scanner', '--yes');
    const text = readIn(root, '.pre-commit-config.yaml');
    expect(text).toContain('- id: shellcheck\n        stages: [pre-commit]\n');
    expect(text).toMatch(/- id: osv-scanner\n {8}args:.*\n(?! {8}stages)/);
  });

  test('the minimum coverage changes every hook of the stack, in every profile that has one', async () => {
    const stacks = CATALOG.profiles.filter(({coverage}) => coverage && Object.keys(coverage.args).length > 0);
    expect(stacks.length).toBeGreaterThan(4);
    for (const {name, detect, coverage} of stacks) {
      const project = await open({[detect[0].replace('*', 'x')]: ''});
      const hooks = Object.keys(coverage?.args ?? {});
      setCoverage(project, choiceOf(project, hooks[0]), '90');
      for (const key of hooks) {
        const expected = coverage?.args[key].replace('{}', '90');
        expect(choiceOf(project, key).hook.args, `${name}: ${key}`).toContain(expected);
        expect(choiceOf(project, key).hook.args?.join(' ')).not.toContain('=80');
      }
      expect(coverageStack(project, choiceOf(project, hooks[0]).hook)?.minimum).toBe(90);
    }
  });

  test('two projects of a stack have their own minimum', async () => {
    const {projects} = await setup({'api/pyproject.toml': '', 'worker/pyproject.toml': ''});
    for (const project of projects) changeLevel(project, 'strict');
    setCoverage(projects[1], choiceOf(projects[1], 'tests-python'), '90');
    expect(choiceOf(projects[2], 'tests-python').hook.args).toContain('--cov-fail-under=80');
  });

  test('a minimum kept in the project, or a value that is no percentage, is refused', async () => {
    const go = await open({'go.mod': ''});
    expect(() => setCoverage(go, choiceOf(go, 'tests-go'), '90')).toThrow('.testcoverage.yml');
    const python = await open({'pyproject.toml': ''});
    for (const value of ['101', '-1', '9.5', '']) expect(() => setCoverage(python, choiceOf(python, 'tests-python'), value)).toThrow('0 to 100');
    expect(() => setCoverage(python, choiceOf(python, 'ruff-check'), '90')).toThrow('no minimum coverage');
  });

  test.each([
    ['python', 'ruff-check', '0.17.1', 'ruff==0.17.1'],
    ['node', 'knip', '6.0.0', 'knip@6.0.0'],
    ['node, with a scope', 'biome-lint', 'v2.0.1', '@biomejs/biome@2.0.1'],
    ['go', 'gitleaks', '8.0.0', 'github.com/zricethezav/gitleaks/v8@v8.0.0'],
    ['rust', 'typos-src', '1.2.3', 'cli:typos-cli:1.2.3'],
  ])('a tool of %s is fixed at one version', async (_language, id, version, dependency) => {
    const project = await open({'notes.txt': ''});
    const choice = {source: 'catalog' as const, hook: {id}, selected: true};
    project.choices = [choice];
    const original = toolOf(project, choice)?.version as string;
    setToolVersion(project, choice, version);
    expect(choice.hook).toEqual({id, additional_dependencies: [dependency]});
    expect(toolOf(project, choice)?.version).toBe(version.replace(/^v/, ''));
    setToolVersion(project, choice, original);
    expect(choice.hook).toEqual({id});
  });

  test('hooks that share a tool change together', async () => {
    const project = await open({'pyproject.toml': '', 'uv.lock': ''});
    expect(setToolVersion(project, choiceOf(project, 'ruff-check'), '0.17.1')).toEqual(['ruff-format', 'ruff-check']);
    expect(choiceOf(project, 'ruff-format').hook.additional_dependencies).toEqual(['ruff==0.17.1']);
    for (const value of ['>=0.17', '0.17.*', 'latest', '', '1.0 || 2']) {
      expect(() => setToolVersion(project, choiceOf(project, 'ruff-check'), value)).toThrow('not an exact version');
    }
    expect(toolOf(project, choiceOf(project, 'tests-python'))).toBeUndefined();
  });

  test('arguments are split and joined as in a shell', () => {
    expect(splitArgs(`--a "b c" 'd "e' f\\ g "" C:\\x`)).toEqual(['--a', 'b c', 'd "e', 'f g', '', 'C:\\x']);
    for (const args of [['a b', '"', "it's", '', '\\', '--x=1'], []]) expect(splitArgs(joinArgs(args))).toEqual(args);
    expect(() => splitArgs('"open')).toThrow('unclosed');
  });

  test('ignored files must be a pattern, and everything can be restored', async () => {
    const project = await open({'pyproject.toml': ''});
    const choice = choiceOf(project, 'ruff-check');
    const original = structuredClone(choice.hook);
    setExclude(choice, '(?x)^(\n  a/ # generated\n)');
    expect(() => setExclude(choice, '(')).toThrow('not valid');
    expect(choice.hook.exclude).toContain('generated');
    setArgs(choice, ['--fix']);
    setStage(project, choice, 'pre-push');
    resetHook(project, choice);
    expect(choice.hook).toEqual(original);
  });
});

test('a plan is written as it was shown', async () => {
  const root = repository({'api/go.mod': ''});
  const changes = planChanges(await setupOf(root, address));
  writeAll(root, changes);
  expect(changes.map(({path}) => path)).toEqual(['prek.toml', 'api/prek.toml']);
  expect(existsSync(join(root, 'api/prek.toml'))).toBe(true);
  expect(readIn(root, 'api/prek.toml')).not.toContain('default_install_hook_types');
  expect(planChanges(await setupOf(root, address))).toEqual([]);
});

test('a catalog can change what it detects', async () => {
  const dir = tempDir();
  git(dir, 'init', '-q');
  release(dir, REV, changedCatalog(file => file.profiles.find(({name}: {name: string}) => name === 'go').detect.push('*.go')));
  const {projects} = await setupOf(repository({'cmd/main.go': ''}), dir);
  expect(projects.map(({dir}) => dir)).toEqual(['', 'cmd']);
});
