// Command-line entry point: parsing and dispatch only. The behavior lives in
// `app`, the output conventions in `headless`.
import {Command, CommanderError, InvalidArgumentError, Option} from 'commander';
import {resolveRef} from './app/add_remove.ts';
import {generate, stalePaths, writeOutputs} from './app/build.ts';
import {checkMirrors, isOutdated} from './app/check.ts';
import {
  addAndCommit,
  bumpAndCommit,
  bumpCommit,
  commitPending,
  disableAndCommit,
  enableAndCommit,
  inferCatalogCommit,
  outcomeSummary,
  removeAndCommit,
  undoLastCommit,
} from './app/commit_flow.ts';
import {compareUpstream} from './app/diff.ts';
import {diagnose, fixBranches} from './app/doctor.ts';
import {planEdit} from './app/edit.ts';
import {licenseTexts, loadCatalog, manifestText} from './app/load.ts';
import {recommendationsText} from './app/recommendations.ts';
import {executePr, executeRelease, planPr, planRelease, planUnfinishedRelease} from './app/release_flow.ts';
import {type Remote, syncMirror} from './app/sync.ts';
import {isNoop, planUpdate, planUpdates, updateChanges, type UpdatePlan} from './app/update.ts';
import {passes, verify} from './app/verify.ts';
import {type Catalog, findMirror, type Mirror, selectMirrors} from './domain/catalog.ts';
import {errorsOf, warningsOf} from './domain/finding.ts';
import {messageOf, parseCategory, parseSlug} from './domain/ids.ts';
import {exportCatalog} from './domain/policy.ts';
import {calVerText, commitSubject} from './domain/release.ts';
import {list} from './headless/list.ts';
import {
  printChecks,
  printComparison,
  printManifestDiff,
  printPlan,
  printPrPlan,
  printReleasePlan,
} from './headless/network.ts';
import {dumpTheme, listTheme, showTheme} from './headless/themes.ts';
import {colorsDisabled, readLine, stdoutLine, Ui} from './headless/ui.ts';
import {today} from './infra/clock.ts';
import {GitCli} from './infra/git.ts';
import {GhApi, type GitHubApi} from './infra/github.ts';
import {Http} from './infra/http.ts';
import {resolveRoot, themesDir, userConfigPath} from './infra/paths.ts';
import {loadUserConfig} from './infra/user_config.ts';
import {plainTheme, resolveTheme} from './theme.ts';

/** Options every subcommand accepts. */
interface Globals {
  root?: string;
  dumpFrame?: string;
  dumpTab?: string;
  theme?: string;
  color: boolean;
  quiet?: boolean;
}

/** What a subcommand works with. */
interface Context {
  root: string;
  ui: Ui;
  git: GitCli;
  github: GitHubApi;
  remote: Remote;
}

/** Refusing the confirmation, like a usage error, exits with 2. */
const REFUSED = 2;
const HAS_UPDATES = 3;

/** Runs one invocation and returns its exit code. */
export async function main(argv: string[]): Promise<number> {
  let code = 0;
  const program = new Command('harness-tui');
  // Subcommands inherit these, so they come before `define`.
  program.exitOverride().showHelpAfterError("For more information, try '--help'.");
  define(program, async run => {
    code = await run(program.opts<Globals>());
  });
  try {
    await program.parseAsync(argv, {from: 'user'});
    return code;
  } catch (error) {
    // Commander already printed its own problems, or the help it was asked for.
    if (error instanceof CommanderError) return error.exitCode === 0 ? 0 : 2;
    process.stderr.write(`error: ${messageOf(error)}\n`);
    return 1;
  }
}

type Execute = (run: (globals: Globals) => Promise<number>) => Promise<void>;

function define(program: Command, execute: Execute): void {
  program
    .description('Administer the git-hooks catalog')
    .version('harness-tui 0.1.0', '-V, --version', 'Print version')
    .option('--root <ROOT>', 'Repository root (default: search upwards for config/catalog.yaml)')
    .option('--dump-frame <FILE>', 'Render one frame of the interface into a file and exit (development)')
    .option('--dump-tab <TAB>', 'Which tab --dump-frame renders (mirrors, hooks, doctor or release)')
    .option('--theme <THEME>', 'Theme name or theme file (default: from the user config, else dark)')
    .option('--no-color', 'Disable colors; NO_COLOR is honored too')
    .option('--quiet', 'Print only essentials')
    .addHelpText(
      'after',
      '\nRun with no arguments for the interactive interface. `harness-tui theme list` shows active colors.',
    )
    .action(() => execute(openInterface));

  /** Wraps a subcommand: root and output first, then its own work. */
  const command =
    <A extends unknown[]>(work: (context: Context, ...args: A) => Promise<number> | number) =>
    (...args: A) =>
      execute(async globals => {
        const root = resolveRoot(globals.root);
        if (globals.dumpFrame !== undefined) return openInterface(globals);
        const ui = new Ui(globals.theme, !globals.color, globals.quiet ?? false);
        const github = new GhApi();
        const remote = {downloader: new Http(), github, progress: (message: string) => ui.err(message)};
        return work({root, ui, git: new GitCli(), github, remote}, ...args);
      });

  program
    .command('list')
    .description('List the mirrors and their sync state')
    .argument('[selectors...]', 'Slugs or unique repository names; all mirrors when omitted')
    .addOption(new Option('--json').conflicts(['yaml', 'toml']))
    .addOption(new Option('--yaml').conflicts(['json', 'toml']))
    .addOption(new Option('--toml').conflicts(['json', 'yaml']))
    .action(
      command(({root, ui}, selectors: string[], options: {json?: true; yaml?: true; toml?: true}) => {
        const format = options.json ? 'json' : options.yaml ? 'yaml' : options.toml ? 'toml' : 'table';
        list(ui, loadCatalog(root), selectors, format);
        return 0;
      }),
    );

  program
    .command('verify')
    .description('Check the catalog against the manifest, the locks and the rules')
    .option('--strict', 'Warnings fail too')
    .option('--skip-generated', 'Skip the generated-files-are-current check')
    .option('--json')
    .action(command(runVerify));

  program
    .command('build')
    .description('(Re)generate the consolidated manifest, docs, notices and mirror READMEs')
    .option('--check', 'Fail when outputs are stale, writing nothing')
    .action(command(runBuild));

  const theme = program.command('theme').description('Inspect and export the color themes');
  const themeArgument = 'A built-in name or a theme file (default: the active theme)';
  const shown =
    (print: (ui: Ui, name?: string) => void) =>
    ({ui}: Context, name?: string) => {
      print(ui, name);
      return 0;
    };
  theme
    .command('list')
    .description('Every color role of the active theme')
    .action(command(shown(listTheme)));
  theme
    .command('show')
    .description("Show a theme's roles and values")
    .argument('[name]', themeArgument)
    .action(command(shown(showTheme)));
  theme
    .command('dump')
    .description('Print a theme as TOML, ready to edit')
    .argument('[name]', themeArgument)
    .action(command(shown(dumpTheme)));
  theme
    .command('path')
    .description('Print the user configuration file path')
    .action(command(shown(() => stdoutLine(userConfigPath()))));

  program
    .command('check')
    .description('Ask GitHub which mirrors have updates')
    .argument('[selectors...]', 'Slugs or unique repository names; all mirrors when omitted')
    .option('--json')
    .action(command(runCheck));

  program
    .command('diff')
    .description('What changed upstream between the pinned commit and a target')
    .argument('<slug>')
    .option('--to <TO>', "Target ref (default: the mirror's ref, for branch followers)")
    .action(
      command(async ({root, ui, github}, selector: string, {to}: {to?: string}) => {
        const catalog = loadCatalog(root);
        const {slug} = findSelected(catalog, selector);
        printComparison(ui, slug, await compareUpstream(catalog, github, slug, to));
        return 0;
      }),
    );

  program
    .command('bump')
    .description('Bump a single mirror to a newer ref, rebuild, verify and commit on `feat/YYYYMMDD`')
    .argument('<selector>', 'Mirror slug (`<owner>/<repo>`) or unique repository name')
    .option('--to <TO>', 'Move to this ref instead of the newest proposal')
    .option('--dry-run', 'Show the plan, commit message and diff, write nothing')
    .option('--skip-pins', 'Leave every pin as it is')
    .option('--yes', 'Apply and commit without asking')
    .action(command(runBump));

  program
    .command('commit')
    .description('Build, verify and commit a pending single-unit catalog edit (`originals` or manual `pins`)')
    .option(
      '-m, --message <MESSAGE>',
      'Optional short summary for an `originals` fix (`fix(originals): <category> - <summary>`)',
    )
    .option('--dry-run', 'Preview the inferred commit subject without committing')
    .option('--yes', 'Commit without asking')
    .action(command(runCommit));

  program
    .command('undo')
    .description('Revert the latest unpushed catalog commit on the active `feat/*` branch')
    .option('--yes', 'Revert without asking')
    .action(
      command(async ({root, ui, git}, {yes}: Confirmed) => {
        const branch = await git.currentBranch(root);
        const last = (await git.commitSubjectsSince(root, 'main')).at(-1);
        if (last === undefined) throw new Error(`\`${branch}\` has no commits ahead of \`main\` to undo`);
        ui.out(`undo on \`${branch}\`: ${last}`);
        if (!(await ui.confirm(yes ?? false))) return REFUSED;
        ui.out(await undoLastCommit(root, git));
        return 0;
      }),
    );

  program
    .command('pr')
    .description('Push the active `feat/*` branch and open (or update) its Pull Request targeting `main`')
    .option('--dry-run', 'Preview the PR title and body without pushing or contacting GitHub write APIs')
    .option('--yes', 'Push and open/update PR without asking')
    .action(command(runPr));

  program
    .command('release')
    .description('Merge an open PR into `main`, update `CHANGELOG.md`, and publish a CalVer tag + Release')
    .option('--pr <PR>', 'Open PR number targeting `main` (prompted interactively when omitted on a TTY)', prNumber)
    .option('--dry-run', 'Preview the calculated CalVer tag, CHANGELOG.md section and release notes')
    .option('--yes', 'Execute without asking')
    .action(command(runRelease));

  const collect = (value: string, all: string[]) => [...all, value];
  program
    .command('sync')
    .description("Re-download a mirror's verbatim files at its pinned ref")
    .argument('[selectors...]', 'Slugs or unique repository names; all mirrors when omitted')
    .option('--commit <SLUG=SHA>', 'Record this commit instead of asking the API (repeatable)', collect, [])
    .option('--branch <SLUG=NAME>', 'Record this default branch instead of asking the API (repeatable)', collect, [])
    .option('--no-resolve', 'Do not contact the GitHub API at all')
    .action(command(runSync));

  program
    .command('add')
    .description('Mirror a new upstream repository and commit on `feat/YYYYMMDD`')
    .argument('<slug>')
    .requiredOption('--category <CATEGORY>')
    .option('--ref <REF>', 'Tag, branch or commit (default: the newest stable tag)')
    .option('--license <LICENSE>', 'A license override, for when detection is known to be wrong')
    .option('--yes')
    .action(command(runAdd));

  program
    .command('remove')
    .description('Remove a mirror permanently and commit on `feat/YYYYMMDD`')
    .argument('<slug>')
    .option('--yes')
    .action(
      mirrorCommand(
        ({slug, dir}) => `removing ${slug}: the entry and the directory ${dir} will be deleted`,
        ({root, git}, catalog, {slug}) => removeAndCommit(root, catalog, slug, today(), git),
      ),
    );

  program
    .command('enable')
    .description('Enable a disabled mirror, download its files, regenerate outputs and commit')
    .argument('<slug>')
    .option('--yes')
    .action(
      mirrorCommand(
        ({slug}) => `enabling ${slug}`,
        ({root, git, remote}, catalog, {slug}) => enableAndCommit(root, catalog, slug, today(), git, remote),
      ),
    );

  program
    .command('disable')
    .description('Disable a mirror: keep its manifest entry, remove local files, regenerate outputs and commit')
    .argument('<slug>')
    .option('--yes')
    .action(
      mirrorCommand(
        ({slug, dir}) => `disabling ${slug}: keeps config/mirrors.yaml entry, removes ${dir}/ and regenerates outputs`,
        ({root, git}, catalog, {slug}) => disableAndCommit(root, catalog, slug, today(), git),
      ),
    );

  /** Announce, confirm, change one mirror and commit. */
  function mirrorCommand(
    announce: (mirror: Mirror) => string,
    change: (context: Context, catalog: Catalog, mirror: Mirror) => ReturnType<typeof removeAndCommit>,
  ) {
    return command(async (context, selector: string, {yes}: Confirmed) => {
      const {root, ui} = context;
      const catalog = loadCatalog(root);
      const mirror = findSelected(catalog, selector);
      ui.out(announce(mirror));
      if (!(await ui.confirm(yes ?? false))) return REFUSED;
      ui.out(outcomeSummary(await change(context, catalog, mirror)));
      return 0;
    });
  }

  program
    .command('doctor')
    .description('Rules, checksums, environment and freshness in one report')
    .option('--fix', 'Apply the fix the doctor can apply on its own (missing branches)')
    .option('--json')
    .action(command(runDoctor));
}

interface Confirmed {
  yes?: true;
}

interface Previewed extends Confirmed {
  dryRun?: true;
}

function prNumber(value: string): number {
  if (!/^\d+$/.test(value)) throw new InvalidArgumentError('expected a number.');
  return Number(value);
}

/** Opens the interface, or renders one frame of it into a file. */
async function openInterface(globals: Globals): Promise<number> {
  const root = resolveRoot(globals.root);
  const config = loadUserConfig();
  const plain = globals.dumpFrame === undefined && colorsDisabled(!globals.color);
  const theme = plain ? plainTheme() : resolveTheme(globals.theme, config, themesDir());
  // Ink takes a while to load and only the interface needs it.
  const {dumpFrame, runInterface} = await import('./tui/run.tsx');
  if (globals.dumpFrame !== undefined) await dumpFrame(root, theme, globals.dumpFrame, globals.dumpTab);
  else await runInterface(root, theme, config.symbols);
  return 0;
}

/** The mirror a slug or a unique repository name points at. */
function findSelected(catalog: Catalog, selector: string): Mirror {
  const mirror = findMirror(catalog, selector);
  if (mirror) return mirror;
  if (/^[^/]+\/[^/]+$/.test(selector)) throw new Error(`\`${parseSlug(selector)}\` is not in config/mirrors.yaml`);
  return selectMirrors(catalog, [selector])[0];
}

function runVerify({root, ui}: Context, options: {strict?: true; skipGenerated?: true; json?: true}): number {
  const report = verify(root, options);
  const {findings, mirrors, hooks, verifiedFiles} = report;
  if (options.json) {
    stdoutLine(JSON.stringify({mirrors, hooks, verified_files: verifiedFiles, findings}, null, 2));
  } else {
    ui.findings(findings);
    ui.out(
      `verified: ${mirrors} mirrors, ${hooks} hooks, ${verifiedFiles} files checked; ${errorsOf(findings).length} errors, ${warningsOf(findings).length} warnings`,
    );
  }
  return passes(report, options) ? 0 : 1;
}

function runBuild({root, ui}: Context, {check}: {check?: true}): number {
  const catalog = loadCatalog(root);
  const generation = generate(catalog, licenseTexts(root, catalog), recommendationsText(root));
  if (errorsOf(generation.findings).length > 0) {
    ui.findings(generation.findings);
    return 1;
  }
  const hooks = exportCatalog(catalog).hooks.flat().length;
  if (check) {
    const stale = stalePaths(root, generation);
    if (stale.length === 0) {
      ui.out(`catalog is up to date: ${hooks} hooks`);
      return 0;
    }
    for (const path of stale) ui.err(ui.paint('error', `out of date: ${path}`));
    ui.err('run `harness-tui build` and commit the result');
    return 1;
  }
  const written = writeOutputs(root, generation);
  const updated = written.length === 0 ? ' (all current)' : `; updated ${written.length}`;
  ui.out(`wrote ${hooks} hooks into ${generation.outputs.length} outputs${updated}`);
  for (const path of written) ui.out(`  ${path}`);
  return 0;
}

async function runCheck({root, ui, github}: Context, selectors: string[], {json}: {json?: true}): Promise<number> {
  const catalog = loadCatalog(root);
  const checks = await checkMirrors(catalog, github, selectors);
  if (json) {
    const rows = checks.map(({slug, kind, status, latest_release: release}) => ({slug, kind, status, release}));
    stdoutLine(JSON.stringify(rows, null, 2));
  } else {
    printChecks(ui, catalog, checks);
  }
  if (checks.some(isOutdated)) return HAS_UPDATES;
  return checks.some(check => check.status.decision === 'unreachable') ? 1 : 0;
}

async function runBump(
  {root, ui, git, github, remote}: Context,
  selector: string,
  options: Previewed & {to?: string; skipPins?: true},
): Promise<number> {
  const catalog = loadCatalog(root);
  const mirror = findSelected(catalog, selector);
  const {slug, reference, entry} = mirror;
  if (!entry.enabled) {
    throw new Error(`\`${slug}\` is disabled in config/mirrors.yaml; run \`harness-tui enable ${slug}\` first`);
  }
  let plan: UpdatePlan;
  if (options.to === undefined) {
    const checks = await checkMirrors(catalog, github, [slug]);
    const [status] = checks.map(check => check.status);
    if (status.decision === 'unreachable') throw new Error(`${slug}: ${status.reason}`);
    const [proposed] = planUpdates(catalog, checks);
    if (!proposed) {
      ui.out(`${slug}: already up to date at \`${reference}\``);
      return 0;
    }
    plan = proposed;
  } else {
    plan = planUpdate(mirror, options.to);
  }
  if (options.skipPins) plan = {...plan, pinBumps: [], pinsAfter: undefined};
  // A branch follower moves without a new ref: only its commit is newer.
  if (isNoop(plan) && plan.targetCommit === undefined) {
    ui.out(`${slug}: nothing to update`);
    return 0;
  }

  printPlan(ui, plan);
  ui.out(`commit: ${ui.paint('warning', commitSubject(bumpCommit(plan)))}`);
  printManifestDiff(ui, planEdit(manifestText(root), updateChanges(plan)));
  if (options.dryRun) {
    ui.out('dry run: nothing written or committed');
    return 0;
  }
  if (!(await ui.confirm(options.yes ?? false))) return REFUSED;
  ui.out(outcomeSummary(await bumpAndCommit(root, catalog, plan, today(), git, remote)));
  return 0;
}

async function runCommit(
  {root, ui, git}: Context,
  {message, dryRun, yes}: Previewed & {message?: string},
): Promise<number> {
  if (!(await git.isDirty(root))) {
    ui.out('working tree is clean: nothing to commit');
    return 0;
  }
  const inferred = await inferCatalogCommit(root, loadCatalog(root), git, message);
  ui.out(`commit: ${ui.paint('warning', commitSubject(inferred))}`);
  if (dryRun) {
    ui.out('dry run: nothing committed');
    return 0;
  }
  if (!(await ui.confirm(yes ?? false))) return REFUSED;
  ui.out(outcomeSummary(await commitPending(root, today(), git, message)));
  return 0;
}

async function runPr({root, ui, git, github, remote}: Context, {dryRun, yes}: Previewed): Promise<number> {
  const plan = await planPr(root, git, github);
  printPrPlan(ui, plan);
  if (dryRun) {
    ui.out('dry run: nothing pushed');
    return 0;
  }
  if (!(await ui.confirm(yes ?? false))) return REFUSED;
  const {number, url, updatedExisting} = await executePr(root, plan, git, github, remote.progress);
  ui.out(`${updatedExisting ? 'updated' : 'opened'} PR #${number}: ${url}`);
  return 0;
}

async function runRelease(
  {root, ui, git, github, remote}: Context,
  {pr, dryRun, yes}: Previewed & {pr?: number},
): Promise<number> {
  const unfinished = pr === undefined ? await planUnfinishedRelease(root, git, github) : undefined;
  const plan =
    unfinished ?? (await planRelease(root, pr ?? (await selectOpenPr(root, ui, github)), today(), git, github));
  printReleasePlan(ui, plan);
  if (dryRun) {
    ui.out('dry run: nothing merged or released');
    return 0;
  }
  if (!(await ui.confirm(yes ?? false))) return REFUSED;
  const outcome = await executeRelease(root, plan, git, github, remote.progress);
  ui.out(`released ${calVerText(outcome.version)} (merged PR #${outcome.prNumber}) -> ${outcome.releaseUrl}`);
  return 0;
}

async function selectOpenPr(root: string, ui: Ui, github: GitHubApi): Promise<number> {
  const prs = await github.openPrs(root, 'main');
  if (prs.length === 0) throw new Error('no open pull requests targeting `main`');
  const states = {
    mergeable: ui.paint('success', 'mergeable'),
    conflicting: ui.paint('error', 'CONFLICTING'),
    unknown: ui.paint('muted', 'checking'),
  };
  ui.out('open pull requests targeting `main`:');
  for (const {number, headRef, author, mergeable, title} of prs) {
    ui.out(`  #${`${number}`.padEnd(5)} ${headRef.padEnd(24)} @${author}  [${states[mergeable]}]  ${title}`);
  }
  if (!process.stdin.isTTY) throw new Error('pass `--pr <NUMBER>` when running non-interactively');
  ui.out(ui.paint('key', 'enter PR number to release:'));
  const answer = (await readLine()).replace(/^#+/, '');
  if (!/^\d+$/.test(answer)) throw new Error(`invalid PR number ${JSON.stringify(answer)}`);
  const chosen = Number(answer);
  if (!prs.some(pr => pr.number === chosen)) {
    throw new Error(`PR #${chosen} is not in the open PR list for \`main\``);
  }
  return chosen;
}

async function runSync(
  {root, ui, remote}: Context,
  selectors: string[],
  options: {commit: string[]; branch: string[]; resolve: boolean},
): Promise<number> {
  const catalog = loadCatalog(root);
  let mirrors = selectMirrors(catalog, selectors);
  if (selectors.length === 0) mirrors = mirrors.filter(mirror => mirror.entry.enabled);
  const disabled = mirrors.find(mirror => !mirror.entry.enabled)?.slug;
  if (disabled !== undefined) {
    throw new Error(`\`${disabled}\` is disabled in config/mirrors.yaml; run \`harness-tui enable ${disabled}\` first`);
  }
  const overrides = {
    commit: parsePairs(options.commit),
    branch: parsePairs(options.branch),
    withoutApi: !options.resolve,
  };
  let failed = 0;
  for (const mirror of mirrors) {
    try {
      const synced = await syncMirror(root, catalog.manifest, mirror, remote, overrides);
      const counts = `(${synced.written.length} written, ${synced.removed.length} removed)`;
      ui.out([`${synced.slug}: synced at \`${synced.reference}\` ${counts}`, ...synced.notes].join('; '));
    } catch (error) {
      ui.err(ui.paint('error', `error: ${messageOf(error)}`));
      failed++;
    }
  }
  ui.out(
    `synced ${mirrors.length - failed}/${mirrors.length} mirrors; run \`harness-tui commit\` if lock files changed`,
  );
  return failed > 0 ? 1 : 0;
}

/** `slug=value` pairs from `--commit` and `--branch`. */
function parsePairs(pairs: string[]): Map<string, string> {
  return new Map(
    pairs.map(pair => {
      const at = pair.indexOf('=');
      if (at < 0) throw new Error(`${JSON.stringify(pair)}: expected SLUG=VALUE`);
      return [pair.slice(0, at), pair.slice(at + 1)];
    }),
  );
}

async function runAdd(
  {root, ui, git, github, remote}: Context,
  slugText: string,
  options: Confirmed & {category: string; ref?: string; license?: string},
): Promise<number> {
  const catalog = loadCatalog(root);
  const slug = parseSlug(slugText);
  const category = parseCategory(options.category);
  const reference = await resolveRef(github, slug, options.ref);
  ui.out(`adding ${slug}: ${category} at \`${reference}\``);
  if (!(await ui.confirm(options.yes ?? false))) return REFUSED;
  const added = {slug, category, reference, license: options.license};
  ui.out(outcomeSummary(await addAndCommit(root, catalog, added, today(), git, remote)));
  return 0;
}

async function runDoctor(
  {root, ui, github, remote}: Context,
  {fix, json}: {fix?: true; json?: true},
): Promise<number> {
  // With `--json`, stdout holds the report alone.
  const say = (text: string) => (json ? ui.err(text) : ui.out(text));
  if (fix) {
    const fixed = await fixBranches(root, loadCatalog(root), github, remote.progress);
    say(fixed.length === 0 ? 'nothing to fix' : `filled the branch for ${fixed.join(', ')}`);
  }
  const findings = await diagnose(root, loadCatalog(root));
  if (json) stdoutLine(JSON.stringify(findings, null, 2));
  else ui.findings(findings);
  say(`doctor: ${ui.paint('muted', `${findings.length}`)} findings`);
  return errorsOf(findings).length > 0 ? 1 : 0;
}
