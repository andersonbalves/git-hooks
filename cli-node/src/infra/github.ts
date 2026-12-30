// GitHub metadata and repository workflow operations, executed through `gh`,
// which carries the user's authentication and host configuration (`GH_HOST`).
import {encodeSegment} from '../domain/manifest.ts';
import {textLines} from '../domain/text.ts';
import {run} from './process.ts';

/** One upstream tag. */
export interface Tag {
  name: string;
  /** The commit the tag points at, with annotated tags peeled. */
  sha: string;
}

export interface RepoInfo {
  defaultBranch?: string;
  /** The SPDX id GitHub reports for the repository, when it recognizes one. */
  license?: string;
}

export interface Commit {
  sha: string;
  /** `YYYY-MM-DD`. */
  date?: string;
  author?: string;
  /** The first line of the message. */
  subject: string;
}

export interface FileChange {
  name: string;
  status: string;
}

/** What changed between two refs. */
export interface Comparison {
  commits: Commit[];
  files: FileChange[];
  htmlUrl: string;
  /** Whether the range is too large for the compare API to list commits. */
  truncated: boolean;
}

export type Mergeability = 'mergeable' | 'conflicting' | 'unknown';

/** An open Pull Request on this catalog repository. */
export interface PullRequest {
  number: number;
  title: string;
  headRef: string;
  baseRef: string;
  headSha: string;
  author: string;
  mergeable: Mergeability;
  url: string;
  commitSubjects: string[];
}

/** The GitHub operations the tool needs; tests run against a fake. */
export interface GitHubApi {
  repo(owner: string, repo: string): Promise<RepoInfo>;
  tags(owner: string, repo: string): Promise<Tag[]>;
  /** The commit a ref resolves to. */
  commitOf(owner: string, repo: string, reference: string): Promise<Commit | undefined>;
  compare(owner: string, repo: string, base: string, head: string): Promise<Comparison>;
  /** The URL of the newest release, when one exists. */
  latestRelease(owner: string, repo: string): Promise<string | undefined>;

  /** Login of the currently authenticated `gh` user. */
  viewerLogin(root: string): Promise<string>;
  openPrs(root: string, base: string): Promise<PullRequest[]>;
  /** One PR with its commit subjects and fresh mergeability. */
  prDetails(root: string, number: number): Promise<PullRequest>;
  findOpenPr(root: string, head: string, base: string): Promise<PullRequest | undefined>;
  createPr(root: string, base: string, head: string, title: string, body: string): Promise<PullRequest>;
  editPr(root: string, number: number, title: string, body: string): Promise<void>;
  approvePr(root: string, number: number): Promise<void>;
  /** Merges with a merge commit, only while the head is `expectedHeadSha`. */
  mergePr(root: string, number: number, expectedHeadSha: string, subject: string): Promise<void>;
  /** Creates a tag and GitHub Release at `targetSha`, returning its URL. */
  createRelease(root: string, tag: string, targetSha: string, title: string, notes: string): Promise<string>;
}

const PR_LIST_FIELDS = 'number,title,headRefName,baseRefName,headRefOid,author,mergeable,url';

// biome-ignore lint/suspicious/noExplicitAny: `gh` payloads are read defensively, field by field.
type Payload = any;

const asText = (value: unknown): string | undefined => (typeof value === 'string' ? value : undefined);

export class GhApi implements GitHubApi {
  async #api(path: string, paginate = false): Promise<Payload> {
    const output = await run(undefined, 'gh', ['api', path, '--cache', '1h', ...(paginate ? ['--paginate'] : [])]);
    if (!output.ok) throw new Error(output.problem());
    try {
      return parseConcatenated(output.stdout);
    } catch (error) {
      throw new Error(`gh api ${path}: ${(error as Error).message}`);
    }
  }

  async #ghIn(root: string, args: string[]): Promise<string> {
    const output = await run(root, 'gh', args);
    if (!output.ok) throw new Error(output.details());
    return output.stdout;
  }

  async repo(owner: string, repo: string): Promise<RepoInfo> {
    const value = await this.#api(`repos/${owner}/${repo}`);
    const license = asText(value.license?.spdx_id);
    return {defaultBranch: asText(value.default_branch), license: license === 'NOASSERTION' ? undefined : license};
  }

  async tags(owner: string, repo: string): Promise<Tag[]> {
    const items = await this.#api(`repos/${owner}/${repo}/tags?per_page=100`, true);
    if (!Array.isArray(items)) return [];
    return items
      .filter(item => asText(item.name) !== undefined)
      .map(item => ({name: item.name, sha: asText(item.commit?.sha) ?? ''}));
  }

  async commitOf(owner: string, repo: string, reference: string): Promise<Commit | undefined> {
    try {
      return toCommit(await this.#api(`repos/${owner}/${repo}/commits/${encodeSegment(reference)}`));
    } catch (error) {
      if (/404|422/.test((error as Error).message)) return undefined;
      throw error;
    }
  }

  async compare(owner: string, repo: string, base: string, head: string): Promise<Comparison> {
    const value = await this.#api(
      `repos/${owner}/${repo}/compare/${encodeSegment(base)}...${encodeSegment(head)}`,
    );
    const commits = (value.commits ?? []).map(toCommit);
    return {
      commits,
      files: (value.files ?? [])
        .filter((file: Payload) => asText(file.filename) !== undefined)
        .map((file: Payload) => ({name: file.filename, status: asText(file.status) ?? 'changed'})),
      htmlUrl: asText(value.html_url) ?? '',
      truncated: value.total_commits > commits.length,
    };
  }

  async latestRelease(owner: string, repo: string): Promise<string | undefined> {
    try {
      return asText((await this.#api(`repos/${owner}/${repo}/releases/latest`)).html_url);
    } catch (error) {
      if ((error as Error).message.includes('404')) return undefined;
      throw error;
    }
  }

  async viewerLogin(root: string): Promise<string> {
    const login = asText(JSON.parse(await this.#ghIn(root, ['api', 'user'])).login);
    if (login === undefined) throw new Error('gh api user returned no `login` field');
    return login;
  }

  async openPrs(root: string, base: string): Promise<PullRequest[]> {
    return parsePrList(
      await this.#ghIn(root, ['pr', 'list', '--state', 'open', '--base', base, '--json', PR_LIST_FIELDS]),
    );
  }

  async prDetails(root: string, number: number): Promise<PullRequest> {
    const fields = `${PR_LIST_FIELDS},commits`;
    const pr = parsePr(JSON.parse(await this.#ghIn(root, ['pr', 'view', String(number), '--json', fields])));
    if (!pr) throw new Error(`malformed PR payload for #${number}`);
    return pr;
  }

  async findOpenPr(root: string, head: string, base: string): Promise<PullRequest | undefined> {
    const args = ['pr', 'list', '--state', 'open', '--head', head, '--base', base, '--json', PR_LIST_FIELDS];
    return parsePrList(await this.#ghIn(root, args))[0];
  }

  async createPr(root: string, base: string, head: string, title: string, body: string): Promise<PullRequest> {
    const out = await this.#ghIn(root, [
      'pr', 'create', '--base', base, '--head', head, '--title', title, '--body', body,
    ]);
    const found = await this.findOpenPr(root, head, base);
    if (found) return found;
    const url = out.trim().split('\n').at(-1)?.trim() ?? '';
    return {
      number: Number(/\/(\d+)$/.exec(url)?.[1] ?? 0),
      title,
      headRef: head,
      baseRef: base,
      headSha: '',
      author: '',
      mergeable: 'mergeable',
      url,
      commitSubjects: [],
    };
  }

  async editPr(root: string, number: number, title: string, body: string): Promise<void> {
    await this.#ghIn(root, ['pr', 'edit', String(number), '--title', title, '--body', body]);
  }

  async approvePr(root: string, number: number): Promise<void> {
    await this.#ghIn(root, ['pr', 'review', String(number), '--approve']);
  }

  async mergePr(root: string, number: number, expectedHeadSha: string, subject: string): Promise<void> {
    await this.#ghIn(root, [
      'pr', 'merge', String(number), '--merge', '--delete-branch',
      '--match-head-commit', expectedHeadSha, '--subject', subject,
    ]);
  }

  async createRelease(root: string, tag: string, targetSha: string, title: string, notes: string): Promise<string> {
    const out = await this.#ghIn(root, [
      'release', 'create', tag, '--target', targetSha, '--title', title, '--notes', notes,
    ]);
    return out.trim();
  }
}

function toCommit(item: Payload): Commit {
  return {
    sha: asText(item.sha) ?? '',
    date: asText(item.commit?.committer?.date)?.slice(0, 10),
    author: asText(item.commit?.author?.name),
    subject: textLines(asText(item.commit?.message) ?? '')[0] ?? '',
  };
}

/** `gh api --paginate` may print one JSON array per page; join them. */
export function parseConcatenated(text: string): Payload {
  if (text.trim() === '') return [];
  try {
    return JSON.parse(text);
  } catch {
    // Pages meet as `][`; inside a string that cannot follow a whole array.
    const items: Payload[] = [];
    let page = '';
    for (const piece of text.split(/(?<=\])\s*(?=\[)/)) {
      page += piece;
      try {
        items.push(...JSON.parse(page));
        page = '';
      } catch {
        // The split fell inside a string: keep adding pieces.
      }
    }
    if (page !== '') throw new Error('unexpected output, not a list of JSON arrays');
    return items;
  }
}

export function parsePr(item: Payload): PullRequest | undefined {
  if (typeof item?.number !== 'number' || typeof item.title !== 'string') return undefined;
  const mergeable = asText(item.mergeable);
  return {
    number: item.number,
    title: item.title,
    headRef: asText(item.headRefName) ?? '',
    baseRef: asText(item.baseRefName) ?? 'main',
    headSha: asText(item.headRefOid) ?? '',
    author: asText(item.author?.login) ?? '',
    mergeable: mergeable === 'MERGEABLE' ? 'mergeable' : mergeable === 'CONFLICTING' ? 'conflicting' : 'unknown',
    url: asText(item.url) ?? '',
    commitSubjects: (item.commits ?? [])
      .filter((commit: Payload) => asText(commit.messageHeadline) !== undefined)
      .map((commit: Payload) => fullSubject(commit.messageHeadline, asText(commit.messageBody) ?? '')),
  };
}

/** GitHub cuts long subjects with `…` and continues them in the body. */
function fullSubject(headline: string, body: string): string {
  const rest = textLines(body)[0] ?? '';
  return headline.endsWith('…') && rest.startsWith('…') ? headline.slice(0, -1) + rest.slice(1) : headline;
}

export function parsePrList(text: string): PullRequest[] {
  if (text.trim() === '') return [];
  const items = JSON.parse(text);
  if (!Array.isArray(items)) throw new Error('expected JSON array of pull requests');
  return items.flatMap(item => parsePr(item) ?? []);
}
