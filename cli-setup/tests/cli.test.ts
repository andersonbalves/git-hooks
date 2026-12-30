import {execFileSync} from 'node:child_process';
import {chmodSync, existsSync, readFileSync} from 'node:fs';
import {join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {beforeEach, describe, expect, test, vi} from 'vitest';
import {REV, CATALOG, CATALOG_TEXT, catalogRepository, changedCatalog, cli, git, hooksIn, onlyPrograms, readIn, release, repository, tempDir, writeTree} from './support.ts';

/** A `prek` that accepts everything and writes down how it was called. */
const prekAt = (version: string, log = '/dev/null') => ({prek: `[ "$1" = --version ] && echo "prek ${version}" || echo "$@" >> ${log}`});
const TOOLS = {node: '', go: '', uv: '', npm: '', npx: '', python3: ''};

let address: string;
beforeEach(() => {
  address = catalogRepository();
  vi.stubEnv('GIT_HOOKS_CATALOG', '');
  onlyPrograms({...prekAt('0.6.2'), ...TOOLS});
});

describe('init', () => {
  test('configures each project, with the push hooks installed from the root', async () => {
    const log = join(tempDir(), 'log');
    onlyPrograms({...prekAt('0.6.2', log), ...TOOLS});
    const root = repository({'api/pyproject.toml': '', 'web/package.json': '{}', 'web/ui/package.json': '{}', 'deploy/Dockerfile': ''});
    const {code, out} = await cli(root, address, 'init', '--level', 'light', '--yes');
    expect(code).toBe(0);
    expect(out).toContain('api: python (api/pyproject.toml)');
    expect(out).toContain('left out, covered by web');
    expect(out).toContain('docker (deploy/Dockerfile): hadolint');
    expect(hooksIn(root, 'api/prek.toml')).toEqual(['ruff-format']);
    expect(hooksIn(root, 'web/prek.toml')).toEqual(['biome-format']);
    expect(existsSync(join(root, 'web/ui/prek.toml'))).toBe(false);
    for (const path of ['prek.toml', 'api/prek.toml']) expect(readIn(root, path)).toContain(`rev = "${REV}"`);
    expect(readFileSync(log, 'utf8')).toMatch(/validate-config .*\n[\s\S]*install\n$/);

    // A push hook of one project makes the root install that type.
    expect(readIn(root, 'prek.toml')).toContain('default_install_hook_types = ["pre-commit"]');
    await cli(root, address, 'add', 'api:tests-python', '--yes');
    expect(readIn(root, 'prek.toml')).toContain('"pre-push"');
    expect(readIn(root, 'api/prek.toml')).not.toContain('default_install_hook_types');
  });

  test('the contents of a new configuration', async () => {
    const root = repository({'go.mod': ''});
    await cli(root, address, 'init', '--yes', '--format', 'yaml');
    const text = readIn(root, '.pre-commit-config.yaml');
    expect(text.startsWith(`minimum_prek_version: ${CATALOG.minimumPrekVersion}
default_install_hook_types: [pre-commit, commit-msg, pre-push]
default_stages: [pre-commit]
default_language_version: {golang: system, python: system}
`)).toBe(true);
    expect(existsSync(join(root, 'prek.toml'))).toBe(false);
  });

  test('questions follow the level', async () => {
    const root = repository({'pyproject.toml': ''});
    const question = 'Which coverage percentage';
    expect((await cli(root, address, 'init', '--dry-run')).out).not.toContain(question);
    expect((await cli(root, address, 'init', '--dry-run', '--level', 'strict')).out).toContain(question);
    expect(existsSync(join(root, 'prek.toml'))).toBe(false);
  });

  test('only the projects asked for', async () => {
    const root = repository({'api/pyproject.toml': '', 'web/package.json': '{}', 'web/ui/package.json': '{}'});
    expect((await cli(root, address, 'init', '--project', 'nope', '--yes')).code).toBe(2);
    expect((await cli(root, address, 'init', '--project', './web/ui/', '--yes')).code).toBe(0);
    expect(['prek.toml', 'web/ui/prek.toml', 'web/prek.toml', 'api/prek.toml'].map(path => existsSync(join(root, path)))).toEqual([true, true, false, false]);
  });

  test('keeps an existing file, and refuses to start twice', async () => {
    const root = repository({'.pre-commit-config.yaml': '# mine\nrepos:\n  - repo: https://other\n    rev: v1\n    hooks:\n      - id: theirs\n', 'api/go.mod': ''});
    expect((await cli(root, address, 'init', '--yes')).code).toBe(0);
    expect(readIn(root, '.pre-commit-config.yaml')).toMatch(/^# mine\n[\s\S]*- id: theirs\n/);
    expect(existsSync(join(root, 'prek.toml'))).toBe(false);
    expect(existsSync(join(root, 'api/.pre-commit-config.yaml'))).toBe(true);
    const again = await cli(root, address, 'init', '--yes');
    expect([again.code, again.err]).toEqual([1, expect.stringMatching(/git-hooks edit.*git-hooks update/)]);
  });

  test('with both files, edits the one prek uses', async () => {
    const root = repository({'.pre-commit-config.yaml': 'repos: []\n', 'prek.toml': 'repos = []\n'});
    const {code, err} = await cli(root, address, 'init', '--yes');
    expect([code, err]).toEqual([0, expect.stringContaining('.pre-commit-config.yaml is ignored: prek uses prek.toml')]);
    expect(readIn(root, '.pre-commit-config.yaml')).toBe('repos: []\n');
    expect(hooksIn(root, 'prek.toml')).toContain('gitleaks');
  });

  test('an unreadable file is named and left alone', async () => {
    const root = repository({'.pre-commit-config.yaml': 'repos: [\n'});
    const {code, err} = await cli(root, address, 'init', '--yes');
    expect([code, err]).toEqual([1, expect.stringContaining('.pre-commit-config.yaml cannot be read')]);
    expect(readIn(root, '.pre-commit-config.yaml')).toBe('repos: [\n');
  });

  test('a file that cannot be written leaves the others as they were', async () => {
    const root = repository({'api/go.mod': '', 'prek.toml': 'repos = []\n'});
    chmodSync(join(root, 'api'), 0o555);
    const {code, err} = await cli(root, address, 'init', '--yes');
    chmodSync(join(root, 'api'), 0o755);
    expect([code, err]).toEqual([1, expect.stringContaining('every file was left as it was')]);
    expect(readIn(root, 'prek.toml')).toBe('repos = []\n');
  });

  test('without prek, or with an old one, writes and says what to do', async () => {
    onlyPrograms(TOOLS);
    const missing = await cli(repository(), address, 'init', '--yes');
    expect([missing.code, missing.out]).toEqual([0, expect.stringMatching(/created prek\.toml\n.*not installed.*install it.*prek install/)]);
    const log = join(tempDir(), 'log');
    onlyPrograms({...TOOLS, ...prekAt('0.5.9', log)});
    const old = await cli(repository(), address, 'init', '--yes');
    expect(old.out).toContain(`prek 0.5.9 is older than ${CATALOG.minimumPrekVersion}`);
    expect(existsSync(log)).toBe(false);
  });

  test('what prek refuses is not written', async () => {
    onlyPrograms({...TOOLS, prek: '[ "$1" = --version ] && echo "prek 9.0.0" && exit; echo "bad $2" >&2; exit 1'});
    const root = repository();
    const {code, err} = await cli(root, address, 'init', '--yes');
    expect([code, err]).toEqual([1, expect.stringContaining('prek does not accept the new prek.toml, so nothing was written: bad prek.toml')]);
    expect(existsSync(join(root, 'prek.toml'))).toBe(false);
  });
});

describe('add, remove and edit', () => {
  test('change only what was asked', async () => {
    const root = repository({'api/pyproject.toml': ''});
    await cli(root, address, 'init', '--yes');
    const before = readIn(root, 'prek.toml');
    expect((await cli(root, address, 'add', 'api:typos', 'hadolint', '--yes')).code).toBe(0);
    expect(hooksIn(root, 'api/prek.toml')).toContain('typos');
    expect(readIn(root, 'prek.toml')).toContain('  { id = "hadolint" },\n');
    expect((await cli(root, address, 'remove', 'api:typos', 'hadolint', '--yes')).code).toBe(0);
    expect(readIn(root, 'prek.toml')).toBe(before);
    const nothing = await cli(root, address, 'add', 'gitleaks', '--yes');
    expect([nothing.code, nothing.out]).toEqual([0, 'nothing to change\n']);
  });

  test('a new runtime comes from the system too', async () => {
    const root = repository();
    await cli(root, address, 'init', '--yes');
    await cli(root, address, 'add', 'prettier', '--yes');
    expect(readIn(root, 'prek.toml')).toMatch(/default_language_version = \{.*node = "system"/);
  });

  test('adding to a repository without a configuration adds nothing else', async () => {
    const root = repository({'api/pyproject.toml': ''});
    expect((await cli(root, address, 'add', 'gitleaks', '--yes')).code).toBe(0);
    expect(hooksIn(root, 'prek.toml')).toEqual(['gitleaks']);
    expect(existsSync(join(root, 'api/prek.toml'))).toBe(false);
    await cli(root, address, 'add', 'api:ruff-check', '--yes');
    expect(hooksIn(root, 'api/prek.toml')).toEqual(['ruff-check']);
    expect(hooksIn(root, 'prek.toml')).toEqual(['gitleaks']);
  });

  test('misused, exit with code 2 and write nothing', async () => {
    const root = repository({'pyproject.toml': ''});
    await cli(root, address, 'init', '--yes');
    const before = readIn(root, 'prek.toml');
    const cases: [string[], string][] = [
      [['add', 'ruf-check', '--yes'], 'did you mean ruff-check'],
      [['add', 'typos'], '--yes'],
      [['add', 'nope:typos', '--yes'], 'not a project'],
      [['remove', 'typos', '--yes'], 'not configured'],
      [['edit', 'gitleaks', '--stage', 'pre-push', '--yes'], 'not approved'],
      [['edit', 'gitleaks', '--yes'], 'say what to change'],
      [['edit', '--yes'], '--level'],
      [['edit', 'gitleaks', '--level', 'light', '--yes'], '--level'],
      [['edit', 'gitleaks', '--exclude', '(', '--yes'], 'not valid'],
      [['init', '--level', 'huge'], 'huge'],
      [['nonsense'], ''],
    ];
    for (const [args, message] of cases) {
      const {code, err} = await cli(root, address, ...args);
      expect([args, code, err]).toEqual([args, 2, expect.stringContaining(message)]);
    }
    expect(readIn(root, 'prek.toml')).toBe(before);
    expect((await cli(root, undefined, 'doctor')).err).toMatch(/--catalog.*GIT_HOOKS_CATALOG/);
    expect((await cli(root, address)).err).toMatch(/needs a terminal.*init.*edit/);
    expect((await cli(repository(), address, 'remove', 'x')).err).toContain('git-hooks init');
  });

  test('the same id twice needs an alias', async () => {
    const root = repository({'pyproject.toml': '', 'package.json': '{}'});
    await cli(root, address, 'init', '--yes');
    const {code, err} = await cli(root, address, 'edit', 'task-run', '--stage', 'pre-commit', '--yes');
    expect([code, err]).toEqual([2, expect.stringContaining('tests-python, tests-node')]);
  });

  test('every setting of a hook, and back', async () => {
    const root = repository({'api/pyproject.toml': ''});
    await cli(root, address, 'init', '--yes');
    const before = readIn(root, 'api/prek.toml');
    const {code, err} = await cli(root, address, 'edit', 'api:ruff-check', '--stage', 'pre-push', '--tool-version', '0.17.1', '--exclude', '^gen/', '--yes', '--', '--fix', 'a b');
    expect([code, err]).toEqual([0, expect.stringContaining('ruff-format, ruff-check: at 0.17.1 from now on')]);
    expect(readIn(root, 'api/prek.toml')).toMatch(/id = "ruff-check", args = \[ ?"--fix", "a b" ?\]/);
    expect(readIn(root, 'api/prek.toml')).toMatch(/stages = \[ ?"pre-push" ?\]/);
    await cli(root, address, 'edit', 'api:ruff-check', '--reset', '--yes');
    await cli(root, address, 'edit', 'api:ruff-format', '--reset', '--yes');
    expect(hooksIn(root, 'api/prek.toml')).toEqual(['ruff-format', 'ruff-check', 'tests-python']);
    expect(readIn(root, 'api/prek.toml').replace(/\[ | \]/g, text => text.trim())).toBe(before);
  });

  test('a stage set by hand is kept', async () => {
    const root = repository();
    await cli(root, address, 'init', '--yes');
    writeTree(root, {'prek.toml': readIn(root, 'prek.toml').replace('{ id = "gitleaks" }', '{ id = "gitleaks", stages = ["pre-push"] }')});
    await cli(root, address, 'edit', 'gitleaks', '--exclude', 'x', '--yes');
    expect(readIn(root, 'prek.toml')).toContain('{ id = "gitleaks", stages = ["pre-push"], exclude = "x" }');
  });

  test('a detected project can be configured later, at a level', async () => {
    const root = repository();
    await cli(root, address, 'init', '--yes');
    writeTree(root, {'worker/pyproject.toml': ''});
    expect((await cli(root, address, 'edit', '--level', 'light', '--project', 'worker', '--yes')).code).toBe(0);
    expect(hooksIn(root, 'worker/prek.toml')).toEqual(['ruff-format']);
  });
});

describe('update', () => {
  const NEXT = 'v2026.12.21.10';
  // biome-ignore lint: any part of the JSON.
  const profile = (file: any, name: string) => file.profiles.find((item: {name: string}) => item.name === name);
  const later = (): string =>
    changedCatalog(file => {
      file.hooks = file.hooks.filter(({id}: {id: string}) => id !== 'hadolint');
      file.hooks.find(({id}: {id: string}) => id === 'ruff-check').additional_dependencies = ['ruff==9.9.9'];
      const python = profile(file, 'python');
      python.hooks.find(({hook}: {hook: {id: string}}) => hook.id === 'ruff-check').hook.args = ['--new'];
      python.hooks.push({...python.hooks[0], level: 'default', summary: 'Checks more', hook: {id: 'vulture'}});
    });

  const configured = async () => {
    const root = repository({'pyproject.toml': '', 'api/pyproject.toml': '', 'web/package.json': '{}'});
    await cli(root, address, 'init', '--yes', '--project', 'api');
    return root;
  };

  test('moves every project, follows recommendations and suggests only what is new', async () => {
    const root = await configured();
    await cli(root, address, 'edit', 'api:ruff-check', '--yes', '--', '--mine');
    await cli(root, address, 'edit', 'api:ruff-format', '--tool-version', '0.1.2', '--yes');
    await cli(root, address, 'remove', 'typos', 'uv-lock', '--yes');
    release(address, NEXT, later());
    const {code, out, err} = await cli(root, address, 'update', '--yes');
    expect([code, err]).toEqual([0, '']);
    for (const path of ['prek.toml', 'api/prek.toml']) expect(readIn(root, path)).toContain(`rev = "${NEXT}"`);
    // Untouched: the recommendation. Adjusted: the user's, and a note.
    expect(readIn(root, 'prek.toml')).toMatch(/id = "ruff-check", args = \[ ?"--new" ?\]/);
    expect(readIn(root, 'api/prek.toml')).toContain('"--mine"');
    expect(out).toMatch(/api:ruff-check: keeps your changes; the recommendation is now .*--new/);
    expect(out).toMatch(/api:ruff-check: ruff stays at 0\.1\.2, .*9\.9\.9/);
    expect(out).toContain('  - vulture: new in the `default` level');
    expect(out).not.toContain('typos: new');
    expect(hooksIn(root, 'prek.toml')).not.toContain('vulture');
    expect(out).toContain('web: configure it with `git-hooks edit --level default --project web`');

    const again = await cli(root, address, 'update');
    expect([again.code, again.out]).toEqual([0, expect.stringContaining(`already at ${NEXT}`)]);
  });

  test('a hook that is gone needs a decision', async () => {
    const root = await configured();
    await cli(root, address, 'add', 'hadolint', '--yes');
    const before = readIn(root, 'prek.toml');
    release(address, NEXT, later());
    const {code, err} = await cli(root, address, 'update', '--yes');
    expect([code, err]).toEqual([1, expect.stringMatching(/no longer has hadolint.*--drop-missing/)]);
    expect(readIn(root, 'prek.toml')).toBe(before);
    expect((await cli(root, address, 'update', '--yes', '--drop-missing')).out).toContain('- hadolint');
    expect(hooksIn(root, 'prek.toml')).not.toContain('hadolint');
  });

  test('projects at different releases end at the same one', async () => {
    const root = await configured();
    release(address, 'v2026.12.21.4', CATALOG_TEXT);
    writeTree(root, {'api/prek.toml': readIn(root, 'api/prek.toml').replace(REV, 'v2026.12.21.4')});
    expect((await cli(root, address, 'update', '--yes')).code).toBe(0);
    for (const path of ['prek.toml', 'api/prek.toml']) expect(readIn(root, path)).toContain('v2026.12.21.4');
  });

  test('from a release that publishes no hooks catalog', async () => {
    const dir = tempDir();
    git(dir, 'init', '-q');
    release(dir, REV);
    release(dir, NEXT, CATALOG_TEXT);
    const root = repository({'.pre-commit-config.yaml': `repos:\n  - repo: ${dir}\n    rev: ${REV}\n    hooks:\n      - id: typos\n`});
    expect((await cli(root, dir, 'add', 'gitleaks', '--yes')).err).toContain(`revision ${REV} of the catalog does not publish`);
    const {code, out} = await cli(root, dir, 'update', '--yes');
    expect([code, out]).toEqual([0, expect.stringContaining('new hooks cannot be compared')]);
    expect(readIn(root, '.pre-commit-config.yaml')).toBe(`repos:\n  - repo: ${dir}\n    rev: ${NEXT}\n    hooks:\n      - id: typos\n`);
  });

  test('an unreachable catalog fails with the message of Git', async () => {
    const {code, err} = await cli(repository(), `file://${tempDir()}/gone`, 'init', '--yes');
    expect([code, err]).toEqual([1, expect.stringMatching(/git ls-remote failed: .*gone/s)]);
  });

  test('an update without the catalog fails with the message of Git', async () => {
    const gone = `file://${tempDir()}/gone`;
    const text = `[[repos]]\nrepo = "${gone}"\nrev = "${REV}"\nhooks = [{ id = "gitleaks" }]\n`;
    const root = repository({'prek.toml': text});
    const {code, err} = await cli(root, gone, 'update', '--yes');
    expect([code, err]).toEqual([1, expect.stringMatching(/git fetch failed: .*gone/s)]);
    expect(readIn(root, 'prek.toml')).toBe(text);
  });

  test('a moving revision is written as its commit', async () => {
    const root = repository();
    await cli(root, address, '--rev', 'HEAD', 'init', '--yes');
    expect(readIn(root, 'prek.toml')).toContain(`rev = "${git(address, 'rev-parse', 'HEAD')}"`);
    expect((await cli(root, address, '--rev', 'HEAD', 'add', 'shellcheck', '--yes')).code).toBe(0);
    expect((await cli(root, address, '--rev', REV, 'add', 'hadolint', '--yes')).err).toContain(`update --rev ${REV}`);
  });
});

describe('doctor', () => {
  test('passes when everything is there and says nothing of unused runtimes', async () => {
    const root = repository();
    await cli(root, address, 'init', '--yes');
    const {code, out} = await cli(root, address, 'doctor');
    expect([code, out]).toEqual([0, expect.stringContaining('ok       prek 0.6.2')]);
    expect(out).not.toContain('Node');
  });

  test('names who needs what is missing, without writing', async () => {
    const root = repository({'svc/pom.xml': '<project>\n</project>\n'});
    await cli(root, address, 'init', '--yes');
    onlyPrograms({...prekAt('0.6.2'), python3: ''});
    const {code, out} = await cli(root, address, 'doctor');
    expect(code).toBe(1);
    expect(out).toContain('missing  Go is missing: gitleaks needs it');
    expect(out).toContain('missing  ./mvnw in svc is missing: svc:format-maven, svc:tests-maven need it');
    writeTree(root, {'svc/mvnw': '#!/bin/sh\n'});
    chmodSync(join(root, 'svc/mvnw'), 0o755);
    expect((await cli(root, address, 'doctor')).out).toContain('ok       ./mvnw in svc');
  });

  test('the review warns about it too', async () => {
    onlyPrograms({...prekAt('0.6.2'), python3: ''});
    expect((await cli(repository(), address, 'init', '--dry-run')).out).toContain('Go is missing: gitleaks needs it');
  });

  test('the default stages of the file count, and a new hook gets its own', async () => {
    const root = repository({'.pre-commit-config.yaml': `default_stages: [pre-push]\nrepos:\n  - repo: ${address}\n    rev: ${REV}\n    hooks:\n      - id: gitleaks\n`});
    const {code, out} = await cli(root, address, 'doctor');
    expect([code, out]).toEqual([1, expect.stringContaining('gitleaks never runs: add "pre-push"')]);
    // The way back to a stage where it checks something.
    await cli(root, address, 'edit', 'gitleaks', '--reset', '--yes');
    await cli(root, address, 'add', 'shellcheck', '--yes');
    expect(readIn(root, '.pre-commit-config.yaml')).toMatch(/- id: gitleaks\n +stages: \[pre-commit\]\n +- id: shellcheck\n +stages: \[pre-commit\]\n$/);
    expect(readIn(root, '.pre-commit-config.yaml')).not.toContain('default_install_hook_types');
    expect((await cli(root, address, 'doctor')).code).toBe(0);
  });

  test('names hooks in a type that only a project declares', async () => {
    const root = repository({'api/pyproject.toml': ''});
    await cli(root, address, 'init', '--level', 'light', '--yes');
    const text = readIn(root, 'api/prek.toml').replace('hooks = [', 'hooks = [\n  { id = "knip" },');
    writeTree(root, {'api/prek.toml': `default_install_hook_types = ["pre-push"]\n${text}`});
    const {code, out} = await cli(root, address, 'doctor');
    expect([code, out]).toEqual([1, expect.stringContaining('api:knip never runs: add "pre-push" to default_install_hook_types in prek.toml')]);
  });
});

test('the launcher answers --help', () => {
  vi.unstubAllEnvs();
  const bin = fileURLToPath(new URL('../bin/git-hooks.mjs', import.meta.url));
  expect(execFileSync(process.execPath, [bin, '--help'], {encoding: 'utf8'})).toContain('Usage: git-hooks');
});
