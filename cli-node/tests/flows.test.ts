import {existsSync} from 'node:fs';
import {join} from 'node:path';
import {describe, expect, test, vi} from 'vitest';
import {
  addMirror,
  disableMirror,
  enableMirror,
  rebuildOutputs,
  resolveRef,
  setHooksEnabled,
  uninstallMirror,
} from '../src/app/add_remove.ts';
import {
  addAndCommit,
  bumpAndCommit,
  bumpQueue,
  commitPending,
  detectSingleUnit,
  editMirrorAndCommit,
  removeAndCommit,
  syncAndCommit,
  toggleHooksAndCommit,
  undoLastCommit,
} from '../src/app/commit_flow.ts';
import {loadCatalog} from '../src/app/load.ts';
import {
  executePr,
  executeRelease,
  nextStep,
  planPr,
  planRelease,
  planUnfinishedRelease,
  releaseOverview,
} from '../src/app/release_flow.ts';
import {syncMirror} from '../src/app/sync.ts';
import {applyUpdate, planUpdate, planUpdates} from '../src/app/update.ts';
import {verify} from '../src/app/verify.ts';
import {type Catalog, findMirror, type Mirror} from '../src/domain/catalog.ts';
import {errorsOf} from '../src/domain/finding.ts';
import {calVerText} from '../src/domain/release.ts';
import {sha256} from '../src/infra/fs.ts';
import {parseLock} from '../src/infra/yaml/parse.ts';
import {
  archiveUrlOf,
  CHECK_HOOK,
  CONFIG,
  catalogFixture,
  FakeGit,
  FakeGitHub,
  MIT,
  mirrorFiles,
  pullRequest,
  readIn,
  remoteOf,
  serving,
  TAGGED_DIR,
  tempDir,
  writeTree,
} from './support.ts';

const TODAY = '2026-12-02';
const quiet = () => {};

const mirrorIn = (catalog: Catalog, slug: string) => findMirror(catalog, slug) as Mirror;
const archive = (slug: string, reference: string, hooks: string, license = MIT) => ({
  [archiveUrlOf(slug, reference)]: {
    [`x-${reference}/.pre-commit-hooks.yaml`]: hooks,
    [`x-${reference}/LICENSE`]: license,
  },
});
const upstream = () =>
  new FakeGitHub({
    commits: {'v1.1.0': '9'.repeat(40)},
    repos: {'org/tagged': {defaultBranch: 'main'}, 'org/branchy': {defaultBranch: 'main'}},
  });

describe('sync', () => {
  test('rewrites files and lock, and removes what left upstream', async () => {
    const root = tempDir();
    const {manifest, mirrors} = catalogFixture(root);
    const remote = remoteOf(serving(archive('org/tagged', 'v1.1.0', CHECK_HOOK)), upstream());
    const synced = await syncMirror(root, manifest, {...mirrors[0], reference: 'v1.1.0'}, remote);
    expect(synced).toMatchObject({
      reference: 'v1.1.0',
      written: ['sync.lock.yaml'],
      removed: ['NOTICE'],
      license: 'MIT',
      commit: '9'.repeat(40),
      branch: 'main',
    });
    expect(existsSync(join(root, TAGGED_DIR, 'NOTICE'))).toBe(false);
    const lock = parseLock(readIn(root, `${TAGGED_DIR}/sync.lock.yaml`));
    expect(lock.reference).toBe('v1.1.0');
    expect(lock.files).toEqual(
      new Map([
        ['.pre-commit-hooks.yaml', sha256(CHECK_HOOK)],
        ['LICENSE', sha256(MIT)],
      ]),
    );
  });

  test('overrides and a dead API still produce a usable lock', async () => {
    const root = tempDir();
    const {manifest, mirrors} = catalogFixture(root);
    const remote = remoteOf(serving(archive('org/branchy', 'main', CHECK_HOOK)), new FakeGitHub());
    const synced = await syncMirror(root, manifest, mirrors[1], remote, {
      commit: new Map([['org/branchy', 'ab'.repeat(20)]]),
      branch: new Map([['org/branchy', 'trunk']]),
      withoutApi: true,
    });
    expect(synced).toMatchObject({commit: 'ab'.repeat(20), branch: 'trunk'});
    const asked = await syncMirror(root, manifest, mirrors[1], remote);
    expect(asked.branch).toBe('main');
    expect(asked.notes).toHaveLength(3);
  });

  test('a failed download leaves the lock alone', async () => {
    const root = tempDir();
    const {manifest, mirrors} = catalogFixture(root);
    const before = readIn(root, `${TAGGED_DIR}/sync.lock.yaml`);
    await expect(syncMirror(root, manifest, mirrors[0], remoteOf(serving({}), upstream()))).rejects.toThrow('no archive');
    expect(readIn(root, `${TAGGED_DIR}/sync.lock.yaml`)).toBe(before);
  });
});

describe('update', () => {
  test('a plan moves the ref and every pin that tracks it', async () => {
    const root = tempDir();
    const catalog = catalogFixture(root);
    const [plan] = planUpdates(catalog, [
      {
        slug: 'org/tagged',
        kind: 'tag',
        status: {decision: 'update_available', target: 'v1.1.0', commit: '9'.repeat(40), date: '2026-11-30'},
        latest_release: null,
      },
    ]);
    expect(plan).toMatchObject({from: 'v1.0.0', to: 'v1.1.0', targetDate: '2026-11-30'});
    await applyUpdate(root, catalog, plan, remoteOf(serving(archive('org/tagged', 'v1.1.0', CHECK_HOOK)), upstream()));
    const moved = mirrorIn(loadCatalog(root), 'org/tagged');
    expect([moved.reference, moved.lock?.reference]).toEqual(['v1.1.0', 'v1.1.0']);
    expect(moved.entry.pins).toEqual(new Map([['check', 'tool==1.1.0']]));
  });
});

describe('adding and removing mirrors', () => {
  test('the newest stable tag is the default ref', async () => {
    const github = new FakeGitHub({tagNames: {'org/tool': ['v1.0.0', 'v1.2.0', 'v2.0.0-rc.1'], 'org/none': ['main']}});
    expect(await resolveRef(github, 'org/tool')).toBe('v1.2.0');
    expect(await resolveRef(github, 'org/tool', 'latest')).toBe('v1.2.0');
    expect(await resolveRef(github, 'org/tool', 'v1.0.0')).toBe('v1.0.0');
    await expect(resolveRef(github, 'org/none')).rejects.toThrow('pass `--ref`');
  });

  test('add declares and syncs, remove takes everything away', async () => {
    const root = tempDir();
    const added = {slug: 'acme/tool', category: 'shell', reference: 'v1.3.0'};
    const remote = remoteOf(serving(archive('acme/tool', 'v1.3.0', CHECK_HOOK, 'ISC License\n')), upstream());
    const original = readIn((catalogFixture(root), root), 'config/mirrors.yaml');
    expect((await addMirror(root, loadCatalog(root), added, remote)).license).toBe('ISC');
    expect(existsSync(join(root, 'pre_commit_hooks/shell/acme/tool/sync.lock.yaml'))).toBe(true);
    await expect(addMirror(root, loadCatalog(root), added, remote)).rejects.toThrow('already in');
    // The fixture exports the same hook id twice, so only the rebuild fails.
    expect(() => uninstallMirror(root, loadCatalog(root), 'acme/tool')).toThrow('the build refused');
    expect(existsSync(join(root, 'pre_commit_hooks/shell'))).toBe(false);
    expect(readIn(root, 'config/mirrors.yaml')).toBe(original);
  });

  test('a failed first sync leaves nothing behind', async () => {
    const root = tempDir();
    const catalog = catalogFixture(root);
    const before = readIn(root, 'config/mirrors.yaml');
    const added = {slug: 'acme/bad', category: 'python', reference: 'v1.0.0'};
    await expect(addMirror(root, catalog, added, remoteOf(serving({}), upstream()))).rejects.toThrow('acme/bad: ');
    expect(readIn(root, 'config/mirrors.yaml')).toBe(before);
    expect(existsSync(join(root, 'pre_commit_hooks/python/acme'))).toBe(false);
  });

  test('toggling hooks and mirrors keeps the generated catalog verified', async () => {
    const root = tempDir();
    catalogFixture(root);
    const BRANCHY = '- id: branchy-check\n  language: python\n';
    writeTree(root, {
      'pre_commit_hooks/commons/originals/.pre-commit-hooks.yaml': '- id: own-check\n  entry: echo ok\n  language: system\n',
      'config/mirrors.yaml': readIn(root, 'config/mirrors.yaml').replace('check: tool==2.0.0', 'branchy-check: tool==2.0.0'),
      ...mirrorFiles('pre_commit_hooks/rust/org/branchy', BRANCHY, {reference: 'main', commit: '2'.repeat(40)}),
    });
    const verifiedHooks = () => {
      const {findings, hooks} = verify(root);
      expect(errorsOf(findings)).toEqual([]);
      return hooks;
    };
    expect(rebuildOutputs(root).hooks).toBe(3);
    expect(verifiedHooks()).toBe(3);

    const targets = [{slug: 'org/tagged', hook: 'check'}, {hook: 'own-check'}];
    setHooksEnabled(root, loadCatalog(root), targets, false);
    expect(verifiedHooks()).toBe(1);
    expect(readIn(root, 'config/mirrors.yaml')).toContain('check: tool==1.0.0');
    setHooksEnabled(root, loadCatalog(root), targets, true);
    expect(verifiedHooks()).toBe(3);

    disableMirror(root, loadCatalog(root), 'org/tagged');
    expect(existsSync(join(root, 'pre_commit_hooks/python'))).toBe(false);
    expect(verifiedHooks()).toBe(2);

    const enable = (archives: Parameters<typeof serving>[0]) =>
      enableMirror(root, loadCatalog(root), 'org/tagged', remoteOf(serving(archives), upstream()));
    await expect(enable({})).rejects.toThrow('org/tagged: ');
    expect(mirrorIn(loadCatalog(root), 'org/tagged').entry.enabled).toBe(false);
    expect(verifiedHooks()).toBe(2);
    await enable(archive('org/tagged', 'v1.0.0', CHECK_HOOK));
    // The fake API does not know this ref, which the lock has to admit.
    expect(verify(root).findings.map(finding => finding.code)).toEqual(['lock_commit_missing']);

    uninstallMirror(root, loadCatalog(root), 'org/tagged');
    expect(verifiedHooks()).toBe(2);
  });
});

/** A catalog that builds, with its manifest committed in `git`. */
function buildable(root: string, git: FakeGit): Catalog {
  const hooks = '- id: tagged-check\n  entry: tool\n  language: python\n';
  const manifest = `github_mirror_url: https://mirror.example.com
mirrors:
  org/tagged:
    category: python
    ref: v1.0.0
    pins:
      tagged-check: tool==1.0.0
`;
  writeTree(root, {
    'config/catalog.yaml': CONFIG,
    'config/mirrors.yaml': manifest,
    ...mirrorFiles(TAGGED_DIR, hooks, {reference: 'v1.0.0', commit: '1'.repeat(40)}),
  });
  rebuildOutputs(root);
  git.headFiles.set('config/mirrors.yaml', manifest);
  return loadCatalog(root);
}

const NEW_VERSION = archive('org/tagged', 'v1.1.0', '- id: tagged-check\n  entry: tool\n  language: python\n');

describe('committing', () => {
  test('a bump creates the work branch and a standard commit', async () => {
    const root = tempDir();
    const git = new FakeGit('main');
    const catalog = buildable(root, git);
    const plan = planUpdate(mirrorIn(catalog, 'org/tagged'), 'v1.1.0');
    const outcome = await bumpAndCommit(root, catalog, plan, TODAY, git, remoteOf(serving(NEW_VERSION), upstream()));
    expect(outcome).toMatchObject({
      kind: 'committed',
      branch: 'feat/20261202',
      subject: 'feat(mirror): bump org/tagged from v1.0.0 to v1.1.0',
    });
  });

  test('the queue commits each bump and stops at the first failure', async () => {
    const root = tempDir();
    const git = new FakeGit('main');
    const mirror = mirrorIn(buildable(root, git), 'org/tagged');
    const plans = [
      planUpdate(mirror, 'v1.1.0'),
      planUpdate({...mirror, reference: 'v1.1.0'}, 'v1.2.0'),
      planUpdate({...mirror, reference: 'v1.2.0'}, 'v1.3.0'),
    ];
    // Only the first target can be downloaded.
    const remote = remoteOf(serving(NEW_VERSION), upstream());
    const cancelled = await bumpQueue(root, plans, TODAY, git, remote, AbortSignal.abort());
    expect(cancelled).toEqual({done: [], remaining: Array(3).fill('org/tagged')});

    const report = await bumpQueue(root, plans, TODAY, git, remote, new AbortController().signal);
    expect(report).toMatchObject({done: ['org/tagged'], failed: {slug: 'org/tagged'}, remaining: ['org/tagged']});
    expect(await git.isDirty(root)).toBe(false);
    expect(git.commits.map(commit => commit.subject)).toEqual(['feat(mirror): bump org/tagged from v1.0.0 to v1.1.0']);
  });

  test('uncommitted changes and a moved main block one-shot mutations', async () => {
    const root = tempDir();
    const git = new FakeGit('main');
    const catalog = buildable(root, git);
    git.dirty = true;
    await expect(removeAndCommit(root, catalog, 'org/tagged', TODAY, git)).rejects.toThrow('uncommitted changes');
    git.dirty = false;
    git.ensureWorkBranch = async () => {
      git.mainSha = 'newer';
      return 'feat/x';
    };
    await expect(removeAndCommit(root, catalog, 'org/tagged', TODAY, git)).rejects.toThrow('was behind origin');
    expect(existsSync(join(root, TAGGED_DIR))).toBe(true);
  });

  test('an add deferred for its pins is committed as an add', async () => {
    const root = tempDir();
    const git = new FakeGit('feat/20261201');
    const catalog = buildable(root, git);
    const slug = 'acme/newtool';
    const github = new FakeGitHub({commits: {'v2.0.0': '7'.repeat(40)}, repos: {[slug]: {defaultBranch: 'main'}}});
    const remote = remoteOf(serving(archive(slug, 'v2.0.0', '- id: new-hook\n  language: python\n')), github);
    const added = {slug, category: 'python', reference: 'v2.0.0'};
    const deferred = await addAndCommit(root, catalog, added, TODAY, git, remote);
    expect(deferred).toMatchObject({kind: 'deferred', branch: 'feat/20261201'});

    git.changed = ['config/mirrors.yaml', `pre_commit_hooks/python/${slug}/sync.lock.yaml`];
    const pins = new Map([['new-hook', 'newtool==2.0.0']]);
    expect(await editMirrorAndCommit(root, loadCatalog(root), slug, {pins}, TODAY, git, remote)).toMatchObject({
      kind: 'committed',
      subject: 'feat(mirror): add acme/newtool@v2.0.0',
    });
  });

  test('an edit is refused while another unit is pending', async () => {
    const root = tempDir();
    const git = new FakeGit('main');
    const catalog = buildable(root, git);
    const before = readIn(root, 'config/mirrors.yaml');
    const remote = remoteOf(serving({}), upstream());
    for (const [path, reason] of [
      ['pre_commit_hooks/rust/org/other/LICENSE', 'mirror:org/other'],
      ['docs/notes.md', 'no catalog mirror or originals'],
    ]) {
      git.changed = [path];
      await expect(editMirrorAndCommit(root, catalog, 'org/tagged', {license: 'MIT'}, TODAY, git, remote)).rejects
        .toThrow(reason);
    }
    expect(readIn(root, 'config/mirrors.yaml')).toBe(before);
    expect(git.commits).toEqual([]);
  });

  test('toggling hooks commits a single unit', async () => {
    const root = tempDir();
    const git = new FakeGit('main');
    const catalog = buildable(root, git);
    const targets = [{slug: 'org/tagged', hook: 'tagged-check'}];
    // `changedFiles` is canned, so the edit is announced before it happens.
    git.changedFiles = async () => ['config/mirrors.yaml', 'docs/HOOKS.md'];
    expect(await toggleHooksAndCommit(root, catalog, targets, false, TODAY, git)).toMatchObject({
      subject: 'fix(mirror): configure org/tagged (hooks)',
    });
    await expect(toggleHooksAndCommit(root, catalog, [...targets, {slug: 'a/b', hook: 'x'}], true, TODAY, git)).rejects
      .toThrow('at most 1 catalog unit');
    await expect(toggleHooksAndCommit(root, catalog, [{hook: 'ghost'}], true, TODAY, git)).rejects.toThrow('ghost');
  });

  test('a sync that changes nothing commits nothing', async () => {
    const root = tempDir();
    const git = new FakeGit('main');
    const catalog = buildable(root, git);
    const same = archive('org/tagged', 'v1.0.0', '- id: tagged-check\n  entry: tool\n  language: python\n');
    const github = new FakeGitHub({commits: {'v1.0.0': '1'.repeat(40)}, repos: {'org/tagged': {defaultBranch: 'main'}}});
    const outcome = await syncAndCommit(root, catalog, 'org/tagged', TODAY, git, remoteOf(serving(same), github));
    expect(outcome.kind).toBe('no_changes');
    expect(git.commits).toEqual([]);
  });

  test('a pending edit is one unit, with nothing unrelated', async () => {
    const root = tempDir();
    const git = new FakeGit('main');
    buildable(root, git);
    writeTree(root, {
      'pre_commit_hooks/commons/originals/.pre-commit-hooks.yaml': '- id: gate\n  entry: gate-cmd\n  language: system\n',
      'pyproject.toml': '[project.scripts]\ngate-cmd = "runners.gate:main"\n',
      'package.json': '{"bin": {"gate-cmd": "./runners/gate.js"}}',
    });
    const catalog = loadCatalog(root);
    const unitOf = async (...changed: string[]) => {
      git.changed = changed;
      return (await detectSingleUnit(root, catalog, git)).unit;
    };
    expect(await unitOf('runners/gate.py', 'tests/test_gate.py')).toBe('originals:commons');
    expect(await unitOf('runners/gate.js', '.pre-commit-hooks.yaml')).toBe('originals:commons');
    expect(await unitOf(`${TAGGED_DIR}/LICENSE`, `${TAGGED_DIR}/README.md`)).toBe('mirror:org/tagged');
    await expect(unitOf(`${TAGGED_DIR}/LICENSE`, 'runners/gate.py')).rejects.toThrow('at most one catalog unit');
    await expect(unitOf(`${TAGGED_DIR}/LICENSE`, 'tests/x.py')).rejects.toThrow('unrelated modified files: tests/x.py');
    await expect(unitOf('runners/other.py')).rejects.toThrow('no catalog mirror or originals');
    await expect(unitOf()).rejects.toThrow('working tree is clean');
  });

  test('pending originals are committed, and undone only before the push', async () => {
    const root = tempDir();
    const git = new FakeGit('main');
    buildable(root, git);
    const path = 'pre_commit_hooks/commons/originals/.pre-commit-hooks.yaml';
    writeTree(root, {[path]: '- id: custom-gate\n  entry: echo\n  language: system\n'});
    git.changed = [path];
    expect(await commitPending(root, TODAY, git)).toMatchObject({
      branch: 'feat/20261202',
      subject: 'feat(originals): add custom-gate in commons',
    });
    expect(await undoLastCommit(root, git)).toContain('add custom-gate in commons');
    await expect(undoLastCommit(root, git)).rejects.toThrow('no commits ahead');

    git.changed = [path];
    expect(await commitPending(root, TODAY, git, ' handle x ')).toMatchObject({
      subject: 'fix(originals): commons - handle x',
    });
    await git.pushBranch();
    await expect(undoLastCommit(root, git)).rejects.toThrow('already been pushed');
  });
});

describe('releasing', () => {
  const BUMP = 'feat(mirror): bump a/b from v1.0.0 to v1.1.0';

  test('finalizing opens a PR, then updates it', async () => {
    const root = tempDir();
    const git = new FakeGit('feat/20261202');
    const github = new FakeGitHub();
    await git.stageAndCommit(root, [], 'feat(mirror): add a/b@v1.0.0');
    const opened = await executePr(root, await planPr(root, git, github), git, github, quiet);
    expect(opened).toMatchObject({number: 10, updatedExisting: false});
    await git.stageAndCommit(root, [], BUMP);
    const plan = await planPr(root, git, github);
    expect(plan.body).toContain('2 commits');
    expect(await executePr(root, plan, git, github, quiet)).toMatchObject({number: 10, updatedExisting: true});
  });

  test('a conflicting PR is refused before touching the changelog', async () => {
    const root = tempDir();
    const github = new FakeGitHub({prs: [pullRequest(22, {mergeable: 'conflicting'})]});
    await expect(planRelease(root, 22, TODAY, new FakeGit('main'), github)).rejects.toThrow('merge conflicts');
    expect(existsSync(join(root, 'CHANGELOG.md'))).toBe(false);
  });

  test('a release waits for GitHub to rule out conflicts', async () => {
    vi.useFakeTimers({toFake: ['setTimeout']});
    try {
      const root = tempDir();
      const github = new FakeGitHub({prs: [pullRequest(22, {mergeable: 'unknown'})]});
      const refused = expect(planRelease(root, 22, TODAY, new FakeGit('main'), github)).rejects.toThrow('not confirmed');
      await vi.runAllTimersAsync();
      await refused;

      let asked = 0;
      github.prDetails = async () => pullRequest(22, {mergeable: asked++ === 0 ? 'unknown' : 'mergeable'});
      const plan = planRelease(root, 22, TODAY, new FakeGit('main'), github);
      await vi.runAllTimersAsync();
      expect((await plan).pr.mergeable).toBe('mergeable');
      expect(asked).toBe(2);
    } finally {
      vi.useRealTimers();
    }
  });

  test('a release numbers itself, merges, tags main and skips self-approval', async () => {
    const root = tempDir();
    const git = new FakeGit('feat/20261202');
    git.tagNames = ['v2026.12.02.1'];
    const github = new FakeGitHub({viewer: 'alice', prs: [pullRequest(30, {commitSubjects: [BUMP]})]});
    const outcome = await executeRelease(root, await planRelease(root, 30, TODAY, git, github), git, github, quiet);
    expect(calVerText(outcome.version)).toBe('v2026.12.02.2');
    expect(outcome.approved).toBe(false);
    expect(git.branch).toBe('main');
    expect(readIn(root, 'CHANGELOG.md')).toContain('## [v2026.12.02.2] - 2026-12-02');
    expect(github.merged).toMatchObject([{number: 30, subject: 'chore(release): v2026.12.02.2 (#30)'}]);
    expect(github.releases).toEqual([{tag: 'v2026.12.02.2', sha: outcome.mergeSha}]);
  });

  test('a PR from someone else is approved', async () => {
    const root = tempDir();
    const git = new FakeGit('main');
    const github = new FakeGitHub({viewer: 'reviewer', prs: [pullRequest(31)]});
    const plan = await planRelease(root, 31, TODAY, git, github);
    expect((await executeRelease(root, plan, git, github, quiet)).approved).toBe(true);
    expect(github.approved).toEqual([31]);
  });

  test('a failed merge resumes with the same version and changelog commit', async () => {
    const root = tempDir();
    const git = new FakeGit('main');
    const github = new FakeGitHub({viewer: 'alice', prs: [pullRequest(40)], failing: {merge: 'review required'}});
    const plan = await planRelease(root, 40, TODAY, git, github);
    await expect(executeRelease(root, plan, git, github, quiet)).rejects.toThrow('review required');
    expect(git.commits).toHaveLength(1);

    // GitHub now lists the pushed release commit; the retry happens a day later.
    github.failing = {};
    github.prs[0].commitSubjects.push('chore(release): v2026.12.02.1');
    const retry = await planRelease(root, 40, '2026-12-03', git, github);
    expect(calVerText(retry.version)).toBe('v2026.12.02.1');
    const head = await git.headSha();
    await executeRelease(root, retry, git, github, quiet);
    expect(github.merged[0].head).toBe(head);
  });

  test('a failed push undoes the changelog commit', async () => {
    const root = tempDir();
    const git = new FakeGit('main');
    git.pushError = 'rejected';
    const github = new FakeGitHub({prs: [pullRequest(40)]});
    const plan = await planRelease(root, 40, TODAY, git, github);
    await expect(executeRelease(root, plan, git, github, quiet)).rejects.toThrow('rejected');
    expect(git.commits).toEqual([]);
    expect(github.merged).toEqual([]);
  });

  test('a failed commit puts the changelog back', async () => {
    const root = tempDir();
    const git = new FakeGit('main');
    git.stageAndCommit = async () => {
      throw new Error('hook failed');
    };
    const github = new FakeGitHub({prs: [pullRequest(40)]});
    const plan = await planRelease(root, 40, TODAY, git, github);
    await expect(executeRelease(root, plan, git, github, quiet)).rejects.toThrow('hook failed');
    expect(existsSync(join(root, 'CHANGELOG.md'))).toBe(false);
  });

  test('a merged but unpublished release is finished before any other', async () => {
    const root = tempDir();
    const git = new FakeGit('main');
    const github = new FakeGitHub({
      viewer: 'alice',
      prs: [pullRequest(40), pullRequest(41)],
      failing: {release: 'HTTP 502'},
    });
    const plan = await planRelease(root, 40, TODAY, git, github);
    await expect(executeRelease(root, plan, git, github, quiet)).rejects.toThrow('HTTP 502');

    github.failing = {};
    git.mainCommits = [
      {sha: 'later', subject: 'chore: unrelated'},
      {sha: 'merge40', subject: 'chore(release): v2026.12.02.1 (#40)'},
    ];
    await expect(planRelease(root, 41, TODAY, git, github)).rejects.toThrow('--pr 40');
    const resumed = await planRelease(root, 40, TODAY, git, github);
    expect((await executeRelease(root, resumed, git, github, quiet)).mergeSha).toBe('merge40');
    expect(github.merged).toHaveLength(1);
    git.tagNames = ['v2026.12.02.1'];
    expect(await planUnfinishedRelease(root, git, github)).toBeUndefined();
  });

  test('the overview walks the batch one step at a time', async () => {
    const root = tempDir();
    const git = new FakeGit('feat/20261202');
    const github = new FakeGitHub({viewer: 'alice'});
    const step = async () => nextStep(await releaseOverview(root, TODAY, git, github));
    expect(await step()).toEqual({kind: 'nothing'});
    git.dirty = true;
    expect(await step()).toEqual({kind: 'commit_pending'});
    await git.stageAndCommit(root, [], 'feat(mirror): add a/b@v1.0.0');
    expect(await step()).toEqual({kind: 'finalize_branch'});
    await executePr(root, await planPr(root, git, github), git, github, quiet);
    expect(await step()).toEqual({kind: 'release', number: 10});
    expect((await releaseOverview(root, TODAY, git, github)).changelog).toContain('a/b');

    // A commit on top of the open PR has to be pushed before releasing.
    await git.stageAndCommit(root, [], 'feat(mirror): remove c/d');
    expect(await step()).toEqual({kind: 'finalize_branch'});
    await git.pushBranch();
    github.prs[0].mergeable = 'conflicting';
    expect((await step()).kind).toBe('blocked');

    github.openPrs = async () => {
      throw new Error('offline');
    };
    expect(await step()).toEqual({kind: 'blocked', reason: 'GitHub did not answer: offline'});
    git.branch = 'feature/other';
    expect((await step()).kind).toBe('blocked');
    git.branch = 'main';
    github.openPrs = async () => [pullRequest(1), pullRequest(2)];
    expect(await step()).toEqual({kind: 'choose_release'});
  });
});
