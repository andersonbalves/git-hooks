// One hook definition as found in a `.pre-commit-hooks.yaml`. Hooks keep every
// key upstream wrote, in upstream order; accessors read the keys that matter.
import {type HookId, parseHookId} from './ids.ts';

export type Json = string | number | boolean | null | Json[] | {[key: string]: Json};
export type JsonObject = {[key: string]: Json};
/** A raw hook mapping, in file order. */
export type HookMap = Map<string, Json>;

export interface Hook {
  id: HookId;
  /** Every key in file order, including `id`. */
  fields: HookMap;
}

export function isObject(value: Json | undefined): value is JsonObject {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

/** Keys in the order nested mappings are always written: sorted. */
export function sortedEntries(value: JsonObject): [string, Json][] {
  return Object.keys(value)
    .sort()
    .map(key => [key, value[key]]);
}

export function toHook(fields: HookMap): Hook {
  const found = fields.get('id') ?? null;
  try {
    const id = stringOf(found);
    if (id !== undefined) return {id: parseHookId(id), fields};
  } catch {
    // Reported below with what was found.
  }
  throw new Error(`every hook needs a string \`id\`, found ${JSON.stringify(found)}`);
}

/**
 * Scalars as pre-commit would read them: numbers and booleans become text.
 * shortcut: `1.0` reads as `1`, quote it in the hooks file if a hook ever needs it.
 */
export function stringOf(value: Json): string | undefined {
  return value === null || typeof value === 'object' ? undefined : String(value);
}

/** A hook key read as a list; a scalar is a single item. */
export function listOf(value: Json | undefined): string[] {
  if (value === undefined || value === null) return [];
  return (Array.isArray(value) ? value : [value]).flatMap(item => stringOf(item) ?? []);
}

function text(hook: Hook, key: string): string | undefined {
  const value = hook.fields.get(key);
  return typeof value === 'string' ? value : undefined;
}

export const languageOf = (hook: Hook): string => text(hook, 'language') ?? 'system';
export const entryOf = (hook: Hook): string | undefined => text(hook, 'entry');
export const nameOf = (hook: Hook): string => text(hook, 'name') ?? hook.id;
export const descriptionOf = (hook: Hook): string => text(hook, 'description') ?? '';
export const argsOf = (hook: Hook): string[] => listOf(hook.fields.get('args'));
export const stagesOf = (hook: Hook): string[] => listOf(hook.fields.get('stages'));
export const dependenciesOf = (hook: Hook): string[] => listOf(hook.fields.get('additional_dependencies'));
export const passesFilenames = (hook: Hook): boolean => hook.fields.get('pass_filenames') !== false;
export const alwaysRuns = (hook: Hook): boolean => hook.fields.get('always_run') === true;
