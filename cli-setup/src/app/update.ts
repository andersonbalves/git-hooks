// Moving every configuration to another release of the catalog.
import {compareReleases, type HooksCatalog, isRelease, keyOf} from '../domain/catalog.ts';
import {type Choice, fitted, isRecommendation, labelOf, listRecommended, nameOf, type Project, recommended, sameHook, variantsOf} from '../domain/project.ts';
import {toolOf} from '../domain/settings.ts';
import {isConfigured, isUnknown, reopen, type Setup} from './setup.ts';

export interface Update {
  rev: string;
  /** The setup at the target release; `missing` hooks are still selected. */
  setup: Setup;
  missing: {project: Project; choice: Choice}[];
  /** What was kept although the catalog changed. */
  notes: string[];
  /** Hooks this release recommends for the first time. */
  news: string[];
}

/** Whether some configuration is not at `rev` yet. */
export function isBehind(setup: Setup, rev: string): boolean {
  return setup.projects.some(project => isConfigured(setup, project) && project.rev !== rev);
}

/** The newest release, when some configuration is at an older one. A commit has no order among releases. */
export async function newerRelease(setup: Setup): Promise<string | undefined> {
  const newest = await setup.source.newest();
  if (newest === undefined) return undefined;
  const isOlder = ({rev}: Project) => isRelease(rev) && compareReleases(rev, newest) < 0;
  return setup.projects.some(project => isConfigured(setup, project) && isOlder(project)) ? newest : undefined;
}

export function planUpdate(setup: Setup, rev: string, catalog: HooksCatalog): Update {
  const update: Update = {rev, setup: {...setup, projects: []}, missing: [], notes: [], news: []};
  for (const old of setup.projects) {
    const project = reopen(setup, old, rev, catalog);
    update.setup.projects.push(project);
    if (!isConfigured(setup, old)) {
      project.choices = project.choices.filter(({source, hook}) => source === 'builtin' || catalog.hooks.has(hook.id));
      listRecommended(project);
      continue;
    }
    for (const choice of project.choices) {
      const label = labelOf(project, choice);
      if (choice.source === 'catalog' && !catalog.hooks.has(choice.hook.id)) {
        update.missing.push({project, choice});
        continue;
      }
      follow(old, project, choice, note => update.notes.push(`${label}: ${note}`));
      const fixed = choice.hook.additional_dependencies && toolOf(project, choice);
      const current = toolOf(project, {...choice, hook: {id: choice.hook.id}});
      if (fixed && current) update.notes.push(`${label}: ${fixed.name} stays at ${fixed.version}, the version you fixed (this release uses ${current.version})`);
    }

    const known = new Set(isUnknown(old.catalog) ? [] : recommended(old, 'strict').keys());
    listRecommended(project);
    if (isUnknown(old.catalog)) {
      update.notes.push(`${nameOf(project)}: ${old.rev} does not publish the hooks catalog, so new hooks cannot be compared`);
      continue;
    }
    for (const choice of project.choices) {
      const key = keyOf(choice.hook);
      if (choice.selected || known.has(key)) continue;
      choice.isNew = true;
      update.news.push(`${labelOf(project, choice)}: new in the \`${variantsOf(project, key)[0].level}\` level`);
    }
  }
  return update;
}

/** An entry that was the recommendation stays one; an adjusted one is kept. */
function follow(old: Project, project: Project, choice: Choice, note: (text: string) => void): void {
  const key = keyOf(choice.hook);
  const before = variantsOf(old, key);
  const same = before.findLast(item => isRecommendation(old, choice.hook, item.hook));
  const after = variantsOf(project, key);
  if (same) {
    const next = after.find(item => item.level === same.level);
    if (next && !isRecommendation(project, choice.hook, next.hook)) choice.hook = fitted(project, next.hook);
    return;
  }
  const changed = after.find(item => before.some(({level, hook}) => level === item.level && !sameHook(project, hook, item.hook)));
  if (changed) note(`keeps your changes; the recommendation is now ${JSON.stringify(changed.hook)}`);
}

export function dropMissing({missing}: Update): void {
  for (const {choice} of missing) choice.selected = false;
}
