// `check`: what upstream offers versus what each mirror pins.
import {type Catalog, type Mirror, selectMirrors} from '../domain/catalog.ts';
import {classify, type Decision, evaluate, type RefKind} from '../domain/check.ts';
import {CATALOG, errorFinding, findingLine} from '../domain/finding.ts';
import {messageOf, ownerOf, repoOf, type Slug} from '../domain/ids.ts';
import type {GitHubApi} from '../infra/github.ts';
import {available, missingTool} from '../infra/process.ts';

/** GitHub's rate limit tolerates it and the whole catalog takes seconds. */
const WORKERS = 6;

/** One mirror's answer; named as in the cache file. */
export interface MirrorCheck {
  slug: Slug;
  kind: RefKind;
  status: Decision;
  /** URL of the newest release, when the repository has one. */
  latest_release: string | null;
}

export function isOutdated(check: MirrorCheck): boolean {
  return check.status.decision === 'update_available';
}

/**
 * Checks the selected mirrors (all of them when `selectors` is empty). A mirror
 * that could not be asked is an `unreachable` answer, not a failure.
 */
export async function checkMirrors(
  catalog: Catalog,
  github: GitHubApi,
  selectors: string[] = [],
): Promise<MirrorCheck[]> {
  if (!(await available('gh'))) {
    const hint = 'install the GitHub CLI and run `gh auth login`; check talks to the GitHub API through it';
    throw new Error(findingLine(missingTool('gh', hint)));
  }
  let mirrors: Mirror[];
  try {
    mirrors = selectMirrors(catalog, selectors);
  } catch (error) {
    throw new Error(findingLine(errorFinding('operation_failed', CATALOG, messageOf(error))));
  }
  const checks: MirrorCheck[] = [];
  const queue = mirrors.entries();
  await Promise.all(
    Array.from({length: WORKERS}, async () => {
      for (const [index, mirror] of queue) checks[index] = await checkOne(github, mirror);
    }),
  );
  return checks;
}

async function checkOne(github: GitHubApi, {slug, reference, lock}: Mirror): Promise<MirrorCheck> {
  const owner = ownerOf(slug);
  const repo = repoOf(slug);
  try {
    const tags = (await github.tags(owner, repo)).map(tag => tag.name);
    const kind = classify(reference, tags);
    // A branch ref must be re-read; a tag or commit ref needs no extra call.
    const head = kind === 'branch' ? (await github.commitOf(owner, repo, reference))?.sha : undefined;
    const status = evaluate(reference, {tags, head, lockedCommit: lock?.commit});
    if (status.decision === 'update_available') {
      // Shown before anything is written; the proposal stands without them.
      const commit = await github.commitOf(owner, repo, status.target).catch(() => undefined);
      if (commit) Object.assign(status, {commit: commit.sha, date: commit.date ?? null});
    }
    const release = await github.latestRelease(owner, repo).catch(() => undefined);
    return {slug, kind, status, latest_release: release ?? null};
  } catch (error) {
    const status: Decision = {decision: 'unreachable', reason: messageOf(error)};
    return {slug, kind: 'branch', status, latest_release: null};
  }
}
