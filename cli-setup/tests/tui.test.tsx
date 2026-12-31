import {rmSync} from 'node:fs';
import {stripVTControlCharacters} from 'node:util';
import {renderToString} from 'ink';
import {beforeEach, describe, expect, test, vi} from 'vitest';
import {planChanges, type Setup} from '../src/app/setup.ts';
import {newerRelease} from '../src/app/update.ts';
import {parseCatalog} from '../src/domain/catalog.ts';
import {Frame, openWizard} from '../src/tui/run.tsx';
import {Wizard} from '../src/tui/wizard.ts';
import {catalogRepository, changedCatalog, cli, onlyPrograms, release, repository, setupOf, writeTree} from './support.ts';

let address: string;
beforeEach(() => {
  address = catalogRepository();
  onlyPrograms({prek: 'echo prek 0.6.2', python3: '', go: ''});
});

const draw = (wizard: Wizard, rows = 24) => renderToString(<Frame view={wizard.view()} notice={wizard.notice} columns={80} rows={rows} />, {columns: 80});
const shown = (wizard: Wizard, rows?: number) => stripVTControlCharacters(draw(wizard, rows));

async function press(wizard: Wizard, ...keys: string[]): Promise<void> {
  for (const key of keys) await wizard.press(key);
}

async function open(files: Record<string, string>): Promise<Wizard> {
  return new Wizard(await setupOf(repository(files), address));
}

/** Moves to the row that shows a text. */
async function moveTo(wizard: Wizard, text: string): Promise<void> {
  await press(wizard, ...Array(20).fill('pageup'));
  for (let i = 0; i < 300; i++) {
    const {body, focus} = wizard.view();
    const line = body.find(({accent}) => accent) ?? body[focus];
    if (line.text.startsWith('> ') && line.text.includes(text)) return;
    await press(wizard, 'down');
  }
  throw new Error(`no row with ${text}`);
}

describe('a repository without a configuration', () => {
  test('goes through level, hooks and review', async () => {
    const wizard = await open({'pyproject.toml': ''});
    expect(shown(wizard)).toContain('> default');
    await press(wizard, 'enter');
    expect(shown(wizard)).toMatch(/Before commit\n\s+> \[x\] trailing-whitespace\s+Removes spaces/);
    await press(wizard, 'enter');
    expect(shown(wizard)).toContain('git-hooks: review');
    expect(shown(wizard, 90)).toContain('New file: prek.toml');
    expect(wizard.outcome).toBeUndefined();
    await press(wizard, 'enter');
    expect(wizard.outcome).toBe('write');
  });

  test('going back keeps the selection, and leaving writes nothing', async () => {
    const wizard = await open({'pyproject.toml': ''});
    await press(wizard, 'enter');
    await moveTo(wizard, 'gitleaks');
    await press(wizard, ' ', 'enter', 'escape');
    expect(shown(wizard, 60)).toContain('[ ] gitleaks');
    await press(wizard, 'escape', 'escape');
    expect(wizard.outcome).toBe('cancel');
  });

  test('every screen fits 80x24 and shows its keys', async () => {
    const wizard = await open({'pyproject.toml': '', 'api/go.mod': ''});
    const screens = [[], ['down', 'enter'], ['e'], ['down', 'e'], ['escape', '/', 'r', 'enter'], ['escape', 'escape', 'enter']];
    for (const keys of screens) {
      await press(wizard, ...keys);
      const lines = shown(wizard).split('\n');
      expect(lines.length).toBeLessThan(24);
      expect(Math.max(...lines.map(line => line.length))).toBeLessThanOrEqual(80);
      expect(lines.slice(-3).join(' ')).toMatch(/enter .*esc /);
    }
  });

  test('long lists scroll with the cursor', async () => {
    const wizard = await open({'pyproject.toml': ''});
    await press(wizard, 'enter');
    expect(shown(wizard)).not.toContain('tests-python');
    await moveTo(wizard, 'tests-python');
    expect(shown(wizard)).toMatch(/> \[x\] tests-python/);
  });

  test('says what goes to the build, and what to paste when it cannot', async () => {
    const wizard = await open({'build.gradle': '', 'pom.xml': '<project/>'});
    await press(wizard, 'enter');
    expect(shown(wizard, 120)).toMatch(/\[x\] format-gradle +\(adds Spotless\)/);
    expect(shown(wizard, 120)).toMatch(/\[ \] lint-pmd-gradle +\(adds PMD to the build\)/);
    await press(wizard, 'enter');
    const review = shown(wizard, 120);
    expect(review).toContain('format-maven was left out');
    expect(review).toContain('            <artifactId>spotless-maven-plugin</artifactId>');
    expect(review).toContain('New file: gradle/git-hooks.gradle');
  });

  test('questions are never cut', async () => {
    const wizard = await open({'pom.xml': '<project>\n</project>\n'});
    await press(wizard, 'down', 'enter', 'enter');
    expect(shown(wizard, 120).replace(/\s+/g, ' ')).toContain('list the jacoco.xml of each module in diff-coverage and its folders in --src-roots.');
  });

  test('NO_COLOR leaves no escape, and the text still tells the state', async () => {
    const wizard = await open({'pyproject.toml': ''});
    await press(wizard, 'enter');
    vi.stubEnv('NO_COLOR', '1');
    expect(draw(wizard)).toBe(shown(wizard));
    expect(shown(wizard)).toContain('> [x] trailing-whitespace');
  });
});

describe('the hooks screen', () => {
  test('search reaches every hook of the catalog', async () => {
    const wizard = await open({'pyproject.toml': ''});
    await press(wizard, 'enter', '/', ...'shellch');
    expect(shown(wizard)).toMatch(/Search: shellch_[\s\S]*> \[ \] shellcheck/);
    await press(wizard, ' ');
    expect(shown(wizard)).toContain('> [x] shellcheck');
    await press(wizard, 'enter', 'escape');
    expect(shown(wizard, 60)).toContain('[x] shellcheck');
    await press(wizard, '/', ...'zzzz');
    expect(shown(wizard)).toContain('No hook matches');
  });

  test('a category with files opens its hooks', async () => {
    const wizard = await open({'deploy/Dockerfile': ''});
    await press(wizard, 'enter');
    expect(shown(wizard, 60)).toMatch(/Also for this project\n\s+docker\s+1 hook, deploy\/Dockerfile/);
    await moveTo(wizard, 'docker');
    await press(wizard, 'enter', ' ', 'escape');
    expect(shown(wizard, 60)).toContain('[x] hadolint');
    expect(shown(wizard, 60)).not.toContain('Also for this project');
  });

  test('the reason and the level of what is not selected', async () => {
    const wizard = await open({'pyproject.toml': ''});
    await press(wizard, 'enter');
    expect(shown(wizard, 60)).toContain('[ ] uv-lock                  (needs uv.lock)');
    expect(shown(wizard, 60)).toContain('[ ] typos                    (strict)');
  });
});

describe('several projects', () => {
  test('an index takes the place of the hooks', async () => {
    const wizard = await open({'api/pyproject.toml': '', 'web/package.json': '{}', 'web/ui/package.json': '{}'});
    await press(wizard, 'enter');
    expect(shown(wizard)).toMatch(/> \[x\] whole repository.*\n\s+\[x\] api\s+python.*\n\s+\[x\] web\s+node.*\n\s+\[ \] web\/ui\s+node\s+covered by web/);
    await press(wizard, ' ');
    expect(wizard.notice).toContain('always has a configuration');
    await moveTo(wizard, 'web/ui');
    await press(wizard, ' ', 'e');
    expect(shown(wizard)).toContain('git-hooks: web/ui');
    await press(wizard, 'enter');
    await moveTo(wizard, 'api');
    await press(wizard, ' ', 'enter');
    expect(planChanges(wizard.setup).map(({path}) => path)).toEqual(['prek.toml', 'web/prek.toml', 'web/ui/prek.toml']);
  });
});

describe('the settings of a hook', () => {
  const settingsOf = async (files: Record<string, string>, hook: string) => {
    const wizard = await open(files);
    await press(wizard, 'down', 'enter');
    await moveTo(wizard, hook);
    await press(wizard, 'e');
    return wizard;
  };

  test('show only what applies', async () => {
    const tests = shown(await settingsOf({'pyproject.toml': ''}, 'tests-python'));
    expect(tests).toContain('(x) Before push, suggested');
    expect(tests).toContain('80%, for every python hook here');
    expect(tests).not.toContain('Tool version');
    expect(tests).not.toContain('Restore');
    const gitleaks = shown(await settingsOf({}, 'gitleaks'));
    expect(gitleaks).toContain('Before commit (fixed)');
    expect(gitleaks).toContain('Tool version');
    expect(gitleaks).not.toContain('coverage');
    expect(shown(await settingsOf({'go.mod': '', '.testcoverage.yml': ''}, 'go-test-coverage'))).toContain('change it in .testcoverage.yml');
  });

  test('change, mark as adjusted and restore', async () => {
    const wizard = await settingsOf({'pyproject.toml': ''}, 'tests-python');
    await moveTo(wizard, 'Minimum coverage');
    await press(wizard, ' ', 'backspace', 'backspace', ...'101', 'enter');
    expect(wizard.notice).toContain('0 to 100');
    expect(shown(wizard)).toContain('101_');
    await press(wizard, 'backspace', 'enter');
    expect(shown(wizard)).toContain('10%, for every python hook here');
    expect(shown(wizard)).toContain('adjusted');
    await press(wizard, 'escape');
    expect(shown(wizard, 60)).toMatch(/> \[x\] tests-python\s+\(adjusted\)/);
    expect(shown(wizard, 60)).toMatch(/\[x\] diff-coverage-python\s+\(adjusted\)/);
    await press(wizard, 'e');
    await moveTo(wizard, 'Restore');
    await press(wizard, ' ');
    expect(shown(wizard)).toContain('80%');
  });

  test('escape while typing keeps the value and the selection', async () => {
    const wizard = await settingsOf({'pyproject.toml': ''}, 'ruff-check');
    await moveTo(wizard, 'Arguments');
    await press(wizard, ' ', ...' x', 'escape');
    expect(shown(wizard)).toContain('--fix --exit-non-zero-on-fix\n');
    await press(wizard, 'escape');
    expect(shown(wizard, 60)).toMatch(/> \[x\] ruff-check\s+Finds/);
  });

  test('a stage set by hand has a warning', async () => {
    const root = repository();
    await cli(root, address, 'init', '--yes');
    const setup = await setupOf(root, address);
    const choice = setup.projects[0].choices.find(({hook}) => hook.id === 'gitleaks');
    if (choice) choice.hook = {id: 'gitleaks', stages: ['pre-push']};
    const wizard = new Wizard(setup);
    await moveTo(wizard, 'gitleaks');
    expect(shown(wizard, 60)).toContain('(stage not approved)');
    await press(wizard, 'e');
    expect(shown(wizard)).toContain('Warning: pre-push is not approved');
  });
});

describe('a configured repository', () => {
  const NEXT = 'v2026.12.21.10';
  const configured = async (...extra: string[]): Promise<Setup> => {
    const root = repository({'pyproject.toml': ''});
    await cli(root, address, 'init', '--yes');
    if (extra.length > 0) await cli(root, address, 'add', ...extra, '--yes');
    return setupOf(root, address);
  };
  const LATER = changedCatalog(file => {
    file.hooks = file.hooks.filter(({id}: {id: string}) => id !== 'hadolint');
    const base = file.profiles[0];
    base.hooks.push({...base.hooks[0], source: 'catalog', summary: 'Finds dead code', hook: {id: 'vulture'}});
  });
  const NEWER_RUFF = changedCatalog(file => {
    file.hooks = file.hooks.filter(({id}: {id: string}) => id !== 'hadolint');
    for (const hook of file.hooks) if (hook.id.startsWith('ruff-')) hook.additional_dependencies = ['ruff==9.9.9'];
    for (const {hooks} of file.profiles) for (const {hook} of hooks) if (hook.id === 'ruff-check') hook.args = ['--new'];
  });
  const offer = () => ({rev: NEXT, catalog: parseCatalog(LATER)});

  test('opens at the hooks, with nothing to write', async () => {
    const wizard = new Wizard(await configured());
    expect(shown(wizard)).toContain('[x] trailing-whitespace');
    await press(wizard, 'enter');
    expect(shown(wizard)).toContain('Nothing to change.');
    await press(wizard, 'enter');
    expect(wizard.outcome).toBe('cancel');
  });

  test('a newer release is offered in one line and can be ignored', async () => {
    const setup = await configured();
    expect(await newerRelease(setup)).toBeUndefined();
    release(address, NEXT, LATER);
    expect(await newerRelease(setup)).toBe(NEXT);
    const wizard = new Wizard(setup, offer());
    expect(shown(wizard)).toContain(`${NEXT} is available: press u to update`);
    // Too many keys for one row: a key stays with what it does.
    expect(shown(wizard)).toMatch(/enter review\n\s+esc quit/);
    await moveTo(wizard, 'gitleaks');
    await press(wizard, ' ', 'enter');
    expect(planChanges(wizard.setup)[0].after).not.toContain(NEXT);
  });

  test('accepting it moves the release and marks what is new', async () => {
    const wizard = new Wizard(await configured(), offer());
    await press(wizard, 'u');
    expect(shown(wizard, 70)).toMatch(/\[ \] vulture\s+\(new, light\) Finds dead code/);
    expect(shown(wizard, 70)).not.toContain('press u');
    expect(planChanges(wizard.setup)[0].after).toContain(`rev = "${NEXT}"`);
    expect(planChanges(wizard.setup)[0].after).not.toContain('vulture');
  });

  test('a hook that is gone is removed, or the update cancelled', async () => {
    const setup = await configured('hadolint');
    const wizard = new Wizard(setup, offer());
    await press(wizard, 'u');
    expect(shown(wizard)).toMatch(/no longer has these hooks:[\s\S]*- hadolint/);
    await press(wizard, 'escape');
    expect(planChanges(wizard.setup)).toEqual([]);
    await press(wizard, 'u', 'enter');
    const [{after}] = planChanges(wizard.setup);
    expect(after).toContain(NEXT);
    expect(after).not.toContain('hadolint');
  });

  test('cancelling leaves the recommendations of the current release too', async () => {
    const wizard = new Wizard(await configured('hadolint'), {rev: NEXT, catalog: parseCatalog(NEWER_RUFF)});
    await press(wizard, 'u', 'escape');
    expect(planChanges(wizard.setup)).toEqual([]);
    await press(wizard, 'u', 'enter');
    expect(planChanges(wizard.setup)[0].after).toContain('"--new"');
  });

  test('the review lists everything an update kept', async () => {
    const setup = await configured();
    for (const id of ['ruff-check', 'ruff-format']) {
      const choice = setup.projects[0].choices.find(({hook}) => hook.id === id);
      if (choice) choice.hook = {id, args: ['--mine'], additional_dependencies: ['ruff==0.1.2']};
    }
    const wizard = new Wizard(setup, {rev: NEXT, catalog: parseCatalog(NEWER_RUFF)});
    await press(wizard, 'u');
    expect(wizard.notice).toContain('the review lists');
    await press(wizard, 'enter');
    const review = shown(wizard, 200).replace(/\s+/g, ' ');
    expect(review).toMatch(/ruff-check: keeps your changes; the recommendation is now .*--new/);
    for (const id of ['ruff-check', 'ruff-format']) expect(review).toMatch(new RegExp(`${id}: ruff stays at 0\\.1\\.2, .*9\\.9\\.9`));
  });

  test('a commit after the newest release is not offered that release', async () => {
    const root = repository();
    release(address, 'not-a-release', LATER);
    await cli(root, address, '--rev', 'HEAD', 'init', '--yes');
    expect(await newerRelease(await setupOf(root, address))).toBeUndefined();
  });

  test('without the catalog, says so and still edits', async () => {
    const setup = await configured();
    rmSync(address, {recursive: true});
    const wizard = await openWizard(setup);
    expect(wizard.notice).toContain('could not look for a newer release: git ls-remote failed');
    await moveTo(wizard, 'gitleaks');
    await press(wizard, ' ', 'enter');
    expect(shown(wizard, 60)).toMatch(/- .*gitleaks/);
  });

  test('a project added later is shown as not configured', async () => {
    const root = repository({'pyproject.toml': ''});
    await cli(root, address, 'init', '--yes');
    writeTree(root, {'worker/go.mod': ''});
    const wizard = new Wizard(await setupOf(root, address));
    expect(shown(wizard)).toMatch(/\[ \] worker\s+go\s+not configured/);
    expect(planChanges(wizard.setup)).toEqual([]);
  });

  test('changing the level keeps the rest', async () => {
    const wizard = new Wizard(await configured('shellcheck'));
    await press(wizard, 'l', 'down', 'enter');
    expect(shown(wizard, 60)).toContain('[x] typos');
    expect(shown(wizard, 60)).toContain('[x] shellcheck');
  });
});
