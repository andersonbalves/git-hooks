// From a repository and a catalog to the projects to configure, and from those
// to the files to write. The interface and the commands share all of it.
import {dirname} from 'node:path/posix';
import {type BuildPlan, fitCatalog, type Need, planBuild} from '../domain/build.ts';
import {type HooksCatalog, keyOf, type Source, upTo} from '../domain/catalog.ts';
import {UsageError} from '../domain/errors.ts';
import {
  changeLevel,
  type Choice,
  type Config,
  fitted,
  type Format,
  labelOf,
  levelOf,
  listRecommended,
  matches,
  nameOf,
  needOf,
  neededTypes,
  type Project,
  type RepoEntry,
} from '../domain/project.ts';
import {configName, createConfig, editConfig} from '../infra/config_file.ts';
import {CONFIG_NAMES, openRepository, readBuild, readConfig, type Repository} from '../infra/repository.ts';
import {CatalogSource, resolveAddress, sameAddress} from '../infra/source.ts';
import type {Change} from '../infra/write.ts';

export interface Setup {
  repository: Repository;
  source: CatalogSource;
  /** The root comes first, and is always included. */
  projects: Project[];
  /** Some configuration already uses the catalog. */
  configured: boolean;
  /** Format of the configurations to create. */
  format: Format;
  warnings: string[];
}

export interface LoadOptions {
  cwd: string;
  address?: string;
  rev?: string;
  /** A configured release without the hooks catalog is an answer, not an error. */
  forUpdate?: boolean;
}

const EMPTY: HooksCatalog = {minimumPrekVersion: '0.0.0', hooks: new Map(), categories: {}, builds: {}, profiles: []};
/** A release from before the hooks catalog existed. */
export const isUnknown = (catalog: HooksCatalog): boolean => catalog === EMPTY;

const folderOf = (path: string) => (dirname(path) === '.' ? '' : dirname(path));
const baseName = (path: string) => path.slice(path.lastIndexOf('/') + 1);

export async function loadSetup({cwd, address, rev, forUpdate}: LoadOptions): Promise<Setup> {
  const source = new CatalogSource(resolveAddress(address, cwd));
  const repository = await openRepository(cwd);
  const warnings: string[] = [];

  const read = (dir: string) => {
    const {file, ignored} = readConfig(repository.root, dir);
    if (file && ignored.length > 0) warnings.push(`${ignored.join(', ')} is ignored: prek uses ${file.path}`);
    return file;
  };
  const uses = (file: ReturnType<typeof read>) => catalogRepos(source, file?.data)[0];
  const files = new Map([['', read('')]]);
  for (const path of repository.files) {
    const dir = folderOf(path);
    if (CONFIG_NAMES.includes(baseName(path)) && !files.has(dir)) files.set(dir, read(dir));
  }
  const configuredDirs = [...files].filter(([, file]) => uses(file)).map(([dir]) => dir);
  const configured = configuredDirs.length > 0;
  const current = configured ? uses(files.get(configuredDirs[0]))?.rev : undefined;
  if (configured && typeof current !== 'string') throw new Error(`${files.get(configuredDirs[0])?.path} names no \`rev\` for the catalog`);

  const release = current ?? (await source.pin(rev));
  const catalogAt = async (revision: string) => (forUpdate ? ((await source.read(revision)) ?? EMPTY) : source.require(revision));
  const setup: Setup = {
    repository,
    source,
    projects: [],
    configured,
    format: files.get('')?.format ?? 'toml',
    warnings,
  };
  const main = await catalogAt(release);
  const found = detect(repository.files, main);
  for (const dir of [...new Set(['', ...found.keys(), ...configuredDirs])].sort()) {
    const file = files.get(dir);
    const own = uses(file)?.rev ?? release;
    const catalog = own === release ? main : await catalogAt(own);
    setup.projects.push(openProject(setup, dir, own, catalog, file));
  }
  return setup;
}

/** The repositories of a configuration that are the catalog. */
export function catalogRepos(source: CatalogSource, config: Config | undefined): RepoEntry[] {
  return config?.repos.filter(({repo}) => typeof repo === 'string' && sameAddress(repo, source.address)) ?? [];
}

export const isConfigured = (setup: Setup, project: Project): boolean => catalogRepos(setup.source, project.file?.data).length > 0;

/** Folders with a known stack, and the file that gave each one away. */
function detect(files: string[], catalog: HooksCatalog): Map<string, Map<string, string>> {
  const found = new Map<string, Map<string, string>>();
  for (const file of files) {
    for (const {name, detect} of catalog.profiles) {
      if (!detect.some(pattern => matches(baseName(file), pattern))) continue;
      const dir = folderOf(file);
      const profiles = found.get(dir) ?? new Map<string, string>();
      if (!profiles.has(name)) profiles.set(name, file);
      found.set(dir, profiles);
    }
  }
  return found;
}

const parentsOf = (dir: string): string[] => (dir === '' ? [] : [folderOf(dir), ...parentsOf(folderOf(dir))]);

/** A project as its folder and its configuration describe it. */
function openProject(setup: Setup, dir: string, rev: string, catalog: HooksCatalog, file: Project['file']): Project {
  const {files} = setup.repository;
  const found = detect(files, catalog);
  const profiles = new Map<string, string | undefined>(found.get(dir));
  if (dir === '') profiles.set('base', undefined);
  const parentWith = (name: string) => parentsOf(dir).find(parent => found.get(parent)?.has(name));
  const covered = dir === '' ? [] : [...profiles.keys()].map(parentWith);
  const coveredBy = profiles.size > 0 && covered.every(parent => parent !== undefined) ? covered[0] : undefined;
  // Of a folder with several stacks, only the ones a parent does not handle.
  if (coveredBy === undefined && dir !== '') for (const name of profiles.keys()) if (parentWith(name) !== undefined) profiles.delete(name);

  const names = (dirs: string[]) => new Set(files.filter(path => dirs.includes(folderOf(path))).map(baseName));
  const build = readBuild(setup.repository, dir);
  const project: Project = {
    dir,
    profiles,
    coveredBy,
    file,
    included: true,
    level: 'default',
    rev,
    catalog: fitCatalog(catalog, build),
    choices: [],
    files: names([dir]),
    filesAbove: names([dir, ...parentsOf(dir)]),
    build,
    addedBy: [catalog],
  };
  file?.data.repos.forEach(({repo, hooks}, r) => {
    const source: Source | undefined = repo === 'builtin' ? 'builtin' : catalogRepos(setup.source, file.data).some(item => item === file.data.repos[r]) ? 'catalog' : undefined;
    if (source) hooks?.forEach((hook, h) => project.choices.push({source, hook, selected: true, at: [r, h]}));
  });
  if (isConfigured(setup, project)) {
    project.level = levelOf(project);
    listRecommended(project);
  } else {
    project.included = dir === '' || (!setup.configured && coveredBy === undefined);
    changeLevel(project, 'default');
    // The root of a configured repository gets a file, not hooks nobody asked for.
    if (dir === '' && setup.configured) for (const choice of project.choices) choice.selected = choice.at !== undefined;
  }
  return project;
}

/** Moves a project to another release, keeping what was chosen. The original stays as it was, for who cancels. */
export function reopen(setup: Setup, project: Project, rev: string, catalog: HooksCatalog): Project {
  const next = openProject({...setup, configured: true}, project.dir, rev, catalog, project.file);
  return {...next, included: project.included, level: project.level, addedBy: [...project.addedBy, catalog], choices: selectedOf(project).map(choice => ({...choice}))};
}

export function findProject(setup: Setup, name: string): Project {
  const dir = name.replace(/^\.\/?/, '').replace(/\/+$/, '');
  const project = setup.projects.find(item => item.dir === dir);
  if (project) return project;
  const known = setup.projects.map(item => item.dir || '.').join(', ');
  throw new UsageError(`\`${name}\` is not a project of this repository; the ones found are ${known}`);
}

// ------------------------------------------------------------------ planning

/** Git hook types in the order they are written. */
const TYPES = ['pre-commit', 'pre-merge-commit', 'prepare-commit-msg', 'commit-msg', 'post-commit', 'pre-push', 'pre-rebase', 'post-checkout', 'post-merge', 'post-rewrite'];
const RUNTIMES = ['golang', 'node', 'python', 'rust'];

export interface Plan {
  changes: Change[];
  /** What the build did not allow, and what was kept in it. */
  notes: string[];
  /** The setup without the hooks that the build left out. */
  setup: Setup;
}

type ChoiceNeed = Need & {choice: Choice};

/** What the selected hooks need from the build of their project. */
export function planBuildOf(project: Project): BuildPlan<ChoiceNeed> {
  const needs: Record<'gradle' | 'maven', ChoiceNeed[]> = {gradle: [], maven: []};
  for (const choice of selectedOf(project)) {
    const need = needOf(project, choice.hook);
    if (need?.setup.adds) needs[need.setup.adds.build].push({...need, choice});
  }
  return planBuild(project.build, needs, project.catalog, project.addedBy);
}

export const planChanges = (setup: Setup): Change[] => planSetup(setup).changes;

/** The files that would change; nothing is written. */
export function planSetup(setup: Setup): Plan {
  const notes: string[] = [];
  const buildChanges: Change[] = [];
  const projects = setup.projects.map(project => {
    if (!project.included) return project;
    const {edits, blocked, notes: kept} = planBuildOf(project);
    const inProject = (path: string) => (project.dir ? `${project.dir}/${path}` : path);
    for (const [path, after] of edits) buildChanges.push({path: inProject(path), before: project.build.get(path), after});
    notes.push(...kept.map(note => (project.dir ? `${project.dir}: ${note}` : note)));
    for (const [{choice}, {why, fix}] of blocked) notes.push(`${labelOf(project, choice)} ${choice.at ? 'needs your help' : 'was left out'}: ${why}. ${fix}`);
    // One already configured stays: removing it is up to the user.
    const without = new Set([...blocked.keys()].map(({choice}) => choice).filter(({at}) => !at));
    return without.size === 0 ? project : {...project, choices: project.choices.map(choice => (without.has(choice) ? {...choice, selected: false} : choice))};
  });
  const included = projects.filter(project => project.included);
  const types = new Set(included.flatMap(project => selectedOf(project).flatMap(({hook}) => neededTypes(project, hook))));
  const changes = included.flatMap((project): Change[] => {
    const next = nextConfig(setup, project, types);
    const {file, dir} = project;
    if (file) {
      const after = editConfig(file, next);
      return after === file.text ? [] : [{path: file.path, before: file.text, after}];
    }
    const name = configName(setup.format);
    return [{path: dir ? `${dir}/${name}` : name, after: createConfig(setup.format, next)}];
  });
  return {changes: [...changes, ...buildChanges], notes, setup: {...setup, projects}};
}

export const selectedOf = (project: Project): Choice[] => project.choices.filter(choice => choice.selected);

function nextConfig(setup: Setup, project: Project, types: Set<string>): Config {
  const {file, catalog, rev, dir} = project;
  const selected = selectedOf(project);
  const languages = selected.flatMap(({source, hook}) => (source === 'catalog' ? (catalog.hooks.get(hook.id)?.language ?? []) : [])).filter(name => RUNTIMES.includes(name));
  const repoOf = (source: Source): RepoEntry => (source === 'builtin' ? {repo: 'builtin', hooks: []} : {repo: setup.source.address, rev, hooks: []});

  if (!file) {
    const repos = (['builtin', 'catalog'] as const).flatMap(source => {
      const hooks = selected.filter(choice => choice.source === source).map(({hook}) => hook);
      return hooks.length > 0 ? [{...repoOf(source), hooks}] : [];
    });
    const runtimes = Object.fromEntries([...new Set(languages)].sort().map(name => [name, 'system']));
    return {
      minimum_prek_version: catalog.minimumPrekVersion,
      ...(dir === '' ? {default_install_hook_types: ordered(['pre-commit', ...types])} : {}),
      default_stages: ['pre-commit'],
      ...(languages.length > 0 ? {default_language_version: runtimes} : {}),
      repos,
    };
  }

  const next = structuredClone(file.data);
  const ours = catalogRepos(setup.source, next);
  for (const repo of ours) repo.rev = rev;
  next.repos.forEach((repo, r) => {
    if (repo.repo !== 'builtin' && !ours.includes(repo)) return;
    repo.hooks = (repo.hooks ?? []).flatMap((_, h) => selected.find(({at}) => at?.[0] === r && at[1] === h)?.hook ?? []);
  });
  for (const {source, hook, at} of selected) {
    if (at) continue;
    let repo = source === 'builtin' ? next.repos.find(item => item.repo === 'builtin') : ours[0];
    if (!repo) {
      repo = repoOf(source);
      next.repos.push(repo);
      if (source === 'catalog') ours.push(repo);
    }
    repo.hooks.push(fitted(project, hook));
  }
  // A repository whose last hook was removed goes too.
  next.repos = next.repos.filter(repo => (repo.repo !== 'builtin' && !ours.includes(repo)) || repo.hooks.length > 0);

  if (dir === '') {
    const installed = next.default_install_hook_types ?? ['pre-commit'];
    const missing = [...types].filter(type => !installed.includes(type));
    if (missing.length > 0) next.default_install_hook_types = [...installed, ...ordered(missing)];
  }
  // Where every runtime comes from the system, a new one does too.
  const runtimes = next.default_language_version;
  if (runtimes && Object.values(runtimes).every(version => version === 'system')) {
    for (const {source, hook, at} of selected) {
      const language = source === 'catalog' && !at ? catalog.hooks.get(hook.id)?.language : undefined;
      if (language && RUNTIMES.includes(language)) runtimes[language] ??= 'system';
    }
  }
  return next;
}

function ordered(types: string[]): string[] {
  return [...new Set(types)].sort((a, b) => TYPES.indexOf(a) - TYPES.indexOf(b));
}

// ----------------------------------------------------- what else to tell

export interface RelevantCategory {
  name: string;
  /** Ids of its hooks. */
  hooks: string[];
  /** One file that makes it relevant. */
  file: string;
}

/** Categories with files in the repository and no hook in use. */
export function relevantCategories({projects, repository}: Setup): RelevantCategory[] {
  const {catalog} = projects[0];
  const used = new Set(projects.filter(({included}) => included).flatMap(project => selectedOf(project).map(({hook}) => catalog.hooks.get(hook.id)?.category)));
  return Object.entries(catalog.categories).flatMap(([name, patterns]) => {
    const file = repository.files.find(path => patterns.some(pattern => matches(baseName(path), pattern)));
    const hooks = [...catalog.hooks.values()].filter(({category}) => category === name).map(({id}) => id);
    return file && hooks.length > 0 && !used.has(name) ? [{name, hooks, file}] : [];
  });
}

/** What to settle with the owner of the repository, for the chosen levels. */
export function openQuestions({projects}: Setup): string[] {
  const questions = projects.filter(({included}) => included).flatMap(({dir, catalog, profiles, level}) =>
    catalog.profiles
      .filter(({name}) => profiles.has(name))
      .flatMap(({ask}) => upTo(level).flatMap(step => ask[step]))
      .map(question => (dir ? `${dir}: ${question}` : question)),
  );
  return [...new Set(questions)];
}

/** Detected projects that nobody configured, except the ones a parent handles. */
export function newProjects(setup: Setup): Project[] {
  return setup.projects.filter(project => project.dir !== '' && !project.included && project.coveredBy === undefined && !isConfigured(setup, project));
}

/** Finds a chosen hook by alias or id, as `project:hook` or `hook`. */
export function findChoice(setup: Setup, name: string): {project: Project; choice: Choice} {
  const {project, key} = splitName(setup, name);
  const selected = selectedOf(project);
  const byKey = selected.filter(({hook}) => keyOf(hook) === key);
  const found = byKey.length > 0 ? byKey : selected.filter(({hook}) => hook.id === key);
  if (found.length === 1) return {project, choice: found[0]};
  if (found.length === 0) throw new UsageError(`\`${key}\` is not configured in ${nameOf(project)}`);
  throw new UsageError(`${found.length} hooks have the id \`${key}\`: use one of their aliases, ${found.map(({hook}) => keyOf(hook)).join(', ')}`);
}

export function splitName(setup: Setup, name: string): {project: Project; key: string} {
  const at = name.lastIndexOf(':');
  return {project: findProject(setup, at === -1 ? '' : name.slice(0, at)), key: name.slice(at + 1)};
}
