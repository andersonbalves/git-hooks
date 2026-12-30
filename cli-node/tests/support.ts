// Fakes for the network and Git, and a small catalog on disk, so use cases
// are tested offline.
import {mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {crc32} from 'node:zlib';
import {onTestFinished} from 'vitest';
import {loadCatalog} from '../src/app/load.ts';
import type {Remote} from '../src/app/sync.ts';
import type {Catalog} from '../src/domain/catalog.ts';
import {isWorkBranch} from '../src/domain/release.ts';
import {readIfExists, sha256, writeAtomic} from '../src/infra/fs.ts';
import type {GitOps, LogEntry} from '../src/infra/git.ts';
import type {Commit, Comparison, GitHubApi, PullRequest, RepoInfo, Tag} from '../src/infra/github.ts';
import type {Downloader} from '../src/infra/http.ts';
import {lockText} from '../src/infra/yaml/emit.ts';

/** A directory that goes away with the test. */
export function tempDir(): string {
  const dir = mkdtempSync(join(tmpdir(), 'harness-tui-'));
  onTestFinished(() => rmSync(dir, {recursive: true}));
  return dir;
}

/** Writes files given as path to text. */
export function writeTree(root: string, files: Record<string, string>): void {
  for (const [path, text] of Object.entries(files)) writeAtomic(join(root, path), text);
}

export const CONFIG = `owner: ACME
repository_url: https://git.example.com/acme/git-hooks
source_root: pre_commit_hooks
output: .pre-commit-hooks.yaml
docs_output: docs/HOOKS.md
`;

export const MIT = 'MIT License\n';
const OLD_NOTICE = 'old notice\n';

/** The files of one synced mirror, lock included. */
export function mirrorFiles(
  dir: string,
  hooks: string,
  lock: {reference: string; commit: string},
  extra: Record<string, string> = {},
): Record<string, string> {
  const files: Record<string, string> = {'.pre-commit-hooks.yaml': hooks, LICENSE: MIT, ...extra};
  const digests = new Map(Object.entries(files).map(([name, text]) => [name, sha256(text)]));
  files['sync.lock.yaml'] = lockText({...lock, branch: 'main', license: 'MIT', files: digests});
  return Object.fromEntries(Object.entries(files).map(([name, text]) => [`${dir}/${name}`, text]));
}

export const CHECK_HOOK = '- id: check\n  language: python\n';
export const TAGGED_DIR = 'pre_commit_hooks/python/org/tagged';

/** One tag-pinned mirror and one branch follower, ready for the use cases. */
export function catalogFixture(root: string): Catalog {
  writeTree(root, {
    'config/catalog.yaml': CONFIG,
    'config/mirrors.yaml': `github_mirror_url: https://mirror.example.com
default_ref: main
mirrors:
  org/tagged:
    category: python
    ref: v1.0.0
    pins:
      check: tool==1.0.0
  org/branchy:
    category: rust
    pins:
      check: tool==2.0.0
`,
    ...mirrorFiles(TAGGED_DIR, CHECK_HOOK, {reference: 'v1.0.0', commit: '1'.repeat(40)}, {NOTICE: OLD_NOTICE}),
    ...mirrorFiles('pre_commit_hooks/rust/org/branchy', CHECK_HOOK, {reference: 'main', commit: '2'.repeat(40)}),
  });
  return loadCatalog(root);
}

/** The archive URL the fixture's mirror configuration produces. */
export function archiveUrlOf(slug: string, reference: string): string {
  return `https://mirror.example.com/${slug}/archive/${reference}.zip`;
}

/** A tiny zip builder: stored entries, and optionally one symlink. */
export function zip(entries: Record<string, string>, symlink?: string): Buffer {
  const all = [
    ...Object.entries(entries).map(([name, text]) => ({name, text, mode: 0o100644})),
    ...(symlink === undefined ? [] : [{name: symlink, text: 'target', mode: 0o120777}]),
  ];
  const locals: Buffer[] = [];
  const central: Buffer[] = [];
  let offset = 0;
  for (const {name, text, mode} of all) {
    const path = Buffer.from(name);
    const data = Buffer.from(text);
    // version, flags, method, time, date, crc, sizes, name length, extra length
    const common = Buffer.alloc(26);
    common.writeUInt16LE(20, 0);
    common.writeUInt32LE(crc32(data), 10);
    common.writeUInt32LE(data.length, 14);
    common.writeUInt32LE(data.length, 18);
    common.writeUInt16LE(path.length, 22);
    const local = Buffer.concat([Buffer.from('PK\x03\x04'), common, path, data]);
    const tail = Buffer.alloc(14);
    tail.writeUInt32LE((mode << 16) >>> 0, 6);
    tail.writeUInt32LE(offset, 10);
    central.push(Buffer.concat([Buffer.from('PK\x01\x02'), Buffer.from([20, 3]), common, tail, path]));
    locals.push(local);
    offset += local.length;
  }
  const directory = Buffer.concat(central);
  const end = Buffer.alloc(18);
  end.writeUInt16LE(all.length, 4);
  end.writeUInt16LE(all.length, 6);
  end.writeUInt32LE(directory.length, 8);
  end.writeUInt32LE(offset, 12);
  return Buffer.concat([...locals, directory, Buffer.from('PK\x05\x06'), end]);
}

/** Serves archives by URL; anything else fails. */
export function serving(archives: Record<string, Record<string, string>>): Downloader {
  return {
    async get(url) {
      if (!archives[url]) throw new Error(`no archive for ${url}`);
      return zip(archives[url]);
    },
  };
}

/** Canned GitHub answers, plus the state of Pull Requests and releases. */
export class FakeGitHub implements GitHubApi {
  repos: Record<string, RepoInfo> = {};
  tagNames: Record<string, string[]> = {};
  /** By ref, or by `slug:ref` when several repositories share the ref. */
  commits: Record<string, string> = {};
  /** By slug, or `merge` and `release` for those operations. */
  failing: Record<string, string> = {};
  viewer = 'maintainer';
  prs: PullRequest[] = [];
  mergedPrs: PullRequest[] = [];
  approved: number[] = [];
  merged: {number: number; head: string; subject: string}[] = [];
  releases: {tag: string; sha: string}[] = [];

  constructor(fields: Partial<FakeGitHub> = {}) {
    Object.assign(this, fields);
  }

  #failFor(key: string): void {
    if (this.failing[key] !== undefined) throw new Error(this.failing[key]);
  }

  #pr(number: number): PullRequest {
    const pr = [...this.prs, ...this.mergedPrs].find(item => item.number === number);
    if (!pr) throw new Error(`no open PR #${number}`);
    return pr;
  }

  async repo(owner: string, repo: string): Promise<RepoInfo> {
    this.#failFor(`${owner}/${repo}`);
    const info = this.repos[`${owner}/${repo}`];
    if (!info) throw new Error(`no repo ${owner}/${repo}`);
    return info;
  }

  async tags(owner: string, repo: string): Promise<Tag[]> {
    this.#failFor(`${owner}/${repo}`);
    return (this.tagNames[`${owner}/${repo}`] ?? []).map(name => ({name, sha: `sha-of-${name}`}));
  }

  async commitOf(owner: string, repo: string, reference: string): Promise<Commit | undefined> {
    const sha = this.commits[`${owner}/${repo}:${reference}`] ?? this.commits[reference];
    return sha === undefined ? undefined : {sha, date: '2026-11-30', author: 'upstream author', subject: 'release'};
  }

  async compare(_owner: string, _repo: string, base: string, head: string): Promise<Comparison> {
    return {commits: [], files: [], htmlUrl: `https://github.com/compare/${base}...${head}`, truncated: false};
  }

  async latestRelease(owner: string, repo: string): Promise<string | undefined> {
    return this.repos[`${owner}/${repo}`] && `https://github.com/${owner}/${repo}/releases`;
  }

  async viewerLogin(): Promise<string> {
    return this.viewer;
  }

  async openPrs(_root: string, base: string): Promise<PullRequest[]> {
    return this.prs.filter(pr => pr.baseRef === base);
  }

  async prDetails(_root: string, number: number): Promise<PullRequest> {
    return this.#pr(number);
  }

  async findOpenPr(_root: string, head: string, base: string): Promise<PullRequest | undefined> {
    return this.prs.find(pr => pr.headRef === head && pr.baseRef === base);
  }

  async createPr(_root: string, base: string, head: string, title: string): Promise<PullRequest> {
    const pr = pullRequest(10 + this.prs.length, {title, headRef: head, baseRef: base, author: this.viewer});
    this.prs.push({...pr, commitSubjects: []});
    return pr;
  }

  async editPr(_root: string, number: number, title: string): Promise<void> {
    this.#pr(number).title = title;
  }

  async approvePr(_root: string, number: number): Promise<void> {
    if (this.#pr(number).author === this.viewer) throw new Error('Can not approve your own pull request');
    this.approved.push(number);
  }

  async mergePr(_root: string, number: number, head: string, subject: string): Promise<void> {
    this.#failFor('merge');
    this.mergedPrs.push(this.#pr(number));
    this.prs = this.prs.filter(pr => pr.number !== number);
    this.merged.push({number, head, subject});
  }

  async createRelease(_root: string, tag: string, sha: string): Promise<string> {
    this.#failFor('release');
    this.releases.push({tag, sha});
    return `https://github.example.com/acme/git-hooks/releases/tag/${tag}`;
  }
}

export function pullRequest(number: number, fields: Partial<PullRequest> = {}): PullRequest {
  return {
    number,
    title: 'chore(catalog): updates from feat/20261202',
    headRef: 'feat/20261202',
    baseRef: 'main',
    headSha: '',
    author: 'alice',
    mergeable: 'mergeable',
    url: `https://github.example.com/acme/git-hooks/pull/${number}`,
    commitSubjects: ['feat(mirror): add a/b@v1.0.0'],
    ...fields,
  };
}

/** Git in memory; only the manifest is compared with the disk. */
export class FakeGit implements GitOps {
  branch: string;
  dirty = false;
  changed: string[] = [];
  headFiles = new Map<string, string>();
  /** Commits ahead of `main`. */
  commits: LogEntry[] = [];
  pushed = new Set<string>();
  tagNames: string[] = [];
  mainSha = `${'0'.repeat(39)}1`;
  mainCommits: LogEntry[] = [];
  pushError?: string;
  #sequence = 1;

  constructor(branch: string) {
    this.branch = branch;
  }

  async currentBranch(): Promise<string> {
    return this.branch;
  }

  async isDirty(root: string): Promise<boolean> {
    const manifest = this.headFiles.get('config/mirrors.yaml');
    const edited = manifest !== undefined && readIfExists(join(root, 'config/mirrors.yaml')) !== manifest;
    return this.dirty || this.changed.length > 0 || edited;
  }

  async changedFiles(): Promise<string[]> {
    return this.changed;
  }

  async fileAtHead(_root: string, path: string): Promise<string | undefined> {
    return this.headFiles.get(path);
  }

  async ensureWorkBranch(_root: string, desired: string): Promise<string> {
    if (!isWorkBranch(this.branch)) this.branch = desired;
    return this.branch;
  }

  async stageAndCommit(root: string, _paths: string[], message: string): Promise<string> {
    const sha = String(this.#sequence++).padStart(40, '0');
    const manifest = readIfExists(join(root, 'config/mirrors.yaml'));
    if (manifest !== undefined) this.headFiles.set('config/mirrors.yaml', manifest);
    this.commits.push({sha, subject: message});
    this.dirty = false;
    this.changed = [];
    return sha;
  }

  async restorePaths(root: string, paths: string[]): Promise<void> {
    for (const path of paths) {
      const text = this.headFiles.get(path);
      if (text !== undefined) writeFileSync(join(root, path), text);
    }
  }

  async unstage(): Promise<void> {}

  async headSha(): Promise<string> {
    return this.commits.at(-1)?.sha ?? this.mainSha;
  }

  async aheadCount(): Promise<number> {
    return this.commits.length;
  }

  async commitSubjectsSince(): Promise<string[]> {
    return this.commits.map(commit => commit.subject);
  }

  async unpushedCount(): Promise<number> {
    return this.commits.filter(commit => !this.pushed.has(commit.sha)).length;
  }

  async isHeadPushed(): Promise<boolean> {
    const head = this.commits.at(-1);
    return !head || this.pushed.has(head.sha);
  }

  async resetLastCommit(): Promise<void> {
    if (!this.commits.pop()) throw new Error('no commits to reset');
  }

  async pushBranch(): Promise<void> {
    if (this.pushError !== undefined) throw new Error(this.pushError);
    for (const {sha} of this.commits) this.pushed.add(sha);
  }

  async checkoutPrBranch(_root: string, branch: string): Promise<void> {
    this.branch = branch;
  }

  async syncMain(): Promise<string> {
    this.branch = 'main';
    this.commits = [];
    return this.mainSha;
  }

  async recentMainCommits(): Promise<LogEntry[]> {
    return this.mainCommits;
  }

  async tags(): Promise<string[]> {
    return this.tagNames;
  }
}

/** A remote that says nothing about its progress. */
export function remoteOf(downloader: Downloader, github: GitHubApi): Remote {
  return {downloader, github, progress: () => {}};
}

export function readIn(root: string, path: string): string {
  return readFileSync(join(root, path), 'utf8');
}
