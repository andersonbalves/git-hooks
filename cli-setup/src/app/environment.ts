// What the chosen hooks need on this machine, checked before they fail.
import {join} from 'node:path';
import {definitionOf, labelOf, neededTypes, stagesOf} from '../domain/project.ts';
import {commandExists, run} from '../infra/process.ts';
import {argsOf} from '../domain/settings.ts';
import {isConfigured, planBuildOf, selectedOf, type Setup} from './setup.ts';

export interface Check {
  ok: boolean;
  text: string;
}

/** Commands of each language, any of which will do. docs/REGISTRIES.md has the table. */
const RUNTIMES: Record<string, {name: string; commands: string[]}> = {
  python: {name: 'Python', commands: ['python3', 'python']},
  node: {name: 'Node', commands: ['node']},
  golang: {name: 'Go', commands: ['go']},
  rust: {name: 'Rust', commands: ['cargo']},
  docker_image: {name: 'Docker', commands: ['docker']},
  dotnet: {name: '.NET', commands: ['dotnet']},
  coursier: {name: 'Coursier', commands: ['cs']},
};

const numbers = (version: string) => version.split('.').map(Number);

/** `prek`, and whether its version is enough for the catalog. */
export async function checkPrek(setup: Setup): Promise<Check> {
  const minimum = setup.projects
    .filter(({included}) => included)
    .map(({catalog}) => catalog.minimumPrekVersion)
    .reduce((a, b) => (isOlder(a, b) ? b : a));
  const output = commandExists('prek', setup.repository.root) ? await run(setup.repository.root, 'prek', ['--version']) : undefined;
  const version = /\d+\.\d+\.\d+/.exec(output?.stdout ?? '')?.[0];
  if (!version) {
    return {ok: false, text: 'prek is missing: install it (https://prek.j178.dev/installation) and run `prek install`'};
  }
  if (isOlder(version, minimum)) {
    return {ok: false, text: `prek ${version} is older than ${minimum}, the minimum of the catalog: update it and run \`prek install\``};
  }
  return {ok: true, text: `prek ${version}`};
}

function isOlder(version: string, minimum: string): boolean {
  const [a, b] = [numbers(version), numbers(minimum)];
  const i = a.findIndex((part, index) => part !== b[index]);
  return i !== -1 && a[i] < b[i];
}

/** The runtimes and commands of the selected hooks, each with who needs it. */
export function checkTools(setup: Setup): Check[] {
  const needs = new Map<string, {ok: boolean; hooks: string[]}>();
  const need = (what: string, hook: string, exists: () => boolean) => {
    const entry = needs.get(what) ?? {ok: exists(), hooks: []};
    entry.hooks.push(hook);
    needs.set(what, entry);
  };
  for (const project of setup.projects.filter(({included}) => included)) {
    const folder = join(setup.repository.root, project.dir);
    for (const choice of selectedOf(project)) {
      const definition = choice.source === 'catalog' ? definitionOf(project, choice.hook) : undefined;
      if (!definition) continue;
      const label = labelOf(project, choice);
      const runtime = RUNTIMES[definition.language];
      if (runtime) need(runtime.name, label, () => runtime.commands.some(command => commandExists(command, folder)));

      const args = argsOf(project, choice.hook);
      const isSystem = definition.language === 'system' || definition.language === 'unsupported';
      const command = isSystem ? (choice.hook.entry ?? definition.entry).split(/\s+/)[0] : definition.id === 'task-run' ? args[args.indexOf('--') + 1] : undefined;
      if (!command) continue;
      const cwd = definition.id === 'task-run' && args.includes('--cwd') ? args[args.indexOf('--cwd') + 1] : '.';
      const isPath = /[/\\]/.test(command);
      need(isPath && project.dir ? `${command} in ${project.dir}` : command, label, () => commandExists(command, join(folder, isPath ? cwd : '.')));
    }
  }
  return [...needs].map(([what, {ok, hooks}]) => ({ok, text: ok ? what : `${what} is missing: ${hooks.join(', ')} ${hooks.length > 1 ? 'need' : 'needs'} it`}));
}

/** Hooks whose tool is neither in the build nor in what git-hooks adds to it, or that is in a damaged addition. */
export function checkBuilds(setup: Setup): Check[] {
  return setup.projects.filter(project => isConfigured(setup, project)).flatMap(project => {
    const {absent, blocked} = planBuildOf(project);
    const folder = project.dir ? `${project.dir}/` : '';
    const gone = [...absent].map(([{setup: {tool}, choice}, path]) => {
      const label = labelOf(project, choice);
      return {ok: false, text: `${tool} is no longer in ${folder}${path}, and ${label} needs it: restore it with \`git-hooks add ${label}\``};
    });
    const damaged = [...blocked].filter(([need]) => !absent.has(need)).map(([{setup: {tool}, choice}, {why}]) => {
      const label = labelOf(project, choice);
      return {ok: false, text: `${label} may not find ${tool}${project.dir ? ` in ${project.dir}` : ''}: ${why}, then run \`git-hooks add ${label}\``};
    });
    return [...gone, ...damaged];
  });
}

/** Hooks in Git hook types that nobody installs: prek reads the list at the root. */
export function checkHookTypes(setup: Setup): Check[] {
  const root = setup.projects[0].file;
  const installed = root?.data.default_install_hook_types ?? ['pre-commit'];
  const silent = new Map<string, string[]>();
  for (const project of setup.projects.filter(({file}) => file)) {
    const hooks = selectedOf(project).filter(({at}) => at).map(choice => ({label: labelOf(project, choice), types: neededTypes(project, choice.hook), runs: stagesOf(project, choice.hook)}));
    const others = (project.file?.data.repos ?? []).flatMap(({hooks = []}, r) =>
      project.choices.some(({at}) => at?.[0] === r) ? [] : hooks.filter(({stages}) => stages).map(hook => ({label: labelOf(project, {hook, source: 'catalog', selected: true}), types: neededTypes(project, hook), runs: stagesOf(project, hook)})),
    );
    for (const {label, types, runs} of [...hooks, ...others]) {
      if (runs.some(stage => installed.includes(stage))) continue;
      for (const type of types) silent.set(type, [...(silent.get(type) ?? []), label]);
    }
  }
  return [...silent].map(([type, hooks]) => ({
    ok: false,
    text: `${hooks.join(', ')} never ${hooks.length > 1 ? 'run' : 'runs'}: add "${type}" to default_install_hook_types in ${root?.path ?? 'the configuration at the root'} and run \`prek install\``,
  }));
}

/** Everything that is missing for the current selection. */
export async function missingTools(setup: Setup): Promise<string[]> {
  return [await checkPrek(setup), ...checkTools(setup)].filter(({ok}) => !ok).map(({text}) => text);
}
