// `config/generated/hooks-catalog.json`: every exported hook and the
// recommendations, the only file that tools of consumer repositories read.
import {type Catalog, GENERATED_DIR} from '../../domain/catalog.ts';
import {argsOf, dependenciesOf, descriptionOf, entryOf, type Hook, languageOf, stagesOf} from '../../domain/hook.ts';
import type {Export} from '../../domain/policy.ts';
import {type BuildSetup, type Facts, factsOf, LEVELS, type Recommendations} from '../recommendations.ts';

export const HOOKS_CATALOG_FILE = `${GENERATED_DIR}hooks-catalog.json`;
/** Consumer tools refuse a number they do not know: raise it when a change breaks them. */
const FORMAT = 2;

/** Texts such as an upstream description are one line here. */
const oneLine = (text: string) => text.replace(/\s+/g, ' ').trim();

const decided = ({stages, needs, unless}: Facts) => ({approved_stages: stages ?? [], needs, unless});

const published = ({tool, detect, optional, drop, adds}: BuildSetup) => ({tool, detect, optional, drop, adds: adds ?? null});

export function renderHooksCatalog(catalog: Catalog, exported: Export, recommendations: Recommendations): string {
  const {minimumPrekVersion, categories, builds, profiles} = recommendations;
  const definitions = new Map<string, Hook>();
  const hooks = catalog.sources.flatMap(({category}, index) =>
    exported.hooks[index].map(hook => {
      definitions.set(hook.id, hook);
      const facts = factsOf(recommendations, hook.id);
      return {
        id: hook.id,
        category,
        description: oneLine(facts.summary ?? descriptionOf(hook)),
        language: languageOf(hook),
        stages: stagesOf(hook),
        entry: entryOf(hook) ?? '',
        args: argsOf(hook),
        additional_dependencies: dependenciesOf(hook),
        ...decided(facts),
      };
    }),
  );
  const content = {
    format: FORMAT,
    minimum_prek_version: minimumPrekVersion,
    hooks: hooks.sort((a, b) => (a.id < b.id ? -1 : 1)),
    categories: Object.fromEntries([...categories].sort(([a], [b]) => (a < b ? -1 : 1))),
    builds: Object.fromEntries(builds),
    profiles: profiles.map(({name, detect, ask, coverage, hooks}) => ({
      name,
      detect,
      ask: Object.fromEntries(LEVELS.map(level => [level, (ask.get(level) ?? []).map(oneLine)])),
      coverage: coverage ? {args: Object.fromEntries(coverage.args), file: coverage.file ?? null} : null,
      hooks: hooks.map(({level, source, id, key, hook}) => {
        const facts = factsOf(recommendations, key);
        const definition = definitions.get(id);
        const text = facts.summary ?? factsOf(recommendations, id).summary ?? (definition && descriptionOf(definition));
        return {level, source, summary: oneLine(text ?? id), ...decided(facts), setup: facts.setup ? published(facts.setup) : null, hook};
      }),
    })),
  };
  return `${JSON.stringify(content, null, 2)}\n`;
}
