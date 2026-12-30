// The hooks catalog as a release publishes it: every hook, the profiles, and
// what the maintainers decided about them.
export const HOOKS_CATALOG_FILE = 'config/generated/hooks-catalog.json';
/** Format 1 is from before hooks could add their tools to a build. */
const FORMATS = [1, 2];

export const LEVELS = ['light', 'default', 'strict'] as const;
export type Level = (typeof LEVELS)[number];
export const upTo = (level: Level): Level[] => LEVELS.slice(0, LEVELS.indexOf(level) + 1);

/** A hook entry of a prek configuration; keys this tool does not know are kept. */
export interface Hook {
  id: string;
  alias?: string;
  args?: string[];
  stages?: string[];
  exclude?: string;
  additional_dependencies?: string[];
  entry?: string;
  [key: string]: unknown;
}

/** What identifies a hook to the user: its alias, or its id without one. */
export const keyOf = (hook: Hook): string => hook.alias ?? hook.id;

interface Decided {
  /** Stages where the hook does its job; empty when the stage is fixed. */
  approved_stages: string[];
  needs: string[];
  unless: string[];
}

/** A hook the catalog exports. */
export interface Definition extends Decided {
  id: string;
  category: string;
  description: string;
  language: string;
  stages: string[];
  entry: string;
  args: string[];
  additional_dependencies: string[];
}

export type BuildTool = 'gradle' | 'maven';

/** The tool a hook needs in the build of the project. */
export interface BuildSetup {
  tool: string;
  /** Words that reveal it in a build file. */
  detect: string[];
  /** Preselect only when the build has it. */
  optional: boolean;
  /** Arguments to leave out when the build has it. */
  drop: string[];
  /** What to add when it does not, for a hook with the argument. */
  adds: {build: BuildTool; part: string; arg: string} | null;
}

export type Source = 'builtin' | 'catalog';

export interface Recommendation extends Decided {
  level: Level;
  source: Source;
  summary: string;
  setup?: BuildSetup | null;
  /** The project's own build has the tool of `setup`. */
  inBuild?: boolean;
  hook: Hook;
}

export interface Profile {
  name: string;
  detect: string[];
  ask: Record<Level, string[]>;
  /** Arguments that carry the minimum by hook key, `{}` being the number. */
  coverage: {args: Record<string, string>; file: string | null} | null;
  hooks: Recommendation[];
}

export interface HooksCatalog {
  minimumPrekVersion: string;
  hooks: Map<string, Definition>;
  categories: Record<string, string[]>;
  /** Text to add to each kind of build. */
  builds: Partial<Record<BuildTool, string>>;
  profiles: Profile[];
}

export function parseCatalog(text: string): HooksCatalog {
  const file = JSON.parse(text);
  if (!FORMATS.includes(file?.format)) {
    throw new Error(`the hooks catalog has format ${file?.format}, and this version of git-hooks reads up to ${FORMATS.at(-1)}: update git-hooks`);
  }
  return {
    minimumPrekVersion: file.minimum_prek_version,
    hooks: new Map(file.hooks.map((hook: Definition) => [hook.id, hook])),
    categories: file.categories,
    builds: file.builds ?? {},
    profiles: file.profiles,
  };
}

const RELEASE = /^v(\d{4})\.(\d{2})\.(\d{2})\.(\d+)$/;

export const isRelease = (revision: string): boolean => RELEASE.test(revision);

/** Orders release tags by their numbers, so that `.10` comes after `.3`. */
export function compareReleases(a: string, b: string): number {
  const [left, right] = [a, b].map(tag => RELEASE.exec(tag)?.slice(1).map(Number) ?? []);
  for (let i = 0; i < 4; i++) if (left[i] !== right[i]) return (left[i] ?? -1) - (right[i] ?? -1);
  return 0;
}

export function newestRelease(tags: string[]): string | undefined {
  return tags.filter(isRelease).sort(compareReleases).at(-1);
}

/** The ids closest to a misspelled one. */
export function closest(name: string, ids: Iterable<string>): string[] {
  return [...ids]
    .map(id => ({id, far: id.includes(name) || name.includes(id) ? 1 : distance(name, id)}))
    .filter(({far}) => far <= Math.max(2, name.length / 3))
    .sort((a, b) => a.far - b.far || a.id.length - b.id.length)
    .slice(0, 3)
    .map(({id}) => id);
}

/** Levenshtein distance. */
function distance(a: string, b: string): number {
  let row = Array.from({length: b.length + 1}, (_, i) => i);
  for (let i = 1; i <= a.length; i++) {
    const next = [i];
    for (let j = 1; j <= b.length; j++) {
      next[j] = Math.min(row[j] + 1, next[j - 1] + 1, row[j - 1] + (a[i - 1] === b[j - 1] ? 0 : 1));
    }
    row = next;
  }
  return row[b.length];
}
