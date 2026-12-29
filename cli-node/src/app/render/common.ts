// What the generated documents share.
import {type Catalog, findMirror, type Mirror, type Source} from '../../domain/catalog.ts';
import {argsOf, entryOf, type Hook} from '../../domain/hook.ts';
import type {Export} from '../../domain/policy.ts';

/** The exported hooks of one source; `mirror` is absent for originals. */
export interface HookGroup {
  source: Source;
  mirror?: Mirror;
  hooks: Hook[];
}

/** Exported hooks by source, in catalog order, skipping empty sources. */
export function hookGroups(catalog: Catalog, exported: Export): HookGroup[] {
  return catalog.sources
    .map((source, index) => ({
      source,
      mirror: source.slug === undefined ? undefined : findMirror(catalog, source.slug),
      hooks: exported.hooks[index],
    }))
    .filter(group => group.hooks.length > 0);
}

/** A cell in a Markdown table: one line, pipes escaped. */
export function cell(value: string): string {
  return value.replaceAll('\n', ' ').trim().replaceAll('|', '\\|');
}

/** A cell wrapped in backticks, doubled when the value itself has one. */
export function code(value: string): string {
  const text = cell(value);
  return text.includes('`') ? `\`\`${text}\`\`` : `\`${text}\``;
}

/** The command plus default arguments, as pre-commit would run them. */
export function commandOf(hook: Hook): string {
  return [entryOf(hook) ?? [], argsOf(hook)].flat().join(' ');
}
