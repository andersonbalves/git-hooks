// Reading, creating and changing prek configurations. A change touches only the
// text of what differs, and its result is always parsed back and compared.
import {isDeepStrictEqual} from 'node:util';
import {parse as parseToml, patch as patchToml} from '@decimalturn/toml-patch';
import {isAlias, isCollection, isMap, isPair, isScalar, isSeq, type Node, type Pair, parseDocument, stringify} from 'yaml';
import type {Hook} from '../domain/catalog.ts';
import {messageOf} from '../domain/errors.ts';
import type {Config, ConfigFile, Format, RepoEntry} from '../domain/project.ts';

/** Parsers return tables without a prototype, `Map`s or aliases: plain values compare. */
const plain = (value: unknown) => JSON.parse(JSON.stringify(value ?? null));

export function parseConfig(format: Format, text: string): Config {
  let data: Config;
  if (format === 'toml') data = plain(parseToml(text));
  else {
    const document = parseDocument(text, {merge: true});
    if (document.errors.length > 0) throw document.errors[0];
    data = plain(document.toJS());
  }
  if (data === null) data = {repos: []};
  if (typeof data !== 'object' || Array.isArray(data)) throw new Error('expected a table of settings');
  data.repos ??= [];
  const isList = (value: unknown) => Array.isArray(value) && value.every(item => typeof item === 'object' && item !== null);
  if (!isList(data.repos) || !data.repos.every(({hooks}) => hooks === undefined || isList(hooks))) {
    throw new Error('`repos` must be a list of repositories, each with a list of `hooks`');
  }
  return data;
}

// ------------------------------------------------------------------- writing

export const configName = (format: Format): string => (format === 'toml' ? 'prek.toml' : '.pre-commit-config.yaml');

export function createConfig(format: Format, data: Config): string {
  const {repos, ...settings} = data;
  const lines = Object.entries(settings);
  if (format === 'yaml') {
    const top = lines.map(([key, value]) => `${key}: ${yamlFlow(value)}\n`).join('');
    const list = repos.map(repo => `\n${yamlItem(repo, 2, '\n')}`).join('');
    return `${top}\nrepos:${list || ' []\n'}`;
  }
  const top = lines.map(([key, value]) => `${key} = ${tomlValue(value)}\n`).join('');
  return `${top}${repos.length === 0 ? 'repos = []\n' : repos.map(repo => `\n${tomlRepo(repo, '\n')}`).join('')}`;
}

/** JSON strings are valid TOML strings, and so are its lists of them. */
function tomlValue(value: unknown): string {
  if (Array.isArray(value)) return `[${value.map(tomlValue).join(', ')}]`;
  if (typeof value !== 'object' || value === null) return JSON.stringify(value).replaceAll('\x7f', '\\u007f');
  const fields = Object.entries(value).map(([key, item]) => `${/^[\w-]+$/.test(key) ? key : JSON.stringify(key)} = ${tomlValue(item)}`);
  return `{ ${fields.join(', ')} }`;
}

function tomlRepo({hooks, ...fields}: RepoEntry, eol: string): string {
  const lines = Object.entries(fields).map(([key, value]) => `${key} = ${tomlValue(value)}`);
  return ['[[repos]]', ...lines, 'hooks = [', ...hooks.map(hook => `  ${tomlValue(hook)},`), ']', ''].join(eol);
}

const yamlFlow = (value: unknown): string =>
  stringify(value, {collectionStyle: 'flow', flowCollectionPadding: false, lineWidth: 0, defaultStringType: 'PLAIN'}).trimEnd();

/** A repository or a hook as an item of a block list, line break included. */
function yamlItem(value: object, indent: number, eol: string): string {
  const pad = ' '.repeat(indent);
  return Object.entries(value)
    .map(([key, item], index) => `${pad}${index === 0 ? '- ' : '  '}${yamlField(key, item, indent + 2, eol)}`)
    .join('');
}

function yamlField(key: string, value: unknown, indent: number, eol: string): string {
  const isBlock = Array.isArray(value) && value.length > 0 && value.every(item => typeof item === 'object');
  if (!isBlock) return `${key}: ${yamlFlow(value).replaceAll('\n', eol)}${eol}`;
  return `${key}:${eol}${value.map(item => yamlItem(item, indent + 2, eol)).join('')}`;
}

// ------------------------------------------------------------------- editing

/** The text of a configuration changed to mean `next`, or an error. */
export function editConfig(file: ConfigFile, next: Config): string {
  if (isDeepStrictEqual(file.data, next)) return file.text;
  let problem = 'the result would not mean what was intended';
  try {
    const text = file.format === 'toml' ? editToml(file, next) : editYaml(file, next);
    if (isDeepStrictEqual(parseConfig(file.format, text), next)) return text;
  } catch (error) {
    problem = messageOf(error).split('\n')[0];
  }
  throw new Error(
    `${file.path} was not changed, because it could not be edited safely (${problem}). Edit it by hand: ${changedEntries(file.data, next).join(', ')}`,
  );
}

/** Names what differs, for a user who has to change it by hand. */
function changedEntries(before: Config, after: Config): string[] {
  const entries = ({repos, ...settings}: Config) =>
    new Map<string, unknown>([
      ...Object.entries(settings),
      ...repos.flatMap(({hooks, ...repo}) => [
        [`repository ${repo.repo}`, repo] as const,
        ...(hooks ?? []).map((hook: Hook) => [`hook ${hook.alias ?? hook.id}`, hook] as const),
      ]),
    ]);
  const [old, wanted] = [entries(before), entries(after)];
  return [...new Set([...old.keys(), ...wanted.keys()])].filter(key => !isDeepStrictEqual(old.get(key), wanted.get(key)));
}

const eolOf = (text: string): string => (text.includes('\r\n') ? '\r\n' : '\n');

function editToml({text, data}: ConfigFile, next: Config): string {
  // The library misplaces a new `[[repos]]` between ones that have `[[repos.hooks]]`,
  // and writes an empty list in one line: new repositories go at the end instead.
  const hasTables = /^\s*\[\[\s*repos\s*\]\]/m.test(text);
  const added = hasTables || data.repos.length === 0 ? next.repos.slice(keptRepos(data, next)) : [];
  if (added.length === 0) return patchToml(text, next);
  const {repos, ...settings} = next;
  const kept = repos.slice(0, repos.length - added.length);
  const eol = eolOf(text);
  const edited = patchToml(text, kept.length > 0 ? {...settings, repos: kept} : settings);
  const start = edited.trimEnd();
  return [...(start ? [start + eol] : []), ...added.map(repo => tomlRepo(repo, eol))].join(eol);
}

/** How many of the next repositories were there before; new ones come last. */
function keptRepos(before: Config, next: Config): number {
  const known = new Set(before.repos.map(({repo}) => repo));
  const first = next.repos.findIndex(({repo}) => !known.has(repo));
  return first === -1 ? next.repos.length : first;
}

interface Splice {
  start: number;
  end: number;
  text: string;
}

function editYaml({text, data}: ConfigFile, next: Config): string {
  const document = parseDocument(text, {merge: true});
  const eol = eolOf(text);
  if (!document.contents) return `${text}${text === '' || text.endsWith('\n') ? '' : eol}${createConfig('yaml', next).replaceAll('\n', eol)}`;
  const splices = new YamlEditor(text, eol).diff(document.contents, data, next);
  let result = text;
  // Backwards, so that earlier positions stay valid. At the same one, what is cut
  // goes before what is inserted, which would be cut too; insertions keep their order.
  for (const {start, end, text: piece} of splices.map((splice, i) => ({...splice, i})).sort((a, b) => b.start - a.start || b.end - a.end || b.i - a.i)) {
    result = result.slice(0, start) + piece + result.slice(end);
  }
  return result;
}

type Range = [number, number, number];
type Table = Record<string, unknown>;
const isTable = (value: unknown): value is Table => typeof value === 'object' && value !== null && !Array.isArray(value);

/** Finds the smallest pieces of text to replace. */
class YamlEditor {
  readonly #text: string;
  readonly #eol: string;

  constructor(text: string, eol: string) {
    this.#text = text;
    this.#eol = eol;
  }

  diff(node: Node, before: unknown, after: unknown): Splice[] {
    if (isDeepStrictEqual(before, after)) return [];
    if (isMap(node) && isTable(before) && isTable(after)) return this.#map(node.items as Pair<Node, Node | null>[], node, before, after);
    if (isSeq(node) && Array.isArray(before) && Array.isArray(after) && after.length > 0 && before.length > 0) {
      return this.#list(node.items as Node[], node, before, after);
    }
    const [start, end] = rangeOf(node);
    return [{start, end, text: yamlFlow(after)}];
  }

  #map(items: Pair<Node, Node | null>[], node: Node, before: Table, after: Table): Splice[] {
    const splices: Splice[] = [];
    const flow = isCollection(node) && node.flow === true;
    const nameOf = (pair: Pair<Node, Node | null>) => String(isScalar(pair.key) ? pair.key.value : pair.key);
    const keys = new Set(items.map(nameOf));
    items.forEach((pair, index) => {
      const key = nameOf(pair);
      if (!(key in before) || isDeepStrictEqual(before[key], after[key])) return;
      if (after[key] === undefined) splices.push(flow ? this.#cutFlow(items.map(pairRange), index, items.slice(0, index).some(item => after[nameOf(item)] !== undefined)) : this.#cutLines(pairRange(pair)));
      else if (needsBlock(before[key], after[key]) && !flow) {
        // `repos: []` or an empty `repos:` becomes a block list.
        const start = this.#text.indexOf(':', rangeOf(pair.key)[1]) + 1;
        const end = Math.max(start, pair.value ? rangeOf(pair.value)[1] : start);
        const value = yamlField(key, after[key], this.#column(rangeOf(pair.key)[0]), this.#eol).slice(key.length + 1);
        splices.push({start, end, text: value.slice(0, -this.#eol.length)});
      } else if (pair.value) splices.push(...this.diff(pair.value, before[key], after[key]));
      else throw new Error(`\`${key}\` has no value to replace`);
    });
    const added = Object.keys(after).filter(key => !keys.has(key) && !isDeepStrictEqual(before[key], after[key]));
    if (added.length === 0) return splices;
    if (flow) {
      const end = contentEnd(node) - 1;
      const last = items.at(-1);
      const at = last ? pairRange(last)[1] : end;
      return [...splices, {start: at, end: at, text: added.map((key, i) => `${last || i > 0 ? ', ' : ''}${key}: ${yamlFlow(after[key])}`).join('')}];
    }
    const at = this.#lineEnd(contentEnd(node));
    const indent = this.#column(rangeOf(items[0].key)[0]);
    const text = added.map(key => ' '.repeat(indent) + yamlField(key, after[key], indent, this.#eol)).join('');
    return [...splices, this.#insertLines(at, text)];
  }

  #list(items: Node[], node: Node, before: unknown[], after: unknown[]): Splice[] {
    const flow = isCollection(node) && node.flow === true;
    const splices: Splice[] = [];
    const ranges = items.map((item): Range => rangeOf(item));
    const lines = ranges.map(range => this.#lineStart(range[0]));
    const indent = flow ? 0 : this.#column(this.#text.lastIndexOf('-', ranges[0][0]));
    const insert = (index: number, values: unknown[]) => {
      if (values.length === 0) return;
      if (flow) {
        const at = index < items.length ? ranges[index][0] : contentEnd(items[items.length - 1]);
        const text = values.map(yamlFlow);
        splices.push({start: at, end: at, text: index < items.length ? text.map(item => `${item}, `).join('') : text.map(item => `, ${item}`).join('')});
        return;
      }
      const at = index < items.length ? lines[index] : this.#lineEnd(contentEnd(node));
      splices.push(this.#insertLines(at, values.map(value => (isTable(value) ? yamlItem(value, indent, this.#eol) : `${' '.repeat(indent)}- ${yamlFlow(value)}${this.#eol}`)).join('')));
    };

    let next = 0;
    const positionOf = (index: number, from: number) => after.findIndex((value, i) => i >= from && identity(value) === identity(before[index]));
    if (flow && items.every((_, index) => positionOf(index, 0) === -1)) return [{start: rangeOf(node)[0], end: rangeOf(node)[1], text: yamlFlow(after)}];
    items.forEach((item, index) => {
      const at = positionOf(index, next);
      if (at === -1) {
        splices.push(flow ? this.#cutFlow(ranges, index, next > 0) : this.#cutLines([this.#text.lastIndexOf('-', ranges[index][0]), contentEnd(item), 0]));
        return;
      }
      insert(index, after.slice(next, at));
      splices.push(...this.diff(item, before[index], after[at]));
      next = at + 1;
    });
    insert(items.length, after.slice(next));
    return splices;
  }

  /** Removes the lines of a block entry, which must not share its first one. */
  #cutLines([from, to]: Range): Splice {
    const start = this.#lineStart(from);
    if (this.#text.slice(start, from).trim() !== '') throw new Error('an entry shares its line with another');
    return {start, end: this.#lineEnd(to), text: ''};
  }

  /** Removes one entry of `[a, b]` or `{a: 1, b: 2}` with the comma that goes with it. */
  #cutFlow(ranges: Range[], index: number, hasOneBefore: boolean): Splice {
    if (hasOneBefore) return {start: ranges[index - 1][1], end: ranges[index][1], text: ''};
    return {start: ranges[index][0], end: ranges[index + 1]?.[0] ?? ranges[index][1], text: ''};
  }

  #insertLines(at: number, text: string): Splice {
    const open = at > 0 && this.#text[at - 1] !== '\n';
    return {start: at, end: at, text: open ? this.#eol + text : text};
  }

  #lineStart(at: number): number {
    return this.#text.lastIndexOf('\n', at - 1) + 1;
  }

  #column(at: number): number {
    return at - this.#lineStart(at);
  }

  /** The start of the line after `at`; a block scalar already ends there. */
  #lineEnd(at: number): number {
    if (this.#text[at - 1] === '\n') return at;
    const end = this.#text.indexOf('\n', at);
    return end === -1 ? this.#text.length : end + 1;
  }
}

/** A list of tables where there was nothing. */
function needsBlock(before: unknown, after: unknown): boolean {
  const isEmpty = before === null || (Array.isArray(before) && before.length === 0);
  return isEmpty && Array.isArray(after) && isTable(after[0]);
}

/** What makes an item of a list the same one after a change. */
function identity(value: unknown): string {
  if (!isTable(value)) return JSON.stringify(value);
  return 'repo' in value ? `repo ${value.repo}` : `hook ${value.id} ${value.alias ?? ''}`;
}

function rangeOf(node: Node): Range {
  if (!node.range) throw new Error('an entry has no position');
  return node.range as Range;
}

const pairRange = (pair: Pair<Node, Node | null>): Range => [rangeOf(pair.key)[0], pair.value ? contentEnd(pair.value) : rangeOf(pair.key)[1], 0];

/** Where the text of a node really ends, without what follows a block. */
function contentEnd(node: Node): number {
  if (!isAlias(node) && isCollection(node) && !node.flow) {
    const last = node.items.at(-1);
    if (isPair(last)) return pairRange(last as Pair<Node, Node | null>)[1];
    if (last) return contentEnd(last as Node);
  }
  return rangeOf(node)[1];
}
