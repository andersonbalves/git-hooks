// YAML at the edge: text goes in, validated domain values come out.
import {type Document, isAlias, isMap, isScalar, isSeq, type Node, parseDocument} from 'yaml';
import {HOOKS_FILE} from '../../domain/catalog.ts';
import type {CatalogConfig} from '../../domain/config.ts';
import {CATALOG, errorFinding} from '../../domain/finding.ts';
import {type Hook, type HookMap, isObject, type Json, toHook} from '../../domain/hook.ts';
import {messageOf, parseCategory, parseHookId, parseRef, parseSha, parseSlug} from '../../domain/ids.ts';
import type {LockFile} from '../../domain/lock.ts';
import {
  ManifestError,
  type MirrorEntry,
  type MirrorsFile,
  newEntry,
  type PinValue,
  validateManifest,
} from '../../domain/manifest.ts';

/** Longest YAML error message carried into a finding. */
const MAX_ERROR_LEN = 400;

function clip(message: string): string {
  return message.length <= MAX_ERROR_LEN ? message : `${message.slice(0, MAX_ERROR_LEN)}…`;
}

/** pre-commit reads hooks files as YAML 1.1, where these are booleans. */
const yaml11Booleans = {
  tag: 'tag:yaml.org,2002:bool',
  default: true,
  test: /^(?:y|yes|n|no|on|off)$/i,
  resolve: (text: string) => /^(?:y|yes|on)$/i.test(text),
};

/** One position in a parsed document, with the checks decoders need. */
export class YamlNode {
  readonly #node: Node | null | undefined;
  readonly #doc: Document;
  readonly #path: string;

  constructor(node: Node | null | undefined, doc: Document, path = '') {
    this.#node = isAlias(node) ? node.resolve(doc) : node;
    this.#doc = doc;
    this.#path = path;
  }

  fail(message: string): never {
    throw new Error(this.#path === '' ? message : `${this.#path}: ${message}`);
  }

  #child(node: unknown, step: string): YamlNode {
    return new YamlNode(node as Node | null, this.#doc, this.#path === '' ? step : `${this.#path}.${step}`);
  }

  /** The text exactly as written (`1.10` stays `1.10`), absent for null. */
  optionalText(): string | undefined {
    const node = this.#node;
    if (node === null || node === undefined) return undefined;
    if (!isScalar(node)) return this.fail('expected a string');
    if (node.type !== 'PLAIN') return String(node.value);
    return node.value === null ? undefined : node.source;
  }

  text(): string {
    return this.optionalText() ?? this.fail('expected a string');
  }

  boolean(): boolean {
    const value = isScalar(this.#node) ? this.#node.value : undefined;
    return typeof value === 'boolean' ? value : this.fail('expected true or false');
  }

  list(): YamlNode[] {
    if (!isSeq(this.#node)) return this.fail('expected a list');
    return this.#node.items.map((item, index) => this.#child(item, String(index)));
  }

  /** The entries of a mapping, in file order. */
  entries(): Map<string, YamlNode> {
    if (!isMap(this.#node)) return this.fail('expected a mapping');
    return new Map(
      this.#node.items.map(({key, value}) => {
        const name = String(isScalar(key) ? key.value : key);
        return [name, this.#child(value, name)];
      }),
    );
  }

  /** The entries of a mapping that may hold only `known` keys. */
  fields(known: string[]): Map<string, YamlNode> {
    const entries = this.entries();
    for (const key of entries.keys()) {
      if (!known.includes(key)) this.fail(`unknown field \`${key}\`, expected one of ${known.join(', ')}`);
    }
    return entries;
  }

  json(): Json {
    return toJson(this.#node ? this.#node.toJS(this.#doc, {mapAsMap: true}) : null);
  }
}

/** Parsed mappings are `Map`s, which keep file order; JSON values are objects. */
function toJson(value: unknown): Json {
  if (value instanceof Map) return Object.fromEntries([...value].map(([key, item]) => [String(key), toJson(item)]));
  if (Array.isArray(value)) return value.map(toJson);
  return (value ?? null) as Json;
}

function required(fields: Map<string, YamlNode>, key: string, owner: YamlNode): YamlNode {
  return fields.get(key) ?? owner.fail(`missing field \`${key}\``);
}

/** Parses one YAML document and hands its root to `decode`. */
export function parseYaml<T>(text: string, decode: (root: YamlNode) => T): T {
  try {
    const doc = parseDocument(text, {merge: true, stringKeys: true, customTags: tags => [yaml11Booleans, ...tags]});
    if (doc.errors.length > 0) throw doc.errors[0];
    return decode(new YamlNode(doc.contents, doc));
  } catch (error) {
    throw new Error(`invalid YAML: ${clip(messageOf(error).trimEnd())}`);
  }
}

/** Parses `config/mirrors.yaml` and applies the manifest rules. */
export function parseManifest(text: string): MirrorsFile {
  let file: MirrorsFile;
  try {
    file = parseYaml(text, manifestFile);
  } catch (error) {
    throw new ManifestError([errorFinding('manifest_invalid', CATALOG, `config/mirrors.yaml: ${messageOf(error)}`)]);
  }
  validateManifest(file);
  return file;
}

function optionalRef(node: YamlNode | undefined): string | undefined {
  const text = node?.optionalText();
  return text === undefined ? undefined : parseRef(text);
}

function hookIds(node: YamlNode | undefined): string[] {
  return node?.list().map(item => parseHookId(item.text())) ?? [];
}

function manifestFile(root: YamlNode): MirrorsFile {
  const fields = root.fields(['github_mirror_url', 'default_ref', 'disabled_hooks', 'mirrors']);
  return {
    githubMirrorUrl: fields.get('github_mirror_url')?.optionalText(),
    defaultRef: optionalRef(fields.get('default_ref')),
    disabledHooks: hookIds(fields.get('disabled_hooks')),
    mirrors: new Map(
      [...required(fields, 'mirrors', root).entries()].map(([slug, node]) => [parseSlug(slug), manifestEntry(node)]),
    ),
  };
}

function manifestEntry(node: YamlNode): MirrorEntry {
  const fields = node.fields([
    'category',
    'enabled',
    'upstream',
    'github_mirror_url',
    'ref',
    'license',
    'pins',
    'disabled_hooks',
    'drop',
    'overrides',
    'extra_files',
  ]);
  const hookMap = <T>(key: string, decode: (value: YamlNode) => T): Map<string, T> =>
    new Map([...(fields.get(key)?.entries() ?? [])].map(([id, value]) => [parseHookId(id), decode(value)]));
  return {
    ...newEntry(parseCategory(required(fields, 'category', node).text())),
    enabled: fields.get('enabled')?.boolean() ?? true,
    upstream: fields.get('upstream')?.optionalText(),
    githubMirrorUrl: fields.get('github_mirror_url')?.optionalText(),
    reference: optionalRef(fields.get('ref')),
    license: fields.get('license')?.optionalText(),
    pins: hookMap('pins', pinValue),
    disabledHooks: hookIds(fields.get('disabled_hooks')),
    drop:
      fields
        .get('drop')
        ?.list()
        .map(item => {
          const drop = item.fields(['id', 'reason']);
          return {id: parseHookId(required(drop, 'id', item).text()), reason: drop.get('reason')?.optionalText()};
        }) ?? [],
    overrides: hookMap('overrides', value => value.json()),
    extraFiles:
      fields
        .get('extra_files')
        ?.list()
        .map(item => item.text()) ?? [],
  };
}

function pinValue(node: YamlNode): PinValue {
  const value = node.json();
  if (typeof value === 'string') return value;
  if (Array.isArray(value) && value.every(item => typeof item === 'string')) return value;
  return node.fail(`a pin must be a string or a list of strings, found ${JSON.stringify(value)}`);
}

/** Parses `config/catalog.yaml`; keys this tool does not read are ignored. */
export function parseConfig(text: string): CatalogConfig {
  return parseYaml(text, root => {
    const fields = root.entries();
    const text = (key: string) => required(fields, key, root).text();
    return {
      owner: text('owner'),
      repositoryUrl: text('repository_url'),
      sourceRoot: text('source_root'),
      output: text('output'),
      docsOutput: text('docs_output'),
      noticesOutput: fields.get('notices_output')?.optionalText(),
      skillCatalogOutput: fields.get('skill_catalog_output')?.optionalText(),
    };
  });
}

/** Parses a `sync.lock.yaml`. */
export function parseLock(text: string): LockFile {
  return parseYaml(text, root => {
    const fields = root.fields(['ref', 'commit', 'synced', 'branch', 'license', 'files']);
    const commit = fields.get('commit')?.optionalText();
    const synced = fields.get('synced')?.optionalText()?.trim();
    if (synced !== undefined && !/^\d{4}-\d{2}-\d{2}$/.test(synced)) root.fail(`synced: \`${synced}\` is not a date`);
    return {
      reference: parseRef(required(fields, 'ref', root).text()),
      commit: commit === undefined ? undefined : parseSha(commit),
      synced,
      branch: fields.get('branch')?.optionalText(),
      license: fields.get('license')?.optionalText(),
      files: new Map([...required(fields, 'files', root).entries()].map(([name, digest]) => [name, digest.text()])),
    };
  });
}

/** Parses a list of hook mappings, keeping each one's key order. */
export function parseHookMaps(text: string): HookMap[] {
  return parseYaml(text, root =>
    root.list().map(item => {
      const value = item.json();
      if (!isObject(value)) return item.fail('expected a mapping');
      return new Map(Object.entries(value));
    }),
  );
}

/** Parses a `.pre-commit-hooks.yaml`: a list of hooks with usable ids. */
export function parseHooks(text: string): Hook[] {
  try {
    return parseHookMaps(text).map(toHook);
  } catch (error) {
    throw new Error(clip(`${HOOKS_FILE}: ${messageOf(error)}`));
  }
}
