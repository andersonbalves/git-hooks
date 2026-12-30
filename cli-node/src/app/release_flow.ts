// Finalizing the branch into a Pull Request, and publishing CalVer releases.
import {rmSync} from 'node:fs';
import {join} from 'node:path';
import {messageOf} from '../domain/ids.ts';
import {
  type CalVer,
  calVerText,
  commitSubject,
  isWorkBranch,
  mergeCommitSubject,
  nextCalVer,
  parseCommitSubject,
  parseMergeCommitSubject,
  prependChangelog,
  prTitle,
  renderChangelogSection,
  renderPrBody,
  renderReleaseNotes,
} from '../domain/release.ts';
import {readIfExists, writeAtomic} from '../infra/fs.ts';
import type {GitOps} from '../infra/git.ts';
import type {GitHubApi, PullRequest} from '../infra/github.ts';

const CHANGELOG = 'CHANGELOG.md';

const MERGEABLE_RETRIES = 5;
const MERGEABLE_WAIT_MS = 2000;

type Progress = (message: string) => void;

/** What `pr` would push and open. */
export interface PrPlan {
  branch: string;
  commitSubjects: string[];
  title: string;
  body: string;
  existingPr?: PullRequest;
}

export interface PrOutcome {
  number: number;
  url: string;
  updatedExisting: boolean;
}

/** What `release` would merge and publish. */
export interface ReleasePlan {
  pr: PullRequest;
  version: CalVer;
  commitSubjects: string[];
  changelogSection: string;
  releaseNotes: string;
  /** Set when the PR is already merged and only the tag and release are missing. */
  mergedSha?: string;
}

export interface ReleaseOutcome {
  version: CalVer;
  prNumber: number;
  mergeSha: string;
  releaseUrl: string;
  approved: boolean;
}

/** Plans the PR of the active `feat/*` branch, changing nothing. */
export async function planPr(root: string, git: GitOps, github: GitHubApi): Promise<PrPlan> {
  if (await git.isDirty(root)) {
    throw new Error('working tree has uncommitted changes; commit or clean them before finalizing the branch');
  }
  const branch = await git.currentBranch(root);
  if (!isWorkBranch(branch)) {
    throw new Error(`\`Finalize branch\` requires an active \`feat/*\` work branch (currently on \`${branch}\`)`);
  }
  const commitSubjects = await git.commitSubjectsSince(root, 'main');
  if (commitSubjects.length === 0) throw new Error(`\`${branch}\` has no commits ahead of \`main\``);
  return {
    branch,
    commitSubjects,
    title: prTitle(branch),
    body: renderPrBody(branch, commitSubjects),
    existingPr: await github.findOpenPr(root, branch, 'main'),
  };
}

/** Pushes the branch and opens, or updates, its Pull Request. */
export async function executePr(
  root: string,
  plan: PrPlan,
  git: GitOps,
  github: GitHubApi,
  progress: Progress,
): Promise<PrOutcome> {
  const {branch, title, body, existingPr} = plan;
  progress(`pushing \`${branch}\` to origin...`);
  await git.pushBranch(root, branch);
  if (existingPr) {
    progress(`updating existing PR #${existingPr.number}...`);
    await github.editPr(root, existingPr.number, title, body);
    return {number: existingPr.number, url: existingPr.url, updatedExisting: true};
  }
  progress('creating pull request against `main`...');
  const {number, url} = await github.createPr(root, 'main', branch, title, body);
  return {number, url, updatedExisting: false};
}

/**
 * The version a branch would release as. A failed earlier run may have left its
 * release commit on the branch: that version is kept until it is tagged.
 */
function releaseVersion(subjects: string[], tags: string[], today: string): CalVer {
  for (const subject of subjects.toReversed()) {
    const commit = parseCommitSubject(subject);
    if (commit?.kind !== 'release') continue;
    if (!tags.includes(calVerText(commit.version))) return commit.version;
    break;
  }
  return nextCalVer(today, tags);
}

/** Where the batch stands between the first commit and the published release. */
export interface ReleaseOverview {
  branch: string;
  dirty: boolean;
  /** Commits ahead of `main`, oldest first; the last `unpushed` are only local. */
  commits: string[];
  unpushed: number;
  openPrs: PullRequest[];
  /** A release merged into `main` but never tagged, with its PR. */
  unfinished?: {version: CalVer; number: number};
  version: CalVer;
  /** Empty when there is nothing to release yet. */
  changelog: string;
  githubError?: string;
}

/** The one action that moves the batch forward. */
export type NextStep =
  | {kind: 'commit_pending' | 'publish_unfinished' | 'finalize_branch' | 'choose_release' | 'nothing'}
  | {kind: 'release'; number: number}
  | {kind: 'blocked'; reason: string};

/** The open PR of the current branch. */
export function branchPr({openPrs, branch}: ReleaseOverview): PullRequest | undefined {
  return openPrs.find(pr => pr.headRef === branch);
}

export function nextStep(overview: ReleaseOverview): NextStep {
  const {branch, dirty, commits, unpushed, openPrs, unfinished, githubError} = overview;
  const onWorkBranch = isWorkBranch(branch);
  if (!onWorkBranch && !['main', 'master'].includes(branch) && openPrs.length === 0 && !unfinished) {
    return {kind: 'blocked', reason: `\`${branch}\` is not a release branch; switch to \`main\` or \`feat/*\``};
  }
  if (dirty) return {kind: 'commit_pending'};
  if (unfinished) return {kind: 'publish_unfinished'};
  if (onWorkBranch) {
    if (commits.length === 0) return {kind: 'nothing'};
    if (unpushed > 0) return {kind: 'finalize_branch'};
  }
  if (githubError !== undefined) return {kind: 'blocked', reason: `GitHub did not answer: ${githubError}`};
  const candidate = onWorkBranch ? branchPr(overview) : openPrs[0];
  if (!candidate) return {kind: onWorkBranch ? 'finalize_branch' : 'nothing'};
  if (!onWorkBranch && openPrs.length > 1) return {kind: 'choose_release'};
  if (candidate.mergeable === 'conflicting') {
    return {
      kind: 'blocked',
      reason: `PR #${candidate.number} conflicts with \`main\`; resolve the conflicts first`,
    };
  }
  return {kind: 'release', number: candidate.number};
}

/**
 * Reads the state of the batch. GitHub failures are part of the answer, so the
 * local half stays useful offline.
 */
export async function releaseOverview(
  root: string,
  today: string,
  git: GitOps,
  github: GitHubApi,
): Promise<ReleaseOverview> {
  const branch = await git.currentBranch(root);
  const dirty = await git.isDirty(root);
  const tags = await git.tags(root);
  const commits = isWorkBranch(branch) ? await git.commitSubjectsSince(root, 'main') : [];
  const unpushed = isWorkBranch(branch) ? await git.unpushedCount(root, branch) : 0;

  let githubError: string | undefined;
  const failed = (error: unknown) => {
    githubError ??= messageOf(error);
  };
  const openPrs = (await github.openPrs(root, 'main').catch(failed)) ?? [];
  const unfinished = await planUnfinishedRelease(root, git, github).catch(failed);
  let subjects = commits;
  if (commits.length === 0 && openPrs.length === 1) {
    subjects = await github.prDetails(root, openPrs[0].number).then(
      pr => pr.commitSubjects,
      () => [],
    );
  }
  const version = releaseVersion(subjects, tags, today);
  return {
    branch,
    dirty,
    commits,
    unpushed,
    openPrs,
    unfinished: unfinished ? {version: unfinished.version, number: unfinished.pr.number} : undefined,
    version,
    changelog: subjects.length === 0 ? '' : renderChangelogSection(version, subjects),
    githubError,
  };
}

function releasePlan(pr: PullRequest, version: CalVer, commitSubjects: string[], mergedSha?: string): ReleasePlan {
  return {
    pr,
    version,
    commitSubjects,
    changelogSection: renderChangelogSection(version, commitSubjects),
    releaseNotes: renderReleaseNotes(version, commitSubjects),
    mergedSha,
  };
}

/**
 * Finds a release that was merged into `main` but never tagged, because an
 * earlier run failed in between. Only the newest release merge counts, so old
 * deleted tags are left alone.
 */
export async function planUnfinishedRelease(
  root: string,
  git: GitOps,
  github: GitHubApi,
): Promise<ReleasePlan | undefined> {
  const tags = await git.tags(root);
  for (const {sha, subject} of await git.recentMainCommits(root)) {
    const merge = parseMergeCommitSubject(subject);
    if (!merge) continue;
    if (tags.includes(calVerText(merge.version))) return undefined;
    const pr = await github.prDetails(root, merge.number);
    return releasePlan(pr, merge.version, pr.commitSubjects, sha);
  }
  return undefined;
}

/** The PR once GitHub knows whether it conflicts, which it works out after each push. */
async function settledPr(root: string, prNumber: number, github: GitHubApi): Promise<PullRequest> {
  let pr = await github.prDetails(root, prNumber);
  for (let retry = 0; pr.mergeable === 'unknown' && retry < MERGEABLE_RETRIES; retry++) {
    await new Promise(resolve => setTimeout(resolve, MERGEABLE_WAIT_MS));
    pr = await github.prDetails(root, prNumber);
  }
  return pr;
}

/** Validates an open PR and prepares its version, changelog and notes. */
export async function planRelease(
  root: string,
  prNumber: number,
  today: string,
  git: GitOps,
  github: GitHubApi,
): Promise<ReleasePlan> {
  if (await git.isDirty(root)) {
    throw new Error('working tree has uncommitted changes; clean or commit them before generating a release');
  }
  // An untagged release would hand its version out twice, so it goes first.
  const unfinished = await planUnfinishedRelease(root, git, github);
  if (unfinished?.pr.number === prNumber) return unfinished;
  if (unfinished) {
    throw new Error(
      `release ${calVerText(unfinished.version)} was merged but never published; finish it first with \`harness-tui release --pr ${unfinished.pr.number}\``,
    );
  }
  const pr = await settledPr(root, prNumber, github);
  if (pr.baseRef !== 'main') throw new Error(`PR #${prNumber} targets \`${pr.baseRef}\` instead of \`main\``);
  if (pr.mergeable === 'conflicting') {
    throw new Error(
      `PR #${prNumber} (\`${pr.headRef}\`) has merge conflicts with \`main\`; resolve conflicts first`,
    );
  }
  if (pr.mergeable === 'unknown') {
    throw new Error(`GitHub has not confirmed that PR #${prNumber} (\`${pr.headRef}\`) can be merged; try again shortly`);
  }
  const subjects = pr.commitSubjects.length > 0 ? pr.commitSubjects : await git.commitSubjectsSince(root, 'main');
  return releasePlan(pr, releaseVersion(subjects, await git.tags(root), today), subjects);
}

/**
 * Commits the changelog on the PR branch, merges the PR, then tags `main` and
 * publishes the GitHub Release. Every step can fail and be retried: planning
 * again reuses the release commit already on the branch, and a merged but
 * untagged release skips straight to the tag.
 */
export async function executeRelease(
  root: string,
  plan: ReleasePlan,
  git: GitOps,
  github: GitHubApi,
  progress: Progress,
): Promise<ReleaseOutcome> {
  if (await git.isDirty(root)) {
    throw new Error('working tree has uncommitted changes; commit or clean them first');
  }
  const approved = plan.mergedSha === undefined && (await mergeReleasePr(root, plan, git, github, progress));

  progress('syncing local `main`...');
  const mainSha = await git.syncMain(root);
  const mergeSha = plan.mergedSha ?? mainSha;

  const tag = calVerText(plan.version);
  progress(`creating tag \`${tag}\` and GitHub Release...`);
  const releaseUrl = await github.createRelease(root, tag, mergeSha, tag, plan.releaseNotes);
  // Brings the new tag into the local clone; the release is already out.
  await git.tags(root).catch(() => []);
  return {version: plan.version, prNumber: plan.pr.number, mergeSha, releaseUrl, approved};
}

/** Everything up to the merge. Returns whether the PR was approved here. */
async function mergeReleasePr(
  root: string,
  plan: ReleasePlan,
  git: GitOps,
  github: GitHubApi,
  progress: Progress,
): Promise<boolean> {
  const {number, headRef, author} = plan.pr;
  progress(`checking out \`${headRef}\`...`);
  await git.checkoutPrBranch(root, headRef);
  const headSha = await commitAndPushChangelog(root, plan, git, progress);

  // GitHub refuses approving one's own Pull Request.
  const viewer = await github.viewerLogin(root).catch(() => '');
  const approve = viewer !== '' && author !== '' && viewer !== author;
  if (approve) {
    progress(`approving PR #${number}...`);
    await github.approvePr(root, number);
  }
  progress(`merging PR #${number} into \`main\` and deleting remote \`${headRef}\`...`);
  await github.mergePr(root, number, headSha, mergeCommitSubject(plan.version, number));
  return approve;
}

/**
 * Commits and pushes the changelog, undoing its own commit when either step
 * fails so a retry starts clean. Returns the head to merge; an up-to-date
 * changelog needs no new commit.
 */
async function commitAndPushChangelog(
  root: string,
  {version, commitSubjects, pr}: ReleasePlan,
  git: GitOps,
  progress: Progress,
): Promise<string> {
  const path = join(root, CHANGELOG);
  const existing = readIfExists(path);
  const updated = prependChangelog(existing, version, commitSubjects);
  if (existing === updated) return git.headSha(root);
  writeAtomic(path, updated);

  const subject = commitSubject({kind: 'release', version});
  progress(`committing ${CHANGELOG} (\`${subject}\`)...`);
  let sha: string;
  try {
    sha = await git.stageAndCommit(root, [CHANGELOG], subject);
  } catch (error) {
    try {
      await git.unstage(root, CHANGELOG);
      if (existing === undefined) rmSync(path);
      else writeAtomic(path, existing);
    } catch (cleanup) {
      throw new Error(`${messageOf(error)}\n${CHANGELOG} was left modified: ${messageOf(cleanup)}`);
    }
    throw error;
  }

  progress(`pushing \`${pr.headRef}\`...`);
  try {
    await git.pushBranch(root, pr.headRef);
  } catch (error) {
    try {
      await git.resetLastCommit(root);
    } catch (cleanup) {
      throw new Error(`${messageOf(error)}\nthe release commit was left unpushed: ${messageOf(cleanup)}`);
    }
    throw error;
  }
  return sha;
}
