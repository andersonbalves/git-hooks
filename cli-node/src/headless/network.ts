// Output for the commands that talk to GitHub or prepare a commit.
import type {MirrorCheck} from '../app/check.ts';
import {isOutdated} from '../app/check.ts';
import type {ManifestEdit} from '../app/edit.ts';
import type {PrPlan, ReleasePlan} from '../app/release_flow.ts';
import {type DiffMarker, diffLines} from '../app/text_diff.ts';
import type {UpdatePlan} from '../app/update.ts';
import {type Catalog, findMirror} from '../domain/catalog.ts';
import {shortSha, type Slug} from '../domain/ids.ts';
import {pinList} from '../domain/manifest.ts';
import {calVerText} from '../domain/release.ts';
import type {Comparison} from '../infra/github.ts';
import type {Role} from '../theme.ts';
import type {Ui} from './ui.ts';

const MAX_COMMITS = 30;

/** The human table for `check`: each answer next to the pinned ref. */
export function printChecks(ui: Ui, catalog: Catalog, checks: MirrorCheck[]): void {
  for (const {slug, status} of checks) {
    const name = slug.padEnd(40);
    const reference = findMirror(catalog, slug)?.reference;
    switch (status.decision) {
      case 'up_to_date':
        ui.out(`${name} ${ui.paint('success', 'up to date')} ${ui.paint('muted', `at ${reference}`)}`);
        break;
      case 'update_available': {
        const date = status.date === null ? '' : `  (${status.date})`;
        const commit = status.commit === null ? '' : `  ${shortSha(status.commit)}`;
        ui.out(ui.paint('warning', `${name} ${'update'.padEnd(10)} → ${status.target}${date}${commit}`));
        ui.out(ui.paint('muted', `  currently at ${reference}`));
        break;
      }
      case 'unreachable':
        ui.out(`${name} ${ui.paint('error', 'unreachable')}`);
        ui.err(`  ${ui.paint('muted', status.reason)}`);
    }
  }
  const outdated = checks.filter(isOutdated).length;
  const unreachable = checks.filter(check => check.status.decision === 'unreachable').length;
  const current = checks.length - outdated - unreachable;
  ui.out(
    `\n${checks.length} mirrors: ${ui.paint('warning', `${outdated}`)} with updates, ${ui.paint('error', `${unreachable}`)} unreachable, ${ui.paint('success', `${current}`)} up to date`,
  );
}

/** The move of one mirror, before confirmation. */
export function printPlan(ui: Ui, {slug, from, to, targetDate, pinBumps}: UpdatePlan): void {
  const date = targetDate === undefined ? '' : ` (${targetDate})`;
  ui.out(ui.paint('warning', `${slug}: ${from} → ${to}${date}`));
  for (const bump of pinBumps) {
    ui.out(`  pin \`${bump.hook}\`: ${pinList(bump.from).join(', ')} → ${pinList(bump.to).join(', ')}`);
  }
}

const DIFF_ROLES: Record<DiffMarker, Role> = {'+': 'diff_add', '-': 'diff_remove', ' ': 'muted'};

export function printManifestDiff(ui: Ui, {before, after}: ManifestEdit): void {
  ui.out(ui.paint('diff_meta', '--- config/mirrors.yaml (diff) ---'));
  for (const {marker, text} of diffLines(before, after)) ui.out(ui.paint(DIFF_ROLES[marker], marker + text));
}

/** What a compare between two versions found. */
export function printComparison(ui: Ui, slug: Slug, {commits, files, htmlUrl, truncated}: Comparison): void {
  ui.out(ui.paint('diff_meta', `${slug}: ${htmlUrl}`));
  for (const {sha, date, subject} of commits.slice(0, MAX_COMMITS)) {
    ui.out(`  ${shortSha(sha)} ${date ?? ''} ${ui.paint('muted', subject)}`);
  }
  if (truncated) ui.out(`  ... and more (the compare API truncated ${commits.length} commits)`);
  const hooksFile = files.find(file => file.name.includes('pre-commit-hooks'));
  if (hooksFile) ui.out(ui.paint('warning', `hooks file changed: ${hooksFile.name}, ${hooksFile.status}`));
  ui.out(`files touched: ${files.map(file => file.name).join(', ')}`);
}

export function printPrPlan(ui: Ui, {branch, existingPr, title, body}: PrPlan): void {
  const action = existingPr ? `update PR #${existingPr.number} (${existingPr.url})` : 'open new PR -> main';
  ui.out(ui.paint('diff_meta', `--- ${branch} (${action}) ---`));
  ui.out(`title: ${ui.paint('warning', title)}`);
  ui.out(`\n${body.trimEnd()}`);
}

export function printReleasePlan(ui: Ui, {version, pr, mergedSha, changelogSection}: ReleasePlan): void {
  const tag = calVerText(version);
  ui.out(
    ui.paint('diff_meta', `--- release ${tag} from PR #${pr.number} (\`${pr.headRef}\` by @${pr.author}) ---`),
  );
  ui.out(
    mergedSha === undefined
      ? `commit: ${ui.paint('warning', `chore(release): ${tag}`)}`
      : `resuming: PR already merged at ${shortSha(mergedSha)}; only the tag and GitHub Release are missing`,
  );
  ui.out(`\n${changelogSection.trimEnd()}`);
}
