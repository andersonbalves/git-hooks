// The standardized commit grammar, CalVer (`vYYYY.MM.DD.N`), PR summaries and
// `CHANGELOG.md` rendering. Matches the Python `catalog-commit-guard` hook.
import {type Category, type HookId, parseCategory, parseHookId, parseSlug, type RefName, type Slug} from './ids.ts';
import {textLines} from './text.ts';

const CHANGELOG_HEADER =
  '# Changelog\n\nAll notable changes to this pre-commit hook catalog are documented in this file.\n';

/** A CalVer release tag: `vYYYY.MM.DD.N` with `N >= 1`. */
export interface CalVer {
  /** `YYYY-MM-DD`. */
  date: string;
  seq: number;
}

function isRealDate(date: string): boolean {
  const parsed = new Date(`${date}T00:00:00Z`);
  return !Number.isNaN(parsed.getTime()) && parsed.toISOString().startsWith(date);
}

export function parseCalVer(value: string): CalVer {
  const match = /^v(\d{4})\.(\d{2})\.(\d{2})\.([1-9]\d{0,8})$/.exec(value);
  const date = match && `${match[1]}-${match[2]}-${match[3]}`;
  if (!match || !date || !isRealDate(date)) {
    throw new Error(`${JSON.stringify(value)} is not a valid CalVer tag: expected \`vYYYY.MM.DD.N\` with N >= 1`);
  }
  return {date, seq: Number(match[4])};
}

function tryCalVer(value: string): CalVer | undefined {
  try {
    return parseCalVer(value);
  } catch {
    return undefined;
  }
}

export function calVerText({date, seq}: CalVer): string {
  return `v${date.replaceAll('-', '.')}.${seq}`;
}

/** The next release of `date` given the existing repository tags. */
export function nextCalVer(date: string, tags: string[]): CalVer {
  const used = tags.map(tag => tryCalVer(tag.trim())).filter(version => version?.date === date);
  return {date, seq: Math.max(0, ...used.map(version => version?.seq ?? 0)) + 1};
}

/** Default work branch name (`feat/YYYYMMDD`) for a date. */
export function workBranchName(date: string): string {
  return `feat/${date.replaceAll('-', '')}`;
}

/** Whether `branch` is an active catalog work branch (`feat/*`). */
export function isWorkBranch(branch: string): boolean {
  return /^feat\/.*\S/.test(branch);
}

/** Standardized commits managed by the tool and validated by the guard. */
export type CatalogCommit =
  | {kind: 'mirror_add'; slug: Slug; reference: RefName}
  | {kind: 'mirror_bump'; slug: Slug; from: RefName; to: RefName}
  | {kind: 'mirror_remove'; slug: Slug}
  | {kind: 'mirror_enable'; slug: Slug; reference: RefName}
  | {kind: 'mirror_disable'; slug: Slug}
  | {kind: 'mirror_configure'; slug: Slug; detail: string}
  | {kind: 'originals_add'; category: Category; hook: HookId}
  | {kind: 'originals_update'; category: Category; target: string}
  | {kind: 'originals_remove'; category: Category; hook: HookId}
  | {kind: 'originals_fix'; category: Category; summary: string}
  | {kind: 'release'; version: CalVer};

/** Renders the exact Conventional Commit subject line. */
export function commitSubject(commit: CatalogCommit): string {
  switch (commit.kind) {
    case 'mirror_add':
      return `feat(mirror): add ${commit.slug}@${commit.reference}`;
    case 'mirror_bump':
      return `feat(mirror): bump ${commit.slug} from ${commit.from} to ${commit.to}`;
    case 'mirror_remove':
      return `feat(mirror): remove ${commit.slug}`;
    case 'mirror_enable':
      return `feat(mirror): enable ${commit.slug}@${commit.reference}`;
    case 'mirror_disable':
      return `feat(mirror): disable ${commit.slug}`;
    case 'mirror_configure':
      return `fix(mirror): configure ${commit.slug} (${commit.detail})`;
    case 'originals_add':
      return `feat(originals): add ${commit.hook} in ${commit.category}`;
    case 'originals_update':
      return `feat(originals): update ${commit.category}/${commit.target}`;
    case 'originals_remove':
      return `feat(originals): remove ${commit.hook} from ${commit.category}`;
    case 'originals_fix':
      return `fix(originals): ${commit.category} - ${commit.summary}`;
    case 'release':
      return `chore(release): ${calVerText(commit.version)}`;
  }
}

const GRAMMAR: [RegExp, (...groups: string[]) => CatalogCommit][] = [
  [/^chore\(release\): (\S+)$/, version => ({kind: 'release', version: parseCalVer(version)})],
  [
    /^feat\(mirror\): add ([^\s@]+)@(\S+)$/,
    (slug, reference) => ({kind: 'mirror_add', slug: parseSlug(slug), reference}),
  ],
  [
    /^feat\(mirror\): bump (\S+) from (\S+) to (\S+)$/,
    (slug, from, to) => ({kind: 'mirror_bump', slug: parseSlug(slug), from, to}),
  ],
  [/^feat\(mirror\): remove (\S+)$/, slug => ({kind: 'mirror_remove', slug: parseSlug(slug)})],
  [
    /^feat\(mirror\): enable ([^\s@]+)@(\S+)$/,
    (slug, reference) => ({kind: 'mirror_enable', slug: parseSlug(slug), reference}),
  ],
  [/^feat\(mirror\): disable (\S+)$/, slug => ({kind: 'mirror_disable', slug: parseSlug(slug)})],
  [
    /^fix\(mirror\): configure (\S+) \(([^()]+)\)$/,
    (slug, detail) => ({kind: 'mirror_configure', slug: parseSlug(slug), detail}),
  ],
  [
    /^feat\(originals\): add (\S+) in (\S+)$/,
    (hook, category) => ({kind: 'originals_add', category: parseCategory(category), hook: parseHookId(hook)}),
  ],
  [
    /^feat\(originals\): update ([^\s/]+)\/(\S+)$/,
    (category, target) => ({kind: 'originals_update', category: parseCategory(category), target}),
  ],
  [
    /^feat\(originals\): remove (\S+) from (\S+)$/,
    (hook, category) => ({kind: 'originals_remove', category: parseCategory(category), hook: parseHookId(hook)}),
  ],
  [
    /^fix\(originals\): (\S+) - (.*\S)$/,
    (category, summary) => ({kind: 'originals_fix', category: parseCategory(category), summary: summary.trim()}),
  ],
];

/** Parses a commit subject line back into a `CatalogCommit`, if it matches. */
export function parseCommitSubject(line: string): CatalogCommit | undefined {
  for (const [pattern, build] of GRAMMAR) {
    const match = pattern.exec(line.trim());
    if (!match) continue;
    try {
      return build(...match.slice(1));
    } catch {
      return undefined;
    }
  }
  return undefined;
}

const SECTIONS = {
  added: 'Mirrors — Added & Enabled',
  updated: 'Mirrors — Updated',
  removed: 'Mirrors — Removed & Disabled',
  configured: 'Mirrors — Configuration',
  originals: 'Originals',
  other: 'Tooling & Maintenance',
};

/** The section and line one subject contributes; releases and merges none. */
function note(raw: string): [keyof typeof SECTIONS, string] | undefined {
  const line = raw.trim();
  if (line === '' || line.startsWith('Merge ')) return undefined;
  const commit = parseCommitSubject(line);
  switch (commit?.kind) {
    case 'release':
      return undefined;
    case 'mirror_add':
      return ['added', `- **${commit.slug}** added at \`${commit.reference}\``];
    case 'mirror_enable':
      return ['added', `- **${commit.slug}** enabled at \`${commit.reference}\``];
    case 'mirror_bump':
      return ['updated', `- **${commit.slug}**: \`${commit.from}\` -> \`${commit.to}\``];
    case 'mirror_remove':
      return ['removed', `- **${commit.slug}** (removed)`];
    case 'mirror_disable':
      return ['removed', `- **${commit.slug}** (disabled)`];
    case 'mirror_configure':
      return ['configured', `- **${commit.slug}**: ${commit.detail}`];
    case 'originals_add':
      return ['originals', `- **${commit.category}**: added \`${commit.hook}\``];
    case 'originals_update':
      return ['originals', `- **${commit.category}**: updated \`${commit.target}\``];
    case 'originals_remove':
      return ['originals', `- **${commit.category}**: removed \`${commit.hook}\``];
    case 'originals_fix':
      return ['originals', `- **${commit.category}**: ${commit.summary}`];
    case undefined:
      return ['other', `- ${line}`];
  }
}

/** Markdown sections shared by PR descriptions, the changelog and releases. */
export function renderSections(subjects: string[]): string {
  const notes = subjects.flatMap(subject => {
    const found = note(subject);
    return found ? [found] : [];
  });
  const blocks = Object.entries(SECTIONS).flatMap(([section, title]) => {
    const items = notes.filter(([key]) => key === section).map(([, text]) => text);
    return items.length > 0 ? [`### ${title}\n\n${items.join('\n')}`] : [];
  });
  return blocks.join('\n\n') || '- No catalog changes recorded.';
}

export function prTitle(branch: string): string {
  return `chore(catalog): updates from ${branch}`;
}

export function renderPrBody(branch: string, subjects: string[]): string {
  const count = subjects.filter(subject => note(subject)).length;
  return `## Summary\n\nAutomated catalog batch from \`${branch}\` (${count} commit${count === 1 ? '' : 's'}).\n\n${renderSections(subjects)}\n`;
}

/** Merge commit subject for `gh pr merge --merge`. */
export function mergeCommitSubject(version: CalVer, prNumber: number): string {
  return `chore(release): ${calVerText(version)} (#${prNumber})`;
}

/** Reads back `mergeCommitSubject`. */
export function parseMergeCommitSubject(subject: string): {version: CalVer; number: number} | undefined {
  const match = /^chore\(release\): (\S+) \(#(\d+)\)$/.exec(subject.trim());
  const version = match && tryCalVer(match[1]);
  return match && version ? {version, number: Number(match[2])} : undefined;
}

/** Markdown body passed to `gh release create`. */
export function renderReleaseNotes(version: CalVer, subjects: string[]): string {
  return `## ${calVerText(version)} (${version.date})\n\n${renderSections(subjects)}\n`;
}

/** One `## [vYYYY.MM.DD.N] - YYYY-MM-DD` section for `CHANGELOG.md`. */
export function renderChangelogSection(version: CalVer, subjects: string[]): string {
  return `## [${calVerText(version)}] - ${version.date}\n\n${renderSections(subjects)}`;
}

/** Prepends (or initializes) the changelog with a version, idempotently. */
export function prependChangelog(existing: string | undefined, version: CalVer, subjects: string[]): string {
  const section = renderChangelogSection(version, subjects);
  if (existing === undefined || existing.trim() === '') return `${CHANGELOG_HEADER}\n${section}\n`;

  const stripped = withoutSection(existing, `## [${calVerText(version)}]`);
  const index = stripped.indexOf('\n## [');
  if (index >= 0) {
    return `${stripped.slice(0, index).trimEnd()}\n\n${section}\n\n${stripped.slice(index + 1).trimStart()}\n`;
  }
  if (stripped.startsWith('## [')) return `${CHANGELOG_HEADER}\n${section}\n\n${stripped.trim()}\n`;
  return `${stripped.trimEnd()}\n\n${section}\n`;
}

function withoutSection(markdown: string, marker: string): string {
  let skipping = false;
  return textLines(markdown)
    .filter(line => {
      if (line.startsWith('## [')) skipping = line.startsWith(marker);
      return !skipping;
    })
    .join('\n');
}
