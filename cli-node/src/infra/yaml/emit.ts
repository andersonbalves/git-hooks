// Emitting the YAML this tool owns: new blocks in `config/mirrors.yaml` and whole
// lock files, always in the shape the editor in `edit.ts` expects.
import {isObject, type Json, sortedEntries, stringOf} from '../../domain/hook.ts';
import type {LockFile} from '../../domain/lock.ts';
import type {MirrorEntry, Pins, PinValue} from '../../domain/manifest.ts';
import {compareText} from '../../domain/ids.ts';

const ALWAYS_QUOTED =
  /^(?:y|yes|n|no|true|false|on|off|null|~|nan)$|^[+-]?(?:\d[\d_]*(?:\.\d*)?|\.\d+)(?:e[+-]?\d+)?$|^0[xob][0-9a-f_]+$/i;

/** A YAML scalar: plain when nothing could misread it, else double quoted. */
export function scalar(value: string): string {
  const plain =
    value.trim() === value &&
    !/[\n\t]|: | #|:$/.test(value) &&
    /^(?:[\p{Alphabetic}\p{N}_]|-\S)/u.test(value) &&
    !ALWAYS_QUOTED.test(value);
  return plain ? value : JSON.stringify(value);
}

/** `[a, b]` out of a list of scalars. */
export function flowList(items: string[]): string {
  return `[${items.map(flowScalar).join(', ')}]`;
}

/** Inside `[...]`, commas and brackets would also be misread. */
function flowScalar(value: string): string {
  return /[,[\]{}]/.test(value) ? JSON.stringify(value) : scalar(value);
}

function pinText(pin: PinValue): string {
  return typeof pin === 'string' ? scalar(pin) : flowList(pin);
}

/** The children of a `pins:` key. */
export function pinLines(pins: Pins): string[] {
  return [...pins].map(([hook, pin]) => `${scalar(hook)}: ${pinText(pin)}`);
}

function indent(line: string): string {
  return line === '' ? line : `  ${line}`;
}

/** A manifest entry as the children of its `<slug>:` key. */
export function entryLines(entry: MirrorEntry): string[] {
  const lines = [`category: ${scalar(entry.category)}`];
  if (!entry.enabled) lines.push('enabled: false');
  for (const [key, value] of [
    ['upstream', entry.upstream],
    ['github_mirror_url', entry.githubMirrorUrl],
    ['ref', entry.reference],
    ['license', entry.license],
  ]) {
    if (value !== undefined) lines.push(`${key}: ${scalar(value)}`);
  }
  if (entry.pins.size > 0) lines.push('pins:', ...pinLines(entry.pins).map(indent));
  if (entry.disabledHooks.length > 0) lines.push(`disabled_hooks: ${flowList(entry.disabledHooks)}`);
  if (entry.drop.length > 0) {
    lines.push('drop:');
    for (const {id, reason} of entry.drop) {
      lines.push(`  - id: ${scalar(id)}`);
      if (reason !== undefined) lines.push(`    reason: ${scalar(reason)}`);
    }
  }
  if (entry.overrides.size > 0) {
    lines.push('overrides:');
    for (const [hook, value] of entry.overrides) lines.push(...keyValue(scalar(hook), value).map(indent));
  }
  if (entry.extraFiles.length > 0) lines.push(`extra_files: ${flowList(entry.extraFiles)}`);
  return lines;
}

/** `key: value` as one line, or `key:` followed by an indented block. */
export function keyValue(key: string, value: Json): string[] {
  if (Array.isArray(value)) {
    const texts = value.map(stringOf);
    if (value.length > 0 && !texts.includes(undefined)) {
      return [`${key}: [${value.map(item => (typeof item === 'string' ? flowScalar(item) : String(item))).join(', ')}]`];
    }
    return value.length === 0 ? [`${key}: []`] : [`${key}:`, ...value.flatMap(itemLines).map(indent)];
  }
  if (isObject(value)) {
    const fields = sortedEntries(value);
    if (fields.length === 0) return [`${key}: {}`];
    return [`${key}:`, ...fields.flatMap(([name, field]) => keyValue(scalar(name), field)).map(indent)];
  }
  return [`${key}: ${jsonScalar(value)}`];
}

function itemLines(value: Json): string[] {
  if (Array.isArray(value)) return [`- ${JSON.stringify(value)}`];
  if (!isObject(value)) return [`- ${jsonScalar(value)}`];
  const lines = sortedEntries(value).flatMap(([name, field]) => keyValue(scalar(name), field));
  return lines.length === 0 ? ['- {}'] : lines.map((line, index) => (index === 0 ? `- ${line}` : `  ${line}`));
}

function jsonScalar(value: string | number | boolean | null): string {
  return typeof value === 'string' ? scalar(value) : String(value);
}

/** A whole lock file, header comment included. */
export function lockText(lock: LockFile): string {
  const lines = [
    '# Managed by `harness-tui sync`. Do not edit by hand: change `ref` in',
    '# config/mirrors.yaml, then run `harness-tui sync` again.',
    `ref: ${scalar(lock.reference)}`,
    `commit: ${lock.commit ?? 'null'}`,
  ];
  if (lock.synced !== undefined) lines.push(`synced: "${lock.synced}"`);
  if (lock.branch !== undefined) lines.push(`branch: ${scalar(lock.branch)}`);
  if (lock.license !== undefined) lines.push(`license: ${scalar(lock.license)}`);
  lines.push('files:');
  const files = [...lock.files].sort(([a], [b]) => compareText(a, b));
  for (const [name, digest] of files) lines.push(`  ${scalar(name)}: ${digest}`);
  return `${lines.join('\n')}\n`;
}
