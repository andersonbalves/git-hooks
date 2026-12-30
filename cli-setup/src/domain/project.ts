// A project: one folder with its own configuration, and the hooks chosen for it.
// Everything here works on values; reading and writing files is elsewhere.
import {isDeepStrictEqual} from 'node:util';
import type {BuildFiles, Need} from './build.ts';
import {type Definition, type Hook, type HooksCatalog, keyOf, type Level, LEVELS, type Profile, type Recommendation, type Source, upTo} from './catalog.ts';

export interface RepoEntry {
  repo: string;
  rev?: string;
  hooks: Hook[];
  [key: string]: unknown;
}

/** A prek configuration, as parsed from TOML or YAML. */
export interface Config {
  minimum_prek_version?: string;
  default_install_hook_types?: string[];
  default_stages?: string[];
  default_language_version?: Record<string, string>;
  repos: RepoEntry[];
  [key: string]: unknown;
}

export type Format = 'toml' | 'yaml';

export interface ConfigFile {
  /** Relative to the root of the repository. */
  path: string;
  format: Format;
  text: string;
  data: Config;
}

/** One line of the hooks screen: a hook that is, or could be, configured. */
export interface Choice {
  source: Source;
  hook: Hook;
  selected: boolean;
  /** Why a recommended hook is not selected. */
  reason?: string;
  /** Recommended by the target release and not by the configured one. */
  isNew?: boolean;
  /** Position in the file: repository and hook. */
  at?: [number, number];
}

export interface Project {
  /** Relative to the root of the repository; empty for the root itself. */
  dir: string;
  /** The file that led to each profile. `base` has none. */
  profiles: Map<string, string | undefined>;
  /** Parent folder that already has the same stacks. */
  coveredBy?: string;
  file?: ConfigFile;
  /** Whether this operation gives it a configuration. */
  included: boolean;
  level: Level;
  rev: string;
  catalog: HooksCatalog;
  choices: Choice[];
  /** Names of the files in the folder, and in it and its parents. */
  files: Set<string>;
  filesAbove: Set<string>;
  build: BuildFiles;
  /** The catalogs that may have written what git-hooks added to the build. */
  addedBy: HooksCatalog[];
}

export const nameOf = (project: Project): string => project.dir || 'whole repository';
export const labelOf = (project: Project, choice: Choice): string =>
  project.dir ? `${project.dir}:${keyOf(choice.hook)}` : keyOf(choice.hook);

/** `*` and `?` over one file name. */
export function matches(name: string, pattern: string): boolean {
  const source = pattern.replace(/[.+^${}()|[\]\\]/g, '\\$&').replaceAll('*', '.*').replaceAll('?', '.');
  return new RegExp(`^${source}$`).test(name);
}

// ------------------------------------------------------------ recommendations

export function profilesOf({catalog, profiles}: Pick<Project, 'catalog' | 'profiles'>): Profile[] {
  return catalog.profiles.filter(profile => profiles.has(profile.name));
}

/** Every recommendation for one hook, from the lightest level to the strictest. */
export function variantsOf(project: Project, key: string): Recommendation[] {
  return profilesOf(project)
    .flatMap(profile => profile.hooks)
    .filter(item => keyOf(item.hook) === key)
    .sort((a, b) => LEVELS.indexOf(a.level) - LEVELS.indexOf(b.level));
}

/** What the profiles recommend at a level; a later entry replaces its namesake. */
export function recommended(project: Pick<Project, 'catalog' | 'profiles'>, level: Level): Map<string, Recommendation> {
  const found = new Map<string, Recommendation>();
  for (const profile of profilesOf(project)) {
    for (const step of upTo(level)) {
      for (const item of profile.hooks) if (item.level === step) found.set(keyOf(item.hook), item);
    }
  }
  return found;
}

/** The recommendation that applies at the project's level, or the first above it. */
export function recommendationOf(project: Project, key: string): Recommendation | undefined {
  const variants = variantsOf(project, key);
  return variants.findLast(item => upTo(project.level).includes(item.level)) ?? variants[0];
}

/** The part a hook needs in a build that lacks its tool. */
export function needOf(project: Project, hook: Hook): Need | undefined {
  const {setup, inBuild} = variantsOf(project, keyOf(hook))[0] ?? {};
  return setup?.adds && !inBuild && hook.args?.includes(setup.adds.arg) ? {setup, part: setup.adds.part} : undefined;
}

/** Why a recommended hook should not be preselected here, if so. */
function objection(project: Project, {needs, unless, hook, setup, inBuild}: Recommendation): string | undefined {
  const found = (files: Set<string>, patterns: string[]) => [...files].find(file => patterns.some(p => matches(file, p)));
  if (needs.length > 0 && !found(project.files, needs)) return `needs ${needs.join(' or ')}`;
  const conflict = found(project.filesAbove, unless);
  if (conflict) return `${conflict} is in use`;
  if (setup?.optional && !inBuild) return setup.adds ? `adds ${setup.tool} to the build` : `${setup.tool} is not in the build`;
  const other = project.file?.data.repos.find(
    ({hooks}, r) => !project.choices.some(({at}) => at?.[0] === r) && hooks?.some(({id}) => id === hook.id),
  );
  return other && `already configured from ${other.repo}`;
}

/** Adds the recommended hooks that are not listed yet, unselected. */
export function listRecommended(project: Project): void {
  for (const [key] of recommended(project, 'strict')) {
    if (project.choices.some(({hook}) => keyOf(hook) === key)) continue;
    const item = recommendationOf(project, key) as Recommendation;
    project.choices.push({source: item.source, hook: fitted(project, item.hook), selected: false, reason: objection(project, item)});
  }
}

/**
 * Moves a project to a level. Hooks from outside the profiles stay, and so does
 * whatever the user adjusted in the ones that remain.
 */
export function changeLevel(project: Project, level: Level): void {
  listRecommended(project);
  const before = {...project};
  const target = recommended(project, level);
  project.level = level;
  for (const choice of project.choices) {
    const key = keyOf(choice.hook);
    if (variantsOf(project, key).length === 0) continue;
    const item = target.get(key);
    if (choice.selected && item) choice.hook = carryOver(before, choice.hook, item.hook);
    else if (item) Object.assign(choice, {hook: fitted(project, item.hook), selected: !choice.reason});
    else choice.selected = false;
  }
}

/** The new recommendation with the differences the user made to the old one. */
function carryOver(project: Project, hook: Hook, next: Hook): Hook {
  const key = keyOf(hook);
  const minimum = coverageIn(project, hook);
  const base = withCoverage(project, nearest(project, hook)?.hook ?? next, minimum);
  const result: Hook = structuredClone(withCoverage(project, next, minimum));
  for (const field of new Set([...Object.keys(hook), ...Object.keys(base)])) {
    if (field === 'id' || field === 'alias' || isDeepStrictEqual(hook[field], base[field])) continue;
    if (field === 'stages' && sameStages(project, hook, base)) {
      // The same stage written another way stays as it is, where it still fits.
      if (hook.stages && sameStages(project, hook, result)) result.stages = hook.stages;
      continue;
    }
    if (hook[field] === undefined) delete result[field];
    else result[field] = hook[field];
  }
  return keyOf(result) === key ? result : hook;
}

/** The variant a configured hook most likely came from. */
function nearest(project: Project, hook: Hook): Recommendation | undefined {
  const far = ({hook: other}: Recommendation) => {
    const base = withCoverage(project, other, coverageIn(project, hook));
    const args = new Set(hook.args ?? []).symmetricDifference(new Set(base.args ?? [])).size;
    const fields = new Set([...Object.keys(hook), ...Object.keys(base)]);
    return args + [...fields].filter(field => field !== 'args' && !isDeepStrictEqual(hook[field], base[field])).length;
  };
  const variants = variantsOf(project, keyOf(hook));
  return variants.sort((a, b) => far(a) - far(b) || LEVELS.indexOf(b.level) - LEVELS.indexOf(a.level))[0];
}

/** The level a configuration was made for, read from the hooks it has. */
export function levelOf(project: Project): Level {
  const levels = project.choices
    .filter(choice => choice.selected)
    .map(({hook}) => LEVELS.indexOf(nearest(project, hook)?.level ?? 'light'));
  return LEVELS[Math.max(0, ...levels)];
}

// -------------------------------------------------------------------- stages

const RUNS_FIRST = ['pre-commit', 'commit-msg', 'pre-push'];

/** The stages of a hook, `manual` aside; one that names none follows the file, or runs on commit. */
export function stagesOf({catalog, file}: Pick<Project, 'catalog' | 'file'>, hook: Hook): string[] {
  const named = hook.stages ?? catalog.hooks.get(hook.id)?.stages ?? [];
  const own = named.length > 0 ? named : (file?.data.default_stages ?? []);
  const stages = own.filter(stage => stage !== 'manual');
  return stages.length > 0 ? stages : own.length > 0 ? ['manual'] : ['pre-commit'];
}

/** The stage a hook is listed under. */
export function mainStage(project: Pick<Project, 'catalog' | 'file'>, hook: Hook): string {
  const stages = stagesOf(project, hook);
  return RUNS_FIRST.find(stage => stages.includes(stage)) ?? stages[0];
}

/** The Git hook types without which a hook would not do its job. */
export function neededTypes(project: Pick<Project, 'catalog' | 'file'>, hook: Hook): string[] {
  const stages = stagesOf(project, hook);
  return stages.includes('pre-commit') ? ['pre-commit'] : stages.filter(stage => stage !== 'manual');
}

function sameStages(project: Project, a: Hook, b: Hook): boolean {
  return new Set(stagesOf(project, a)).symmetricDifference(new Set(stagesOf(project, b))).size === 0;
}

/** Whether two entries mean the same, however their stage is written. */
export function sameHook(project: Project, a: Hook, b: Hook): boolean {
  return isDeepStrictEqual({...a, stages: undefined}, {...b, stages: undefined}) && sameStages(project, a, b);
}

/** The entry the catalog suggests for a hook: a profile's, or the hook as it is. */
export function suggestionFor(project: Project, hook: Hook): Hook {
  const {id, alias} = hook;
  return nearest(project, hook)?.hook ?? (alias === undefined ? {id} : {id, alias});
}

/** Whether an entry is a recommendation, as the catalog writes it or as this file needs it. */
export function isRecommendation(project: Project, hook: Hook, item: Hook): boolean {
  return sameHook(project, hook, item) || sameHook(project, hook, fitted(project, item));
}

/** Whether a hook differs from what the catalog suggests, by the user or by the stages of the file. */
export function isAdjusted(project: Project, hook: Hook): boolean {
  const suggestion = suggestionFor(project, hook);
  return !isRecommendation(project, hook, suggestion) || mainStage(project, hook) !== mainStage(project, fitted(project, suggestion));
}

/**
 * Without `default_stages: [pre-commit]`, a hook that names no stage would run
 * in all of them, so it gets one of its own.
 */
export function fitted(project: Project, hook: Hook): Hook {
  const definition = project.catalog.hooks.get(hook.id);
  if (hook.stages || (definition?.stages.length ?? 0) > 0) return hook;
  const stages = project.file ? project.file.data.default_stages : ['pre-commit'];
  return isDeepStrictEqual(stages, ['pre-commit']) ? hook : {...hook, stages: ['pre-commit']};
}

// ------------------------------------------------------------------ coverage

/** The profile and the template of the argument that holds a hook's minimum. */
function coverageTemplate(project: Project, key: string): string | undefined {
  return profilesOf(project).flatMap(profile => profile.coverage?.args[key] ?? [])[0];
}

function readTemplate(template: string, arg: string): number | undefined {
  const [before, after] = template.split('{}');
  if (!arg.startsWith(before) || !arg.endsWith(after)) return undefined;
  const number = arg.slice(before.length, arg.length - after.length);
  return /^\d+$/.test(number) ? Number(number) : undefined;
}

/** The minimum coverage a hook requires, when it has one. */
export function coverageIn(project: Project, hook: Hook): number | undefined {
  const template = coverageTemplate(project, keyOf(hook));
  if (template === undefined) return undefined;
  return hook.args?.map(arg => readTemplate(template, arg)).find(value => value !== undefined);
}

export function withCoverage(project: Project, hook: Hook, minimum: number | undefined): Hook {
  const template = coverageTemplate(project, keyOf(hook));
  if (template === undefined || minimum === undefined || !hook.args) return hook;
  const args = hook.args.map(arg => (readTemplate(template, arg) === undefined ? arg : template.replace('{}', `${minimum}`)));
  return {...hook, args};
}

export const definitionOf = ({catalog}: Pick<Project, 'catalog'>, hook: Hook): Definition | undefined => catalog.hooks.get(hook.id);

/** The short text of a hook. */
export function describe(project: Project, hook: Hook): string {
  return recommendationOf(project, keyOf(hook))?.summary ?? definitionOf(project, hook)?.description ?? '';
}
