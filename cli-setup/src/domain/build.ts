// The build of a project: the tools it has, and the text that gives it the ones
// the hooks need. What to add comes from the catalog; where it goes is here.
import type {BuildSetup, BuildTool, HooksCatalog} from './catalog.ts';

/** Build files by path, relative to the folder of the project. */
export type BuildFiles = Map<string, string>;

/** A file whose structure leaves no safe place for a change. */
export class Refusal extends Error {}

const SCRIPT = 'gradle/git-hooks.gradle';
const POM = 'pom.xml';
const BEGIN = '<!-- git-hooks: begin -->';
const END = '<!-- git-hooks: end -->';

const eolOf = (text: string) => (text.includes('\r\n') ? '\r\n' : '\n');
const plain = (text: string) => text.replaceAll('\r\n', '\n').trimEnd();

// ------------------------------------------------------------ what is there

/** Text without comments; strings are matched first, for the `//` of an address. */
function withoutComments(path: string, text: string): string {
  if (path.endsWith('.xml')) return text.replace(/<!--[\s\S]*?-->/g, '');
  if (path.endsWith('.toml')) return text.replace(/("(?:\\.|[^"\\\n])*"|'[^'\n]*')|#.*/g, '$1');
  return text.replace(/("(?:\\.|[^"\\\n])*"|'(?:\\.|[^'\\\n])*')|\/\/.*|\/\*[\s\S]*?\*\//g, '$1');
}

const mentions = (text: string, words: string[]) =>
  words.some(word => new RegExp(`(?<![\\w.-])${word.replaceAll('.', '\\.')}(?![\\w-])`).test(text));

/** Whether the project itself declares the tool, our own additions aside. */
function isInBuild(files: BuildFiles, {detect}: BuildSetup): boolean {
  return [...files].some(([path, text]) => {
    if (path === SCRIPT) return false;
    const own = path === POM ? text.replace(BLOCK, '') : text;
    return mentions(withoutComments(path, own), detect);
  });
}

/** The catalog as it applies to a build: what each hook finds there, and the arguments that leaves. */
export function fitCatalog(catalog: HooksCatalog, files: BuildFiles): HooksCatalog {
  if (!catalog.profiles.some(({hooks}) => hooks.some(({setup}) => setup))) return catalog;
  const profiles = catalog.profiles.map(profile => ({
    ...profile,
    hooks: profile.hooks.map(item => {
      const {setup, hook} = item;
      if (!setup || !isInBuild(files, setup)) return item;
      return {...item, inBuild: true, hook: hook.args ? {...hook, args: hook.args.filter(arg => !setup.drop.includes(arg))} : hook};
    }),
  }));
  return {...catalog, profiles};
}

// -------------------------------------------------------------- what to add

/** The text of a build with only some of its parts, and without the comments that divide them. */
export function compose(text: string, parts: string[]): string {
  let keep = true;
  const lines = text.split('\n').filter(line => {
    const part = /^\s*(?:\/\/|<!--)@ (\w+)/.exec(line)?.[1];
    if (part !== undefined) keep = part === 'end' || parts.includes(part);
    return part === undefined && keep;
  });
  return lines.join('\n');
}

const partsOf = (text: string) => [...new Set([...text.matchAll(/^\s*(?:\/\/|<!--)@ (\w+)/gm)].map(([, name]) => name))].filter(name => name !== 'end');

/** Whether git-hooks would have written this text, with any choice of parts, from one of the catalogs. */
function isOurs(current: string, texts: string[]): boolean {
  return texts.some(text => {
    const parts = partsOf(text);
    return Array.from({length: 2 ** parts.length}, (_, set) => parts.filter((_, i) => set & (1 << i))).some(chosen => plain(compose(text, chosen)) === plain(current));
  });
}

interface Mechanism {
  /** The file that holds the text. */
  path: string;
  /** What was added, or nothing. */
  read(files: BuildFiles): string | undefined;
  /** Whether what was added takes part in the build. */
  isActive(files: BuildFiles): boolean;
  /** The files with the text in place, or without any; `undefined` deletes one. */
  write(files: BuildFiles, text: string | undefined): BuildFiles | Map<string, string | undefined>;
  /** Where to paste by hand, and what. */
  place: string;
  snippet(text: string): string;
}

const rootBuild = (files: BuildFiles): string =>
  ['build.gradle', 'build.gradle.kts'].find(path => files.has(path)) ?? (files.has('settings.gradle.kts') ? 'build.gradle.kts' : 'build.gradle');

const lineFor = (path: string) =>
  path.endsWith('.kts')
    ? `if (providers.gradleProperty("gitHooks").isPresent) apply(from = "${SCRIPT}") // git-hooks`
    : `if (providers.gradleProperty('gitHooks').present) apply from: '${SCRIPT}' // git-hooks`;

const gradle: Mechanism = {
  path: SCRIPT,
  read: files => files.get(SCRIPT),
  isActive: files => withoutComments('', files.get(rootBuild(files)) ?? '').includes(SCRIPT),
  write(files, text) {
    const path = rootBuild(files);
    const before = files.get(path) ?? '';
    const line = lineFor(path);
    const eol = eolOf(before);
    if (text !== undefined) {
      if (gradle.isActive(files)) return new Map([[SCRIPT, text]]);
      return new Map([[SCRIPT, text], [path, before === '' || before.endsWith('\n') ? `${before}${line}${eol}` : `${before}${eol}${line}`]]);
    }
    if (!gradle.isActive(files)) return new Map([[SCRIPT, undefined]]);
    const lines = before.split(eol);
    const at = lines.indexOf(line);
    if (at === -1) throw new Refusal(`somebody changed the line that applies ${SCRIPT} in ${path}`);
    lines.splice(at, 1);
    const after = lines.join(eol);
    return new Map([[SCRIPT, undefined], [path, after === '' ? undefined : after]]);
  },
  place: `to ${SCRIPT}`,
  snippet: text => text,
};

const maven: Mechanism = {
  path: POM,
  read(files) {
    const text = files.get(POM) ?? '';
    if (!marksOf(text)) return undefined;
    let lines = plain(text.slice(text.indexOf(BEGIN) + BEGIN.length, text.indexOf(END))).split('\n').slice(1);
    const dedent = () => {
      const indent = /^\s*/.exec(lines[0] ?? '')?.[0] ?? '';
      lines = lines.map(line => (line.startsWith(indent) ? line.slice(indent.length) : line));
    };
    dedent();
    if (lines[0] === '<profiles>' && lines.at(-1) === '</profiles>') {
      lines = lines.slice(1, -1);
      dedent();
    }
    return lines.join('\n');
  },
  isActive: () => true,
  write(files, text) {
    const before = files.get(POM) ?? '';
    const own = marksOf(before) ? cutBlock(before) : before;
    return new Map([[POM, text === undefined ? own : insertBlock(own, text)]]);
  },
  place: `inside \`<profiles>\` in ${POM}, or inside a new \`<profiles>\` before \`</project>\``,
  snippet: text => `${BEGIN}\n${plain(text)}\n${END}`,
};

const MECHANISMS: Record<BuildTool, Mechanism> = {gradle, maven};

/** Whether a POM has our block; a damaged pair of marks is neither yes nor no. */
function marksOf(text: string): boolean {
  const [begins, ends] = [BEGIN, END].map(mark => text.split(mark).length - 1);
  if (begins === 0 && ends === 0) return false;
  if (begins !== 1 || ends !== 1 || text.indexOf(BEGIN) > text.indexOf(END)) throw new Refusal(`the \`git-hooks\` comments in ${POM} are damaged: delete them and what is left between them`);
  return true;
}

/** The lines of our block, both marks included. */
const BLOCK = new RegExp(`^[ \\t]*${BEGIN}[\\s\\S]*?${END}[ \\t]*(?:\\r?\\n|$)`, 'm');
function cutBlock(text: string): string {
  if (!BLOCK.test(text)) throw new Refusal(`the \`git-hooks\` comments in ${POM} are not on lines of their own`);
  return text.replace(BLOCK, '');
}

/** Puts the profile at the end of `<profiles>`, or of the project when it has none. */
function insertBlock(pom: string, profile: string): string {
  const {profiles, project, ids} = closingTags(pom);
  if (ids.includes('git-hooks')) throw new Refusal(`${POM} has a \`git-hooks\` profile of its own`);
  const at = profiles ?? project;
  const start = pom.lastIndexOf('\n', at - 1) + 1;
  const indent = pom.slice(start, at);
  if (indent.trim() !== '') throw new Refusal(`the closing tag in ${POM} shares its line with something else`);
  const unit = /\n([ \t]+)</.exec(pom)?.[1] ?? '  ';
  const outer = indent + unit;
  const shift = (text: string, by: string) => plain(text).split('\n').map(line => (line ? by + line : line));
  const body = profiles === undefined ? [`${outer}<profiles>`, ...shift(profile, outer + unit), `${outer}</profiles>`] : shift(profile, outer);
  const block = [outer + BEGIN, ...body, outer + END, ''].join(eolOf(pom));
  const after = pom.slice(0, start) + block + pom.slice(start);
  if (cutBlock(after) !== pom) throw new Refusal(`the change to ${POM} could not be undone`);
  return after;
}

const TOKEN = /<!--[\s\S]*?-->|<!\[CDATA\[[\s\S]*?\]\]>|<\?[\s\S]*?\?>|<!\w[^>]*>|<(\/?)([^\s/>]+)(?:"[^"]*"|'[^']*'|[^>"'])*>/g;

/** Where the elements that can take a profile end, and the profiles already there. */
function closingTags(pom: string): {profiles?: number; project: number; ids: string[]} {
  const refuse = () => new Refusal(`the structure of ${POM} is not one git-hooks can edit`);
  const open: string[] = [];
  const ids: string[] = [];
  let profiles: number | undefined;
  let project: number | undefined;
  let textFrom = 0;
  for (const {0: token, 1: slash, 2: name, index} of pom.matchAll(TOKEN)) {
    if (name === undefined) continue;
    const path = open.join('/');
    if (slash) {
      if (open.pop() !== name) throw refuse();
      if (path === 'project/profiles/profile/id') ids.push(pom.slice(textFrom, index).trim());
      if (path === 'project/profiles') profiles = index;
      if (path === 'project') project = index;
    } else if (token.endsWith('/>')) {
      if (path === 'project' && name === 'profiles') throw refuse();
    } else {
      open.push(name);
      textFrom = index + token.length;
    }
  }
  if (project === undefined || open.length > 0) throw refuse();
  return {profiles, project, ids};
}

// ---------------------------------------------------------------- planning

/** A hook that needs a part added to the build. */
export interface Need {
  setup: BuildSetup;
  part: string;
}

export interface BuildPlan<T> {
  /** New text by path; `undefined` deletes the file. */
  edits: Map<string, string | undefined>;
  /** The ones that cannot have their part: why, and what to do by hand. */
  blocked: Map<T, {why: string; fix: string}>;
  /** The ones whose part is not in the build now. */
  absent: Map<T, string>;
  notes: string[];
}

/** What to change in a build so that it has what these hooks need, and nothing else of ours. */
export function planBuild<T extends Need>(files: BuildFiles, needs: Record<BuildTool, T[]>, target: HooksCatalog, earlier: HooksCatalog[]): BuildPlan<T> {
  const plan: BuildPlan<T> = {edits: new Map(), blocked: new Map(), absent: new Map(), notes: []};
  for (const [tool, mechanism] of Object.entries(MECHANISMS) as [BuildTool, Mechanism][]) {
    const wanted = needs[tool];
    const {path} = mechanism;
    const source = target.builds[tool] ?? '';
    const text = wanted.length > 0 ? compose(source, wanted.map(({part}) => part)) : undefined;
    const block = (items: T[], why: string) => {
      for (const item of items) {
        plan.blocked.set(item, {why, fix: `Add this ${mechanism.place}, and select the hook again:\n${mechanism.snippet(compose(source, [item.part]))}`});
      }
    };
    try {
      const current = mechanism.read(files);
      if (current === undefined && text === undefined) continue;
      const lacking = wanted.filter(({setup}) => current === undefined || !mentions(withoutComments(path, current), setup.detect));
      for (const item of mechanism.isActive(files) ? lacking : wanted) plan.absent.set(item, path);
      if (current !== undefined && !isOurs(current, [target, ...earlier].flatMap(({builds}) => builds[tool] ?? []))) {
        plan.notes.push(`${path} keeps what somebody changed in the text git-hooks had added${text === undefined ? ', although no hook uses it any more' : ''}`);
        block(lacking, `somebody changed what git-hooks had added to ${path}`);
        continue;
      }
      for (const [file, after] of mechanism.write(files, text)) {
        const before = files.get(file);
        if (before === undefined ? after !== undefined : after === undefined || plain(after) !== plain(before)) plan.edits.set(file, after);
      }
    } catch (error) {
      if (!(error instanceof Refusal)) throw error;
      if (wanted.length === 0) plan.notes.push(error.message);
      block(wanted, error.message);
    }
  }
  return plan;
}
