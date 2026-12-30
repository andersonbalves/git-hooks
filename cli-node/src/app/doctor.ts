// The doctor: everything `verify` checks plus environment and freshness.
import {join} from 'node:path';
import {type Catalog, LOCK_FILE} from '../domain/catalog.ts';
import {placeholderFindings} from '../domain/config.ts';
import {type Finding, sortFindings, warningFinding} from '../domain/finding.ts';
import {messageOf, ownerOf, repoOf, type Slug} from '../domain/ids.ts';
import {today} from '../infra/clock.ts';
import {emptyDirs, writeAtomic} from '../infra/fs.ts';
import type {GitHubApi} from '../infra/github.ts';
import {available, missingTool} from '../infra/process.ts';
import {lockText} from '../infra/yaml/emit.ts';
import {verifyCatalog} from './verify.ts';

/** How stale a sync may be before the doctor says so. */
const STALE_AFTER_DAYS = 90;
const DAY = 24 * 60 * 60 * 1000;

/** The offline report. */
export async function diagnose(root: string, catalog: Catalog): Promise<Finding[]> {
  const {findings} = verifyCatalog(root, catalog);
  let empty: string[] = [];
  try {
    empty = emptyDirs(root, catalog.config.sourceRoot);
  } catch {
    // A missing source root is already in the report.
  }
  for (const dir of empty) {
    findings.push(
      warningFinding(
        'empty_directory',
        dir,
        `${dir}/ is empty; a leftover of a removed mirror`,
        `delete it: rmdir ${dir}`,
      ),
    );
  }
  findings.push(...placeholderFindings(catalog.config));
  if (!(await available('gh'))) {
    // Only the network commands need it, so here it is a warning.
    const hint = 'install the GitHub CLI; `check` and `update` talk to the API through it';
    findings.push({...missingTool('gh', hint), severity: 'warning'});
  }
  for (const {slug, lock} of catalog.mirrors) {
    if (lock?.synced === undefined) continue;
    const age = Math.round((Date.parse(today()) - Date.parse(lock.synced)) / DAY);
    if (age <= STALE_AFTER_DAYS) continue;
    findings.push(
      warningFinding(
        'synced_long_ago',
        slug,
        `last synced ${age} days ago (${lock.synced})`,
        `run \`harness-tui sync ${slug}\``,
      ),
    );
  }
  return sortFindings(findings);
}

/** The fix the doctor can apply on its own: fill missing default branches. */
export async function fixBranches(
  root: string,
  catalog: Catalog,
  github: GitHubApi,
  progress: (message: string) => void,
): Promise<Slug[]> {
  const fixed: Slug[] = [];
  for (const {slug, lock, dir} of catalog.mirrors) {
    if (!lock || lock.branch !== undefined) continue;
    const info = await github.repo(ownerOf(slug), repoOf(slug)).catch(error => {
      throw new Error(`${slug}: ${messageOf(error)}`);
    });
    if (info.defaultBranch === undefined) continue;
    writeAtomic(join(root, dir, LOCK_FILE), lockText({...lock, branch: info.defaultBranch}));
    progress(`${slug}: branch set to \`${info.defaultBranch}\``);
    fixed.push(slug);
  }
  return fixed;
}
