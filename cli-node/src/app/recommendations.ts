// `config/recommendations.yaml`: what the hooks cannot say about themselves.
// Which ones to pick per stack and level, and the facts a person decided: short
// texts, safe stages, and the files that make a hook or category relevant.
import {join} from 'node:path';
import type {Catalog} from '../domain/catalog.ts';
import {errorFinding, type Finding} from '../domain/finding.ts';
import {descriptionOf, type Hook, isObject, type Json, type JsonObject, listOf, stagesOf} from '../domain/hook.ts';
import {messageOf} from '../domain/ids.ts';
import type {Export} from '../domain/policy.ts';
import {readIfExists} from '../infra/fs.ts';
import {parseYaml, type YamlNode} from '../infra/yaml/parse.ts';

export const RECOMMENDATIONS_FILE = 'config/recommendations.yaml';
export const LEVELS = ['light', 'default', 'strict'] as const;
/** The builds that consumer tools know how to change. */
export const BUILD_TOOLS = ['gradle', 'maven'] as const;
export type BuildTool = (typeof BUILD_TOOLS)[number];
export type Level = (typeof LEVELS)[number];
const STAGES = ['pre-commit', 'pre-merge-commit', 'commit-msg', 'prepare-commit-msg', 'pre-push', 'pre-rebase', 'post-checkout', 'post-commit', 'post-merge', 'post-rewrite'];

/** The tool a hook needs in the project's build. */
export interface BuildSetup {
  tool: string;
  /** Words that reveal the tool in a build file. */
  detect: string[];
  /** Preselect only when the tool is in the build. */
  optional: boolean;
  /** Arguments to leave out when the tool is in the build. */
  drop: string[];
  /** What to add when it is not, for a hook that has the argument. */
  adds?: {build: BuildTool; part: string; arg: string};
}

/** What a person decided about one hook. */
export interface Facts {
  summary?: string;
  /** The stages where the hook does its job; absent when nobody checked. */
  stages?: string[];
  /** Preselect only when one of these exists in the project. */
  needs: string[];
  /** Do not preselect when one of these exists in the project or above it. */
  unless: string[];
  setup?: BuildSetup;
}

/** One recommended hook; `hook` is the entry to copy into a configuration. */
export interface Recommendation {
  level: Level;
  source: 'builtin' | 'catalog';
  id: string;
  /** The alias, or the id without one: what a later level replaces. */
  key: string;
  hook: JsonObject;
}

export interface Coverage {
  /** By hook key: the argument that carries the minimum, `{}` being the number. */
  args: Map<string, string>;
  /** Project file that holds a minimum of its own. */
  file?: string;
}

export interface Profile {
  name: string;
  detect: string[];
  ask: Map<Level, string[]>;
  coverage?: Coverage;
  hooks: Recommendation[];
}

export interface Recommendations {
  minimumPrekVersion: string;
  /** File patterns by category. */
  categories: Map<string, string[]>;
  /** Text to add per build, one part per tool between `@ <part>` and `@ end` comments. */
  builds: Map<BuildTool, string>;
  facts: Map<string, Facts>;
  profiles: Profile[];
}

/** The file as text; a repository without it recommends nothing. */
export function recommendationsText(root: string): string | undefined {
  return readIfExists(join(root, RECOMMENDATIONS_FILE));
}

const texts = (node: YamlNode | undefined): string[] => node?.list().map(item => item.text()) ?? [];

function parseRecommendations(text: string): Recommendations {
  return parseYaml(text, root => {
    const fields = root.fields(['minimum_prek_version', 'categories', 'builds', 'hooks', 'profiles']);
    const version = fields.get('minimum_prek_version') ?? root.fail('missing field `minimum_prek_version`');
    if (!/^\d+\.\d+\.\d+$/.test(version.text())) version.fail('expected a version such as 0.6.1');
    const profiles = fields.get('profiles') ?? root.fail('missing field `profiles`');
    return {
      minimumPrekVersion: version.text(),
      categories: new Map([...(fields.get('categories')?.entries() ?? [])].map(([name, node]) => [name, texts(node)])),
      builds: new Map([...(fields.get('builds')?.fields([...BUILD_TOOLS]) ?? [])].map(([name, node]) => [name as BuildTool, node.text()])),
      facts: new Map([...(fields.get('hooks')?.entries() ?? [])].map(([key, node]) => [key, parseFacts(node)])),
      profiles: [...profiles.entries()].map(([name, node]) => parseProfile(name, node)),
    };
  });
}

function parseFacts(node: YamlNode): Facts {
  const fields = node.fields(['summary', 'stages', 'needs', 'unless', 'setup']);
  return {
    summary: fields.get('summary')?.text(),
    stages: fields.get('stages')?.list().map(item => {
      const stage = item.text();
      return STAGES.includes(stage) ? stage : item.fail(`unknown stage \`${stage}\``);
    }),
    needs: texts(fields.get('needs')),
    unless: texts(fields.get('unless')),
    setup: fields.has('setup') ? parseSetup(fields.get('setup') as YamlNode) : undefined,
  };
}

function parseSetup(node: YamlNode): BuildSetup {
  const fields = node.fields(['tool', 'detect', 'optional', 'drop', 'build', 'part', 'arg']);
  const field = (key: string) => fields.get(key) ?? node.fail(`missing field \`${key}\``);
  const detect = texts(field('detect'));
  if (detect.length === 0) node.fail('`detect` is empty, so the tool could never be found');
  const build = fields.get('build')?.text();
  if (build !== undefined && !BUILD_TOOLS.includes(build as BuildTool)) node.fail(`unknown build tool \`${build}\``);
  return {
    tool: field('tool').text(),
    detect,
    optional: fields.get('optional')?.boolean() ?? false,
    drop: texts(fields.get('drop')),
    adds: build === undefined ? undefined : {build: build as BuildTool, part: field('part').text(), arg: field('arg').text()},
  };
}

/** The names of the parts in the text of a build. */
export const partsOf = (text: string): string[] => [...text.matchAll(/^\s*(?:\/\/|<!--)@ (\w+)/gm)].map(([, name]) => name).filter(name => name !== 'end');

function parseProfile(name: string, node: YamlNode): Profile {
  const fields = node.fields(['detect', 'ask', 'coverage', ...LEVELS]);
  const field = (key: string) => fields.get(key) ?? node.fail(`missing field \`${key}\``);
  const ask = fields.get('ask')?.fields([...LEVELS]);
  const coverage = fields.get('coverage')?.fields(['args', 'file']);
  return {
    name,
    detect: texts(field('detect')),
    ask: new Map(LEVELS.map(level => [level, texts(ask?.get(level))])),
    coverage: coverage && {
      args: new Map([...(coverage.get('args')?.entries() ?? [])].map(([key, item]) => [key, item.text()])),
      file: coverage.get('file')?.text(),
    },
    hooks: LEVELS.flatMap(level => {
      const sources = field(level).fields(['builtin', 'catalog']);
      return (['builtin', 'catalog'] as const).flatMap(source =>
        (sources.get(source)?.list() ?? []).map(item => parseHook(level, source, item)),
      );
    }),
  };
}

/** A consumer hook entry; its other keys are prek's business. */
function parseHook(level: Level, source: Recommendation['source'], node: YamlNode): Recommendation {
  const entries = node.entries();
  const id = (entries.get('id') ?? node.fail('missing field `id`')).text();
  const hook = node.json();
  if (!isObject(hook)) return node.fail('expected a mapping');
  return {level, source, id, key: entries.get('alias')?.optionalText() ?? id, hook};
}

/** What was decided about a hook, by alias, or by id without one. */
export function factsOf({facts}: Recommendations, key: string): Facts {
  return facts.get(key) ?? {needs: [], unless: []};
}

/** The stage a hook is meant for: the first it names, `manual` aside. */
export function suggestedStage(entry: Json | undefined, hook: Hook | undefined): string {
  const own = listOf(entry);
  const stages = own.length > 0 ? own : hook ? stagesOf(hook) : [];
  return stages.find(stage => stage !== 'manual') ?? 'pre-commit';
}

/**
 * Reads the recommendations against the catalog they talk about. They are
 * absent when the file is, or when it cannot be parsed.
 */
export function checkRecommendations(
  text: string | undefined,
  catalog: Catalog,
  exported: Export,
): {recommendations?: Recommendations; findings: Finding[]} {
  if (text === undefined) return {findings: []};
  const findings: Finding[] = [];
  const report = (message: string, hint?: string) =>
    findings.push(errorFinding('profile_invalid', RECOMMENDATIONS_FILE, message, hint));

  let recommendations: Recommendations;
  try {
    recommendations = parseRecommendations(text);
  } catch (error) {
    report(messageOf(error));
    return {findings};
  }

  const hooks = new Map(exported.hooks.flat().map(hook => [hook.id as string, hook]));
  const {categories, builds, facts, profiles} = recommendations;
  const known = new Set(catalog.sources.map(source => source.category));
  for (const name of categories.keys()) {
    if (!known.has(name)) report(`categories: the catalog has no category \`${name}\``);
  }

  const keys = new Set([...hooks.keys(), ...profiles.flatMap(profile => profile.hooks.map(({key}) => key))]);
  for (const key of facts.keys()) {
    if (!keys.has(key)) report(`hooks: the catalog exports no hook \`${key}\``);
  }
  for (const [key, {setup}] of facts) {
    if (!setup) continue;
    const {adds, drop} = setup;
    if (adds && !partsOf(builds.get(adds.build) ?? '').includes(adds.part)) {
      report(`hooks: \`${key}\` adds \`${adds.part}\`, which \`builds: ${adds.build}\` does not have`);
    }
    const args = profiles.flatMap(profile => profile.hooks.filter(item => item.key === key).flatMap(({hook}) => listOf(hook.args)));
    for (const arg of [...drop, ...(adds ? [adds.arg] : [])]) {
      if (!args.includes(arg)) report(`hooks: no recommendation of \`${key}\` has the argument \`${arg}\``);
    }
  }
  for (const [id, hook] of hooks) {
    if (descriptionOf(hook).trim() !== '' || facts.get(id)?.summary !== undefined) continue;
    report(
      `the hook \`${id}\` has no description`,
      `set \`summary\` under \`hooks: ${id}\`, or, in a commit that adds the hook, \`overrides\` with a \`description\` in config/mirrors.yaml`,
    );
  }

  for (const {name, coverage, hooks: recommended} of profiles) {
    const seen = new Set<string>();
    for (const {level, source, id, key, hook} of recommended) {
      const where = `${name}.${level}`;
      const definition = hooks.get(id);
      if (source === 'catalog' && !definition) {
        report(`${where}: the catalog exports no hook \`${id}\``, `replace or remove the hook in ${RECOMMENDATIONS_FILE}`);
        continue;
      }
      if (seen.has(`${level}:${key}`)) report(`${where}: \`${key}\` is listed twice`);
      seen.add(`${level}:${key}`);
      const approved = factsOf(recommendations, key).stages;
      const stage = suggestedStage(hook.stages, source === 'catalog' ? definition : undefined);
      if (approved && !approved.includes(stage)) {
        report(`${where}: \`${key}\` is recommended in \`${stage}\`, which is not one of its approved stages`);
      }
    }
    if (!coverage) continue;
    if (coverage.args.size === 0 && coverage.file === undefined) report(`${name}: \`coverage\` needs \`args\` or \`file\``);
    for (const [key, template] of coverage.args) {
      const entry = recommended.findLast(item => item.key === key);
      const matches = listOf(entry?.hook.args).filter(arg => coverageOf(template, arg) !== undefined);
      if (matches.length !== 1) report(`${name}: the coverage argument \`${template}\` does not match \`${key}\``);
    }
  }
  return {recommendations, findings};
}

/** The number an argument carries when it follows the template. */
export function coverageOf(template: string, arg: string): number | undefined {
  const [before, after] = template.split('{}');
  if (after === undefined || !arg.startsWith(before) || !arg.endsWith(after)) return undefined;
  const number = arg.slice(before.length, arg.length - after.length);
  return /^\d+$/.test(number) ? Number(number) : undefined;
}
