// Changing `config/mirrors.yaml` safely. Planning applies the changes to the text,
// then proves the result: it must parse back into exactly the manifest the
// same changes predict on the model. Otherwise nothing is ever written.
import {join} from 'node:path';
import {isDeepStrictEqual} from 'node:util';
import {MANIFEST_FILE} from '../domain/catalog.ts';
import type {HookId, RefName, Slug} from '../domain/ids.ts';
import {type MirrorEntry, type MirrorsFile, type Pins, validateManifest} from '../domain/manifest.ts';
import {writeAtomic} from '../infra/fs.ts';
import {Editor} from '../infra/yaml/edit.ts';
import {entryLines, flowList, pinLines, scalar} from '../infra/yaml/emit.ts';
import {parseManifest} from '../infra/yaml/parse.ts';
import {manifestText} from './load.ts';

/** One change to the manifest. */
export type Change =
  | {kind: 'set_ref'; slug: Slug; reference: RefName}
  /** An absent license falls back to the detected one. */
  | {kind: 'set_license'; slug: Slug; license?: string}
  | {kind: 'set_pins'; slug: Slug; pins: Pins}
  | {kind: 'set_enabled'; slug: Slug; enabled: boolean}
  | {kind: 'set_disabled_hooks'; slug: Slug; hooks: HookId[]}
  | {kind: 'set_original_disabled_hooks'; hooks: HookId[]}
  | {kind: 'add'; slug: Slug; entry: MirrorEntry}
  | {kind: 'remove'; slug: Slug};

/** A rendered, verified change to the manifest, ready to be written. */
export interface ManifestEdit {
  before: string;
  after: string;
}

/** Renders `changes` over `text` and verifies the result. */
export function planEdit(text: string, changes: Change[]): ManifestEdit {
  const expected = applyChanges(parseManifest(text), changes);
  const editor = new Editor(text);
  for (const change of changes) editText(editor, change);
  // An empty mapping must stay a mapping; a bare `mirrors:` is null.
  if (expected.mirrors.size === 0) editor.setMapping(['mirrors'], []);
  const after = editor.finish();
  if (!isDeepStrictEqual(parseManifest(after), expected)) {
    throw new Error(
      'the edit did not parse back into the intended manifest; nothing was written. This is a bug in harness-tui: please report it with the manifest attached',
    );
  }
  return {before: text, after};
}

/** Plans `changes` over the manifest on disk and writes the result. */
export function editManifest(root: string, changes: Change[]): void {
  writeAtomic(join(root, MANIFEST_FILE), planEdit(manifestText(root), changes).after);
}

/** The manifest as it will be after `changes`; the argument is not modified. */
export function applyChanges(manifest: MirrorsFile, changes: Change[]): MirrorsFile {
  const next = {...manifest, mirrors: new Map(manifest.mirrors)};
  const update = (slug: Slug, fields: Partial<MirrorEntry>) => {
    const entry = next.mirrors.get(slug);
    if (!entry) throw new Error(`\`${slug}\` is not in config/mirrors.yaml`);
    next.mirrors.set(slug, {...entry, ...fields});
  };
  for (const change of changes) {
    switch (change.kind) {
      case 'set_ref':
        update(change.slug, {reference: change.reference});
        break;
      case 'set_license':
        update(change.slug, {license: change.license});
        break;
      case 'set_pins':
        update(change.slug, {pins: change.pins});
        break;
      case 'set_enabled':
        update(change.slug, {enabled: change.enabled});
        break;
      case 'set_disabled_hooks':
        update(change.slug, {disabledHooks: change.hooks});
        break;
      case 'set_original_disabled_hooks':
        next.disabledHooks = change.hooks;
        break;
      case 'add':
        if (next.mirrors.has(change.slug)) throw new Error(`\`${change.slug}\` is already in config/mirrors.yaml`);
        next.mirrors.set(change.slug, change.entry);
        break;
      case 'remove':
        if (!next.mirrors.delete(change.slug)) throw new Error(`\`${change.slug}\` is not in config/mirrors.yaml`);
        break;
    }
  }
  validateManifest(next);
  return next;
}

function editText(editor: Editor, change: Change): void {
  /** Sets a key, or removes it when it goes back to its default. */
  const setOrClear = (path: string[], value: string | undefined) => {
    if (value !== undefined) editor.setScalar(path, value);
    else if (editor.has(path)) editor.remove(path);
  };
  const hookList = (hooks: HookId[]) => (hooks.length === 0 ? undefined : flowList(hooks));
  switch (change.kind) {
    case 'set_ref':
      editor.setScalar(['mirrors', change.slug, 'ref'], scalar(change.reference));
      break;
    case 'set_license':
      setOrClear(
        ['mirrors', change.slug, 'license'],
        change.license === undefined ? undefined : scalar(change.license),
      );
      break;
    case 'set_pins':
      editor.setMapping(['mirrors', change.slug, 'pins'], pinLines(change.pins));
      break;
    case 'set_enabled':
      setOrClear(['mirrors', change.slug, 'enabled'], change.enabled ? undefined : 'false');
      break;
    case 'set_disabled_hooks':
      setOrClear(['mirrors', change.slug, 'disabled_hooks'], hookList(change.hooks));
      break;
    case 'set_original_disabled_hooks':
      setOrClear(['disabled_hooks'], hookList(change.hooks));
      break;
    case 'add':
      editor.setMapping(['mirrors', change.slug], entryLines(change.entry));
      break;
    case 'remove':
      editor.remove(['mirrors', change.slug]);
      break;
  }
}
