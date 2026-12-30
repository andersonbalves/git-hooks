// What a user may change in one hook. Each function checks the value first and
// then changes the project, so an invalid one leaves everything as it was.
import {type Hook, keyOf} from './catalog.ts';
import {UsageError} from './errors.ts';
import {type Choice, coverageIn, definitionOf, fitted, mainStage, type Project, profilesOf, recommendationOf, suggestionFor, withCoverage} from './project.ts';

/** The stages to choose from, the suggested one first; one means it is fixed. */
export function stageOptions(project: Project, hook: Hook): string[] {
  const suggested = mainStage(project, fitted(project, suggestionFor(project, hook)));
  const facts = recommendationOf(project, keyOf(hook)) ?? definitionOf(project, hook);
  return [...new Set([suggested, ...(facts?.approved_stages ?? [])])];
}

/** The stage was set by hand to one where the hook may do nothing. */
export function hasUnapprovedStage(project: Project, hook: Hook): boolean {
  return !stageOptions(project, hook).includes(mainStage(project, hook));
}

export function setStage(project: Project, choice: Choice, stage: string): void {
  const key = keyOf(choice.hook);
  const options = stageOptions(project, choice.hook);
  if (!options.includes(stage)) {
    throw new UsageError(
      `\`${key}\` cannot run on ${stage}: the catalog has not approved that stage for it, because the hook may pass there without checking anything (approved: ${options.join(', ')})`,
    );
  }
  const {stages: _, ...hook} = choice.hook;
  const suggestion = suggestionFor(project, choice.hook);
  if (stage === options[0]) {
    choice.hook = fitted(project, suggestion.stages ? {...hook, id: hook.id, stages: suggestion.stages} : {...hook, id: hook.id});
  } else {
    const manual = definitionOf(project, choice.hook)?.stages.includes('manual') ? ['manual'] : [];
    choice.hook = {...hook, id: hook.id, stages: [stage, ...manual]};
  }
}

/** A stack whose minimum coverage a hook takes part in. */
export function coverageStack(project: Project, hook: Hook) {
  const key = keyOf(hook);
  const profile = profilesOf(project).find(({coverage, hooks}) => coverage && (key in coverage.args || (coverage.file && hooks.some(item => keyOf(item.hook) === key && item.level === 'strict'))));
  if (!profile?.coverage) return undefined;
  const {args, file} = profile.coverage;
  const choices = project.choices.filter(choice => choice.selected && keyOf(choice.hook) in args && coverageIn(project, choice.hook) !== undefined);
  return {name: profile.name, file, choices, minimum: choices[0] && coverageIn(project, choices[0].hook)};
}

export function setCoverage(project: Project, choice: Choice, value: string): void {
  const key = keyOf(choice.hook);
  const stack = coverageStack(project, choice.hook);
  if (!stack) throw new UsageError(`\`${key}\` has no minimum coverage`);
  if (!/^\d{1,3}$/.test(value) || Number(value) > 100) {
    throw new UsageError(`the minimum coverage must be a whole number from 0 to 100, not \`${value}\``);
  }
  if (stack.choices.length === 0) {
    throw new UsageError(
      stack.file
        ? `the minimum coverage of ${stack.name} is kept in the project: change it in ${stack.file}`
        : `no selected hook of ${stack.name} requires a minimum coverage; the \`strict\` level has the ones that do`,
    );
  }
  for (const item of stack.choices) item.hook = withCoverage(project, item.hook, Number(value));
}

/** `ruff==0.17.6`, `knip@6.0.0`, `example.com/tool@v1.2.3`, `cli:typos-cli:1.0.0`. */
const DEPENDENCY = /^(.+?)(==|@v|@|:)(\d[^:@]*)$/;
const EXACT = /^v?(\d+(?:\.\d+)*(?:[-.+]?[0-9A-Za-z]+)*)$/;

export interface Tool {
  name: string;
  version: string;
}

function parseDependency(dependency: string) {
  const [, name, separator, version] = DEPENDENCY.exec(dependency) ?? [];
  return name === undefined ? undefined : {name, separator, version};
}

/** The tool whose version can be fixed: the only pinned dependency of the hook. */
export function toolOf(project: Project, choice: Choice): Tool | undefined {
  if (choice.source !== 'catalog') return undefined;
  const pinned = definitionOf(project, choice.hook)?.additional_dependencies ?? [];
  const current = choice.hook.additional_dependencies ?? pinned;
  const tool = pinned.length === 1 && current.length === 1 ? parseDependency(current[0]) : undefined;
  return tool && {name: tool.name.replace(/^cli:/, ''), version: tool.version};
}

/** Fixes a tool for every selected hook that installs it; returns their names. */
export function setToolVersion(project: Project, choice: Choice, value: string): string[] {
  const key = keyOf(choice.hook);
  const dependency = definitionOf(project, choice.hook)?.additional_dependencies[0];
  const parsed = toolOf(project, choice) && dependency !== undefined ? parseDependency(dependency) : undefined;
  if (!parsed) throw new UsageError(`\`${key}\` installs no tool whose version could be fixed`);
  const version = EXACT.exec(value.trim())?.[1];
  if (version === undefined) throw new UsageError(`\`${value}\` is not an exact version, such as ${parsed.version}`);
  const changed = project.choices.filter(
    item => item === choice || (item.selected && toolOf(project, item) && definitionOf(project, item.hook)?.additional_dependencies[0] === dependency),
  );
  for (const item of changed) {
    const {additional_dependencies: _, ...hook} = item.hook;
    const pinned = version === parsed.version ? {} : {additional_dependencies: [`${parsed.name}${parsed.separator}${version}`]};
    item.hook = {...hook, id: hook.id, ...pinned};
  }
  return changed.map(item => keyOf(item.hook));
}

/** The arguments in effect. */
export const argsOf = (project: Project, hook: Hook): string[] => hook.args ?? definitionOf(project, hook)?.args ?? [];

export function setArgs(choice: Choice, args: string[]): void {
  choice.hook = {...choice.hook, args};
}

/** Splits what a user typed as a shell would, quotes included. */
export function splitArgs(text: string): string[] {
  const args: string[] = [];
  let current: string | undefined;
  let quote = '';
  for (let i = 0; i < text.length; i++) {
    const char = text[i];
    if (char === '\\' && quote !== "'" && i + 1 < text.length && /["'\\\s]/.test(text[i + 1])) current = (current ?? '') + text[++i];
    else if (quote) {
      if (char === quote) quote = '';
      else current += char;
    } else if (char === '"' || char === "'") {
      quote = char;
      current ??= '';
    } else if (/\s/.test(char)) {
      if (current !== undefined) args.push(current);
      current = undefined;
    } else current = (current ?? '') + char;
  }
  if (quote) throw new UsageError(`the arguments have an unclosed ${quote}`);
  return current === undefined ? args : [...args, current];
}

/** The inverse of `splitArgs`. */
export function joinArgs(args: string[]): string {
  return args.map(arg => (/^[^\s"'\\]+$/.test(arg) ? arg : `"${arg.replace(/["\\]/g, '\\$&')}"`)).join(' ');
}

export function setExclude(choice: Choice, pattern: string): void {
  // prek also takes inline flags, as in Python; `x` allows spaces and comments.
  const [, flags = '', body] = /^(?:\(\?([imsx]+)\))?([\s\S]*)$/.exec(pattern) as RegExpExecArray;
  try {
    new RegExp(flags.includes('x') ? body.replace(/#.*$/gm, '').replace(/\s+/g, '') : body);
  } catch (error) {
    throw new UsageError(`the pattern of ignored files is not valid: ${(error as Error).message}`);
  }
  const {exclude: _, ...hook} = choice.hook;
  choice.hook = {...hook, id: hook.id, ...(pattern === '' ? {} : {exclude: pattern})};
}

export function resetHook(project: Project, choice: Choice): void {
  choice.hook = fitted(project, suggestionFor(project, choice.hook));
}
