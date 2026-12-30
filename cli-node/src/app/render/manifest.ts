// The root `.pre-commit-hooks.yaml`: every source's hooks, in path order.
// Upstream files are spliced in as text, so comments and quoting survive, and
// the manifest's adaptations are applied to that text. The result is always
// parsed back and compared with the hooks the rules say it must hold.
import {isDeepStrictEqual} from 'node:util';
import {type Catalog, effectiveLicense, findMirror, type Source} from '../../domain/catalog.ts';
import type {CatalogConfig} from '../../domain/config.ts';
import {type HookMap, isObject, sortedEntries} from '../../domain/hook.ts';
import {type HookId, messageOf, parseHookId, shortSha} from '../../domain/ids.ts';
import {type MirrorEntry, pinList, upstreamUrl} from '../../domain/manifest.ts';
import type {Export} from '../../domain/policy.ts';
import {indentOf} from '../../infra/yaml/edit.ts';
import {flowList, keyValue} from '../../infra/yaml/emit.ts';
import {parseHookMaps} from '../../infra/yaml/parse.ts';

/** The file header: what the file is and who owns what. */
export function header(config: CatalogConfig): string {
  const rule = `# ${'='.repeat(77)}`;
  return `${[
    rule,
    '# AUTO-GENERATED FILE — DO NOT EDIT DIRECTLY',
    rule,
    `# Consolidated pre-commit hooks catalog exported from \`${config.sourceRoot}/\`.`,
    '#',
    `# Proprietary hooks are owned by ${config.owner}.`,
    '# Mirrored/adapted hooks remain subject to their respective upstream open-source',
    '# licenses. See `THIRD_PARTY_NOTICES.md` and each hook directory for details.',
    rule,
  ].join('\n')}\n`;
}

/** The provenance comment that precedes each source. */
export function banner(catalog: Catalog, source: Source): string {
  const rule = `# ${'-'.repeat(77)}`;
  const mirror = source.slug === undefined ? undefined : findMirror(catalog, source.slug);
  if (!mirror) return `${rule}\n# Source:    ${source.rel} (original, proprietary)\n${rule}\n`;
  const commit = mirror.lock?.commit === undefined ? '' : ` (${shortSha(mirror.lock.commit)})`;
  return `${[
    rule,
    `# Source:    ${source.rel}`,
    `# Upstream:  ${upstreamUrl(mirror.entry, mirror.slug)}`,
    `# Ref:       ${mirror.reference}${commit}`,
    `# License:   ${effectiveLicense(mirror) ?? ''}`,
    rule,
  ].join('\n')}\n`;
}

/**
 * The whole manifest. Fails when a source cannot be spliced or the result does
 * not parse back to the hooks the rules demand.
 */
export function renderManifest(catalog: Catalog, exported: Export): string {
  const chunks = [header(catalog.config)];
  for (const [index, source] of catalog.sources.entries()) {
    if (exported.hooks[index].length === 0) continue;
    const entry = source.slug === undefined ? undefined : findMirror(catalog, source.slug)?.entry;
    chunks.push(banner(catalog, source), splice(source.text, entry, catalog.manifest.disabledHooks));
  }
  const expected = exported.hooks.flat().map(hook => hook.fields);
  if (expected.length === 0) chunks.push('[]\n');
  const manifest = chunks.join('');

  let parsed: HookMap[];
  try {
    parsed = parseHookMaps(manifest);
  } catch (error) {
    throw new Error(`the generated manifest is not valid YAML: ${messageOf(error)}`);
  }
  if (!isDeepStrictEqual(parsed, expected)) throw new Error(firstDifference(parsed, expected));
  return manifest;
}

function firstDifference(parsed: HookMap[], expected: HookMap[]): string {
  const index = parsed.findIndex((hook, at) => at < expected.length && !isDeepStrictEqual(hook, expected[at]));
  if (index < 0) {
    return `the generated manifest holds ${parsed.length} hooks but the rules define ${expected.length}`;
  }
  const id = (hook: HookMap) => String(hook.get('id') ?? '<missing>');
  return `the generated manifest disagrees with the catalog at hook ${index + 1}: generated \`${id(parsed[index])}\` does not match the rules' \`${id(expected[index])}\``;
}

/**
 * One source's hooks file as it goes into the manifest: a mirror's with its
 * adaptations, or an original's without the disabled hooks.
 */
export function splice(text: string, entry?: MirrorEntry, disabledOriginals: HookId[] = []): string {
  const lines = text.split('\n');
  // A leading document marker cannot be repeated inside the concatenated file.
  if (lines[0] === '---') lines.shift();
  const starts = lines.flatMap((line, index) => (line === '-' || line.startsWith('- ') ? [index] : []));
  if (starts.length === 0) throw new Error('no hook entries: expected a top-level list of `- id:` mappings');

  const skipped = entry ? [...entry.drop.map(drop => drop.id), ...entry.disabledHooks] : disabledOriginals;
  const out = lines.slice(0, starts[0]);
  for (const [position, start] of starts.entries()) {
    const item = lines.slice(start, starts[position + 1]);
    if (!entry && skipped.length === 0) {
      out.push(...item);
      continue;
    }
    const id = itemId(item);
    if (id === undefined) throw new Error(`hook #${position + 1} has no readable \`id\``);
    if (skipped.includes(id)) continue;
    if (entry) adaptItem(item, id, entry);
    out.push(...item);
  }
  return `${out.join('\n').replace(/\n+$/, '')}\n`;
}

/** Rewrites one hook block in place with its pins and overrides. */
function adaptItem(item: string[], id: HookId, entry: MirrorEntry): void {
  const indent = keyIndent(item);
  const pin = entry.pins.get(id);
  if (pin !== undefined) {
    setKey(item, indent, 'additional_dependencies', [`additional_dependencies: ${flowList(pinList(pin))}`]);
  }
  const overrides = entry.overrides.get(id);
  if (isObject(overrides)) {
    for (const [key, value] of sortedEntries(overrides)) setKey(item, indent, key, keyValue(key, value));
  }
}

function itemId(item: string[]): HookId | undefined {
  try {
    const id = parseHookMaps(item.join('\n'))[0]?.get('id');
    return typeof id === 'string' ? parseHookId(id) : undefined;
  } catch {
    return undefined;
  }
}

/** Column at which the keys of a hook block start. */
function keyIndent(item: string[]): number {
  if (item[0] === '-') return indentOf(item.slice(1).find(line => line.trim() !== '') ?? '  ');
  return 1 + indentOf(item[0].slice(1));
}

/**
 * Replaces the block's `key` with `rendered` (lines relative to the key's
 * indentation), or appends it after the block's last setting.
 */
function setKey(item: string[], indent: number, key: string, rendered: string[]): void {
  const pad = ' '.repeat(indent);
  const dash = `-${' '.repeat(indent - 1)}`;
  const indented = rendered.map(line => (line === '' ? '' : pad + line));
  const index = item.findIndex(
    line =>
      (line.startsWith(pad) || line.startsWith(dash)) &&
      (line.slice(indent) === `${key}:` || line.slice(indent).startsWith(`${key}: `)),
  );
  if (index < 0) {
    const last = item.findLastIndex(line => !/^\s*(?:#|$)/.test(line));
    item.splice(last + 1, 0, ...indented);
    return;
  }
  // The value spans every following line indented deeper than the key.
  const next = item.findIndex((line, at) => at > index && line.trim() !== '' && indentOf(line) <= indent);
  if (index === 0) indented[0] = dash + rendered[0];
  item.splice(index, (next < 0 ? item.length : next) - index, ...indented);
}
