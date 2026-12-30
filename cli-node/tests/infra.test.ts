import {existsSync, mkdirSync, readdirSync, rmSync, writeFileSync} from 'node:fs';
import {join} from 'node:path';
import {expect, test} from 'vitest';
import {cleanName, whitelistedFiles} from '../src/infra/archive.ts';
import {clipboardSequence} from '../src/infra/clipboard.ts';
import {emptyDirs, hooksDirs, removeDirAndEmptyParent, sha256, writeAtomic} from '../src/infra/fs.ts';
import {GitCli} from '../src/infra/git.ts';
import {parseConcatenated, parsePr, parsePrList} from '../src/infra/github.ts';
import {Http, statusProblem} from '../src/infra/http.ts';
import {run} from '../src/infra/process.ts';
import {parseUserConfig} from '../src/infra/user_config.ts';
import {readIn, tempDir, writeTree, zip} from './support.ts';

test('an archive gives only whitelisted top-level files', async () => {
  const blob = zip(
    {
      'up-v1/.pre-commit-hooks.yaml': '- id: a\n',
      'up-v1/LICENSE': 'MIT',
      'up-v1/NOTICE': 'notice',
      'up-v1/README.md': 'ignored',
      'up-v1/docs/LICENSE': 'ignored too',
      'LICENSE-at-top-level': 'no wrapper directory',
      'up-v1/setup.py': 'extra',
      'up-v1/../../evil.py': 'pwned',
      'up-v1/dir/': '',
    },
    'up-v1/COPYING',
  );
  const files = await whitelistedFiles(blob, ['setup.py', 'evil.py']);
  // The symlink `COPYING` is absent.
  expect([...files.keys()]).toEqual(['.pre-commit-hooks.yaml', 'LICENSE', 'NOTICE', 'setup.py']);
  expect(String(files.get('LICENSE'))).toBe('MIT');
});

test('an archive without the hooks file is an error', async () => {
  await expect(whitelistedFiles(zip({'up-v1/README.md': 'x'}), [])).rejects.toThrow('no .pre-commit-hooks.yaml');
  await expect(whitelistedFiles(Buffer.from('not a zip'), [])).rejects.toThrow('not a zip archive');
});

test('names lose their wrapper and cannot escape', () => {
  expect(cleanName('repo-v1/docs/x.md')).toBe('docs/x.md');
  for (const bad of ['top-level', 'repo/../../evil', 'repo//x', 'repo/']) expect(cleanName(bad)).toBeUndefined();
});

test('the clipboard sequence carries base64', () => {
  expect(clipboardSequence('foobar')).toBe('\x1b]52;c;Zm9vYmFy\x07');
});

test('atomic writes replace the target and leave no temporary files', () => {
  const dir = tempDir();
  writeAtomic(join(dir, 'nested/file.txt'), 'one');
  writeAtomic(join(dir, 'nested/file.txt'), 'two');
  expect(readIn(dir, 'nested/file.txt')).toBe('two');
  expect(readdirSync(join(dir, 'nested'))).toEqual(['file.txt']);
  expect(sha256('abc')).toBe('ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad');
});

test('hooks files are found recursively and sorted', () => {
  const dir = tempDir();
  const dirs = ['.hidden/deep/thing', 'commons/Yelp/detect-secrets', 'python/org/tool', 'python/originals'];
  writeTree(dir, Object.fromEntries(dirs.map(rel => [`hooks/${rel}/.pre-commit-hooks.yaml`, '- id: a\n'])));
  mkdirSync(join(dir, 'hooks/golang/org/leftover'), {recursive: true});
  expect(hooksDirs(dir, 'hooks')).toEqual(dirs.map(rel => `hooks/${rel}`));
  expect(emptyDirs(dir, 'hooks')).toEqual(['hooks/golang/org/leftover']);
});

test('removing a mirror takes its empty parent along', () => {
  const org = join(tempDir(), 'python/org');
  mkdirSync(join(org, 'tool'), {recursive: true});
  mkdirSync(join(org, 'other'));
  removeDirAndEmptyParent(join(org, 'tool'));
  expect(existsSync(org)).toBe(true);
  removeDirAndEmptyParent(join(org, 'other'));
  expect(existsSync(org)).toBe(false);
});

test('pages printed one after the other parse into one list', () => {
  expect(parseConcatenated('[1,2][3]')).toEqual([1, 2, 3]);
  expect(parseConcatenated('["a][b"]\n["c"]')).toEqual(['a][b', 'c']);
  expect(parseConcatenated('{"a": 1}')).toEqual({a: 1});
  expect(parseConcatenated('   ')).toEqual([]);
  expect(() => parseConcatenated('[1][2')).toThrow();
});

test('pull request payloads parse, joining the subjects GitHub cuts', () => {
  const payload = {
    number: 14,
    title: 't',
    headRefName: 'feat/20261202',
    baseRefName: 'main',
    headRefOid: 'abc123',
    author: {login: 'alice'},
    mergeable: 'CONFLICTING',
    url: 'https://github.example.com/pull/14',
  };
  const [pr] = parsePrList(JSON.stringify([payload, {title: 'no number'}]));
  expect(pr).toMatchObject({number: 14, author: 'alice', mergeable: 'conflicting', commitSubjects: []});
  const commits = [
    {messageHeadline: 'feat(mirror): remove c/d', messageBody: 'Unused.'},
    {messageHeadline: 'feat(mirror): bump a/b from v0.11.0.1 to v0.1…', messageBody: '…2.0.1\n\nCo-Authored-By: x'},
  ];
  expect(parsePr({...payload, commits})?.commitSubjects).toEqual([
    'feat(mirror): remove c/d',
    'feat(mirror): bump a/b from v0.11.0.1 to v0.12.0.1',
  ]);
});

test('download errors name the remedy', async () => {
  expect(statusProblem(404)).toContain('ref exist');
  expect(statusProblem(401)).toContain('HARNESS_MIRROR_TOKEN');
  expect(statusProblem(503)).toContain('HTTP 503');
  // Port 1 refuses connections without leaving the machine.
  await expect(new Http().get('http://127.0.0.1:1/a.zip')).rejects.toThrow('http://127.0.0.1:1/a.zip: ');
});

test('child processes report their streams, without locale or prompts', async () => {
  const sh = (script: string) => run(undefined, 'sh', ['-c', script]);
  expect(await sh('echo "$LC_ALL-$GH_PROMPT_DISABLED"')).toMatchObject({ok: true, stdout: 'C-1\n'});
  expect((await sh('echo boom >&2; exit 3')).problem()).toBe('boom');
  expect((await sh('echo first >&2; echo cause; exit 1')).details()).toBe('first\ncause');
  await expect(run(undefined, 'no-such-program', [])).rejects.toThrow('is it on PATH?');
});

test('the user configuration is optional and strict', () => {
  expect(parseUserConfig('')).toEqual({theme: undefined, symbols: 'unicode', colors: {}});
  const text = 'theme = "light"\nsymbols = "ascii"\n[colors]\nerror = "red"\n';
  expect(parseUserConfig(text)).toEqual({theme: 'light', symbols: 'ascii', colors: {error: 'red'}});
  expect(() => parseUserConfig('colour = "red"\n')).toThrow('colour');
});

const git = new GitCli();
const BRANCH = 'feat/20261202';

/** A clone with one commit on `main`, already on its bare origin. */
async function repository(): Promise<{temp: string; work: string}> {
  const temp = tempDir();
  await git.git(temp, ['init', '-q', '--bare', '-b', 'main', 'origin.git']);
  const work = await clone(temp, 'work');
  writeTree(work, {'config/mirrors.yaml': 'mirrors: {}\n'});
  await git.stageAndCommit(work, [], 'chore: initial');
  await git.pushBranch(work, 'main');
  return {temp, work};
}

async function clone(temp: string, name: string): Promise<string> {
  const dir = join(temp, name);
  await git.git(temp, ['clone', '-q', 'origin.git', name]);
  await git.git(dir, ['checkout', '-q', '-B', 'main']);
  // The user's own settings (signing, hooks) stay out of the test.
  const settings = {'user.name': 'Test', 'user.email': 'test@example.com', 'commit.gpgsign': 'false', 'core.hooksPath': '/dev/null'};
  for (const [key, value] of Object.entries(settings)) await git.git(dir, ['config', key, value]);
  return dir;
}

async function commitFile(dir: string, name: string, subject: string): Promise<string> {
  writeFileSync(join(dir, name), `${subject}\n`);
  return git.stageAndCommit(dir, [], subject);
}

test('git manages work branches, commits, pushes and undo', async () => {
  const {work} = await repository();
  expect(await git.isDirty(work)).toBe(false);
  expect(await git.fileAtHead(work, 'config/mirrors.yaml')).toBe('mirrors: {}\n');
  expect(await git.fileAtHead(work, 'missing')).toBeUndefined();
  expect(await git.ensureWorkBranch(work, BRANCH)).toBe(BRANCH);
  // An active work branch is kept even on a new day.
  expect(await git.ensureWorkBranch(work, 'feat/20261203')).toBe(BRANCH);

  writeFileSync(join(work, 'config/mirrors.yaml'), 'changed\n');
  expect(await git.changedFiles(work)).toEqual(['config/mirrors.yaml']);
  await git.stageAndCommit(work, [], 'one');
  expect(await git.isHeadPushed(work, BRANCH)).toBe(false);
  await git.pushBranch(work, BRANCH);
  expect(await git.isHeadPushed(work, BRANCH)).toBe(true);

  await commitFile(work, 'b.txt', 'two');
  expect(await git.commitSubjectsSince(work, 'main')).toEqual(['one', 'two']);
  expect(await git.unpushedCount(work, BRANCH)).toBe(1);
  expect(await git.unpushedCount(work, 'feat/never-pushed')).toBe(2);
  await git.resetLastCommit(work);
  expect(await git.aheadCount(work, 'main')).toBe(1);

  expect(await git.syncMain(work)).toHaveLength(40);
  expect(await git.currentBranch(work)).toBe('main');
  expect(await git.recentMainCommits(work)).toMatchObject([{subject: 'chore: initial'}]);
});

test('a staged rename lists both of its paths', async () => {
  const {work} = await repository();
  await git.git(work, ['config', 'diff.renames', 'true']);
  await git.git(work, ['mv', 'config/mirrors.yaml', 'moved.yaml']);
  expect(await git.changedFiles(work)).toEqual(['config/mirrors.yaml', 'moved.yaml']);
});

test('checking out a PR branch never discards unpushed commits', async () => {
  const {work} = await repository();
  await git.ensureWorkBranch(work, BRANCH);
  await commitFile(work, 'a.txt', 'pushed');
  await git.pushBranch(work, BRANCH);
  const unpushed = await commitFile(work, 'b.txt', 'local');
  await expect(git.checkoutPrBranch(work, BRANCH)).rejects.toThrow('1 commit(s)');
  expect(await git.headSha(work)).toBe(unpushed);

  // Once pushed, a local branch left behind origin is fast-forwarded.
  await git.pushBranch(work, BRANCH);
  await git.resetLastCommit(work);
  await git.checkoutPrBranch(work, BRANCH);
  expect(await git.headSha(work)).toBe(unpushed);

  // A branch that only exists on origin is created locally.
  await git.syncMain(work);
  await git.git(work, ['branch', '-D', BRANCH]);
  await git.checkoutPrBranch(work, BRANCH);
  expect(await git.headSha(work)).toBe(unpushed);
});

test('work branches start from the current remote main', async () => {
  const {temp, work} = await repository();
  const other = await clone(temp, 'other');
  await git.git(other, ['reset', '-q', '--hard', 'origin/main']);
  const advance = async (name: string) => {
    const sha = await commitFile(other, name, 'remote');
    await git.pushBranch(other, 'main');
    return sha;
  };
  const first = await advance('one.txt');
  await git.ensureWorkBranch(work, BRANCH);
  expect(await git.headSha(work)).toBe(first);

  // An already merged branch of the same day catches up as well.
  const second = await advance('two.txt');
  await git.git(work, ['checkout', '-q', 'main']);
  await git.ensureWorkBranch(work, BRANCH);
  expect(await git.headSha(work)).toBe(second);

  // Local commits on `main` are never left behind.
  await git.git(work, ['checkout', '-q', 'main']);
  const local = await commitFile(work, 'local.txt', 'local');
  await git.ensureWorkBranch(work, 'feat/20261203');
  expect(await git.headSha(work)).toBe(local);
});

test('restoring paths leaves the rest of the tree alone', async () => {
  const {work} = await repository();
  writeTree(work, {'mirror/kept': 'old\n'});
  await git.stageAndCommit(work, [], 'mirror');
  rmSync(join(work, 'mirror/kept'));
  writeTree(work, {'config/mirrors.yaml': 'changed\n', 'mirror/new': 'new\n', 'mine.txt': 'mine\n'});
  await git.restorePaths(work, ['config/mirrors.yaml', 'mirror']);
  expect(await git.changedFiles(work)).toEqual(['mine.txt']);
});

test('undo refuses to overwrite edits made since the commit', async () => {
  const {work} = await repository();
  await commitFile(work, 'config/mirrors.yaml', 'edit');
  writeFileSync(join(work, 'config/mirrors.yaml'), 'in progress\n');
  await expect(git.resetLastCommit(work)).rejects.toThrow('git reset');
  expect(readIn(work, 'config/mirrors.yaml')).toBe('in progress\n');
});
