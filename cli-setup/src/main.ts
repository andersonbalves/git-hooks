// The commands. Each one changes the same setup the interface shows, then goes
// through the same review and the same writing.
import {Command, CommanderError, Option} from 'commander';
import {applyChanges} from './app/apply.ts';
import {checkBuilds, checkHookTypes, checkPrek, checkTools, missingTools} from './app/environment.ts';
import {findChoice, findProject, isConfigured, loadSetup, newProjects, openQuestions, planChanges, planSetup, relevantCategories, type Setup, splitName} from './app/setup.ts';
import {dropMissing, isBehind, planUpdate} from './app/update.ts';
import {closest, keyOf, type Level, LEVELS} from './domain/catalog.ts';
import {messageOf, UsageError} from './domain/errors.ts';
import {changeLevel, type Choice, fitted, type Format, labelOf, needOf, type Project} from './domain/project.ts';
import {coverageStack, resetHook, setArgs, setCoverage, setExclude, setStage, setToolVersion} from './domain/settings.ts';
import {confirm, err, out, printChanges, printList} from './ui.ts';

interface Globals {
  catalog?: string;
  rev?: string;
}

interface WriteOptions {
  yes?: boolean;
  dryRun?: boolean;
}

/** Runs the tool and returns its exit code. */
export async function main(argv: string[], cwd = process.cwd()): Promise<number> {
  let code = 0;
  const program = new Command('git-hooks');
  program.exitOverride().showHelpAfterError("For more information, try '--help'.");
  define(program, cwd, value => {
    code = value;
  });
  try {
    await program.parseAsync(argv, {from: 'user'});
    return code;
  } catch (error) {
    // Commander already printed its own problems, or the help it was asked for.
    if (error instanceof CommanderError) return error.exitCode === 0 ? 0 : 2;
    err(`error: ${messageOf(error)}`);
    return error instanceof UsageError ? 2 : 1;
  }
}

const collect = (value: string, previous: string[] = []) => [...previous, value];

function define(program: Command, cwd: string, finish: (code: number) => void): void {
  const level = () => new Option('--level <level>', 'light, default or strict').choices([...LEVELS]);
  const writes = (command: Command) =>
    command.option('-y, --yes', 'Write without asking').option('--dry-run', 'Show the difference and write nothing');
  const load = (options: {forUpdate?: boolean} = {}) => {
    const {catalog, rev} = program.opts<Globals>();
    return loadSetup({cwd, address: catalog ?? process.env.GIT_HOOKS_CATALOG, rev, ...options});
  };
  /** Loads a setup to edit, which keeps the revision it already has. */
  const loadToEdit = async () => {
    const setup = await load();
    const {rev} = program.opts<Globals>();
    if (rev === undefined || !setup.configured) return setup;
    const wanted = await setup.source.pin(rev);
    if (!setup.projects.some(project => project.rev === wanted)) {
      throw new UsageError(`this repository uses ${setup.projects[0].rev}: move it with \`git-hooks update --rev ${rev}\``);
    }
    return setup;
  };

  program
    .description('Configure the hooks of the git-hooks catalog in this repository')
    .version('0.1.0')
    .option('--catalog <address>', 'Git URL or local clone of the catalog (or GIT_HOOKS_CATALOG)')
    .option('--rev <revision>', 'Revision of the catalog (default: its newest release)')
    .addHelpText('after', '\nWithout a command, opens the guided interface. A hook of a project is written `project:hook`.')
    .action(async () => {
      if (!process.stdin.isTTY || !process.stdout.isTTY) {
        throw new UsageError('the interface needs a terminal; in scripts use `init`, `add`, `remove`, `edit`, `update` or `doctor`');
      }
      const {runInterface} = await import('./tui/run.tsx');
      err('Reading the catalog...');
      const setup = await loadToEdit();
      const result = await runInterface(setup);
      if (!result) return void out('Nothing was written.');
      for (const line of await applyChanges(result, planChanges(result))) out(line);
    });

  writes(program.command('init'))
    .description('Detect the projects of the repository and configure their hooks')
    .addOption(level().default('default'))
    .addOption(new Option('--format <format>', 'Format of a new configuration').choices(['toml', 'yaml']))
    .option('--project <path>', 'Configure only this project, besides the root (repeatable)', collect)
    .action(async (options: WriteOptions & {level: Level; format?: Format; project?: string[]}) => {
      const setup = await load();
      if (setup.configured) throw new Error('this repository already uses the catalog: change it with `git-hooks edit` or move it with `git-hooks update`');
      if (options.format && !setup.projects[0].file) setup.format = options.format;
      if (options.project) {
        const wanted = options.project.map(name => findProject(setup, name));
        for (const project of setup.projects) project.included = project.dir === '' || wanted.includes(project);
      }
      for (const project of setup.projects) changeLevel(project, options.level);

      for (const {dir, profiles, included, coveredBy} of setup.projects) {
        const why = [...profiles].flatMap(([name, file]) => (file ? `${name} (${file})` : name)).join(', ');
        const state = included ? '' : coveredBy === undefined ? ' - left out' : ` - left out, covered by ${coveredBy || 'the root'}`;
        out(`${dir || 'whole repository'}: ${why}${state}`);
      }
      const skipped = setup.projects.filter(({included}) => included).flatMap(project =>
        project.choices.filter(({selected, reason}) => !selected && reason).map(choice => `${labelOf(project, choice)}: ${choice.reason}`),
      );
      const added = planSetup(setup).setup.projects.filter(({included}) => included).flatMap(project =>
        project.choices.flatMap(choice => (choice.selected ? (needOf(project, choice.hook)?.setup.tool.concat(` for ${labelOf(project, choice)}`) ?? []) : [])),
      );
      printList('Added to the build, only for the hooks', added);
      printList('Not selected', skipped);
      printList('Also available for these files', relevantCategories(setup).map(({name, hooks, file}) => `${name} (${file}): ${hooks.join(', ')}`));
      printList('To settle with the owner of the repository', openQuestions(setup));
      await finishWriting(setup, options);
    });

  writes(program.command('add'))
    .description('Add hooks by id, or by alias for recommended ones')
    .argument('<hooks...>')
    .action(async (names: string[], options: WriteOptions) => {
      const setup = await loadToEdit();
      if (!setup.configured) for (const project of setup.projects) startEmpty(project);
      for (const name of names) addHook(setup, name);
      await finishWriting(setup, options);
    });

  writes(program.command('remove'))
    .description('Remove hooks by alias or id')
    .argument('<hooks...>')
    .action(async (names: string[], options: WriteOptions) => {
      const setup = await loadConfigured(loadToEdit);
      for (const name of names) findChoice(setup, name).choice.selected = false;
      await finishWriting(setup, options);
    });

  writes(program.command('edit'))
    .description('Change the level, or adjust one hook; its arguments go after `--`')
    .argument('[hook]')
    .argument('[args...]')
    .addOption(level())
    .option('--project <path>', 'With --level: change only this project')
    .option('--stage <stage>', 'When the hook runs, such as pre-commit or pre-push')
    .option('--min-coverage <percentage>', "Minimum coverage of the hook's stack in its project")
    .option('--tool-version <version>', 'Exact version of the tool the hook installs')
    .option('--exclude <pattern>', 'Regular expression of files to ignore; empty to ignore none')
    .option('--reset', 'Restore what the catalog suggests')
    .action(async (name: string | undefined, args: string[], options: EditOptions) => {
      const setup = await loadConfigured(loadToEdit);
      if (options.level && name === undefined) editLevel(setup, options.level, options.project);
      else if (name !== undefined && !options.level && options.project === undefined) editHook(setup, name, args, options);
      else throw new UsageError('pass either `--level`, or the hook to adjust (written `project:hook` when it is not at the root)');
      await finishWriting(setup, options);
    });

  writes(program.command('update'))
    .description('Move to the newest release of the catalog, or to --rev')
    .option('--drop-missing', 'Remove the hooks that no longer exist')
    .action(async (options: WriteOptions & {dropMissing?: boolean}) => {
      const setup = await loadConfigured(() => load({forUpdate: true}));
      const rev = await setup.source.pin(program.opts<Globals>().rev);
      const pending = newProjects(setup).map(({dir}) => `${dir}: configure it with \`git-hooks edit --level default --project ${dir}\``);
      if (!isBehind(setup, rev)) {
        out(`already at ${rev}`);
        return printList('Projects without a configuration', pending);
      }
      const update = planUpdate(setup, rev, await setup.source.require(rev));
      if (update.missing.length > 0 && !options.dropMissing) {
        const names = update.missing.map(({project, choice}) => labelOf(project, choice)).join(', ');
        throw new Error(`${rev} no longer has ${names}: pass \`--drop-missing\` to remove what is gone, or stay at the current release`);
      }
      dropMissing(update);
      out(`moving to ${rev}`);
      printList('Removed, because this release does not have them', update.missing.map(({project, choice}) => labelOf(project, choice)));
      printList('Notes', update.notes);
      printList('New recommendations, to add with `git-hooks add`', update.news);
      printList('Projects without a configuration', pending);
      await finishWriting(update.setup, options);
    });

  program
    .command('doctor')
    .description('Check prek, the runtimes and the commands the configured hooks need')
    .action(async () => {
      const setup = await loadConfigured(loadToEdit);
      const checks = [await checkPrek(setup), ...checkTools(setup), ...checkBuilds(setup), ...checkHookTypes(setup)];
      for (const {ok, text} of checks) out(`${ok ? 'ok      ' : 'missing '} ${text}`);
      for (const warning of setup.warnings) out(`warning  ${warning}`);
      finish(checks.every(({ok}) => ok) ? 0 : 1);
    });
}

async function loadConfigured(load: () => Promise<Setup>): Promise<Setup> {
  const setup = await load();
  if (!setup.configured) throw new Error('this repository does not use the catalog yet: start with `git-hooks init`');
  return setup;
}

/** Leaves only what the file of the project already has. */
function startEmpty(project: Project): void {
  for (const choice of project.choices) choice.selected = choice.at !== undefined;
  project.included = project.dir === '';
}

function addHook(setup: Setup, name: string): void {
  const {project, key} = splitName(setup, name);
  if (!isConfigured(setup, project)) {
    if (!project.included) startEmpty(project);
    project.included = true;
  }
  const listed = project.choices.find(({hook}) => keyOf(hook) === key);
  if (listed?.selected) return void err(`${name} is already configured`);
  if (listed) listed.selected = true;
  else if (project.catalog.hooks.has(key)) project.choices.push({source: 'catalog', hook: fitted(project, {id: key}), selected: true});
  else {
    const similar = closest(key, new Set([...project.catalog.hooks.keys(), ...project.choices.map(({hook}) => keyOf(hook))]));
    throw new UsageError(`the catalog has no hook \`${key}\`${similar.length > 0 ? `; did you mean ${similar.join(', ')}?` : ''}`);
  }
}

interface EditOptions extends WriteOptions {
  level?: Level;
  project?: string;
  stage?: string;
  minCoverage?: string;
  toolVersion?: string;
  exclude?: string;
  reset?: boolean;
}

function editLevel(setup: Setup, level: Level, name: string | undefined): void {
  const projects = name === undefined ? setup.projects.filter(project => isConfigured(setup, project)) : [findProject(setup, name)];
  for (const project of projects) {
    project.included = true;
    changeLevel(project, level);
  }
  printList('To settle with the owner of the repository', openQuestions({...setup, projects}));
}

function editHook(setup: Setup, name: string, args: string[], options: EditOptions): void {
  const {project, choice} = findChoice(setup, name);
  const {stage, minCoverage, toolVersion, exclude, reset} = options;
  if (args.length === 0 && [stage, minCoverage, toolVersion, exclude, reset].every(value => value === undefined)) {
    throw new UsageError(`say what to change in \`${name}\`: --stage, --min-coverage, --tool-version, --exclude, --reset, or arguments after \`--\``);
  }
  if (reset) resetHook(project, choice);
  if (args.length > 0) setArgs(choice, args);
  if (stage !== undefined) setStage(project, choice, stage);
  if (exclude !== undefined) setExclude(choice, exclude);
  if (minCoverage !== undefined) {
    setCoverage(project, choice, minCoverage);
    const file = coverageStack(project, choice.hook)?.file;
    if (file) err(`the total minimum coverage is kept in the project: change it in ${file}`);
  }
  if (toolVersion !== undefined) fixTool(project, choice, toolVersion);
}

function fixTool(project: Project, choice: Choice, version: string): void {
  const names = setToolVersion(project, choice, version);
  if (choice.hook.additional_dependencies) err(`${names.join(', ')}: at ${version} from now on, no longer following the catalog`);
}

/** Shows what is missing and what changes, asks, and writes. */
async function finishWriting(setup: Setup, {yes, dryRun}: WriteOptions): Promise<void> {
  const {changes, notes, setup: planned} = planSetup(setup);
  for (const warning of setup.warnings) err(`warning: ${warning}`);
  printList('About the build', notes);
  if (changes.length === 0) return void out('nothing to change');
  printList('Missing on this machine', await missingTools(planned));
  printChanges(changes);
  if (dryRun) return;
  await confirm(yes);
  out('');
  for (const line of await applyChanges(setup, changes)) out(line);
}
