// Typing into dialogs: what each key does to the overlay's own fields, and what
// the fields mean once submitted.
import {isDeepStrictEqual} from 'node:util';
import type {MirrorSettings} from '../app/commit_flow.ts';
import type {Mirror} from '../domain/catalog.ts';
import {type HookId, parseHookId, parseRef} from '../domain/ids.ts';
import {pinList, type PinValue} from '../domain/manifest.ts';
import type {EditOverlay} from './state.ts';

/** One key press: its name as in the key registry, and any text it types. */
export interface Press {
  key: string;
  text?: string;
}

/** `text` after a key press typed in it. */
export function typed(text: string, {key, text: added}: Press): string {
  if (key === 'backspace') return [...text].slice(0, -1).join('');
  return text + (added ?? '');
}

/** Moves the focus of a dialog with `count` stops; whether the key did that. */
export function movedFocus(overlay: {focus: number}, {key}: Press, count: number): boolean {
  const by = {tab: 1, '↓': 1, 'shift-tab': -1, '↑': -1}[key];
  if (by !== undefined) overlay.focus = (overlay.focus + by + count) % count;
  return by !== undefined;
}

/** The fixed fields before the pins: ref and license. */
const FIRST_PIN = 2;

export const newPinIndex = (edit: EditOverlay): number => FIRST_PIN + edit.hooks.length;
export const saveIndex = (edit: EditOverlay): number => newPinIndex(edit) + 1;
export const uninstallIndex = (edit: EditOverlay): number => newPinIndex(edit) + 2;

export function editOverlay({slug, reference, entry}: Mirror): EditOverlay {
  const pins = [...entry.pins.values()].map(pin => pinList(pin).join(', '));
  return {
    kind: 'edit',
    slug,
    fields: [reference, entry.license ?? '', ...pins, ''],
    hooks: [...entry.pins.keys()],
    focus: 0,
  };
}

/** Applies a key that edits the fields or the list of pins. */
export function editPress(edit: EditOverlay, press: Press): void {
  if (movedFocus(edit, press, uninstallIndex(edit) + 1)) return;
  const scratch = newPinIndex(edit);
  if (press.key === 'ctrl-n') {
    const [hook, requirement] = startedPin(edit.fields[scratch]);
    edit.hooks.push(hook);
    edit.fields.splice(scratch, 1, requirement, '');
    edit.focus = scratch;
  } else if (press.key === 'ctrl-d' || press.key === 'delete') {
    if (edit.focus < FIRST_PIN || edit.focus >= scratch) return;
    edit.hooks.splice(edit.focus - FIRST_PIN, 1);
    edit.fields.splice(edit.focus, 1);
  } else if (edit.focus <= scratch) {
    edit.fields[edit.focus] = typed(edit.fields[edit.focus], press);
  }
}

/** A pin row from whatever the scratch field holds so far. */
function startedPin(text: string): [HookId, string] {
  try {
    return parseNewPin(text);
  } catch {
    try {
      return [parseHookId(text.trim()), ''];
    } catch {
      return ['new-hook', ''];
    }
  }
}

/** `hook: requirement` from the new-pin field. */
export function parseNewPin(text: string): [HookId, string] {
  const colon = text.indexOf(':');
  if (colon < 0) throw new Error(`${JSON.stringify(text)}: expected \`hook: requirement\``);
  const requirement = text.slice(colon + 1).trim();
  const hook = parseHookId(text.slice(0, colon).trim());
  if (requirement === '') throw new Error(`${JSON.stringify(text)}: the requirement is empty`);
  return [hook, requirement];
}

/** One requirement, or several separated by `, ` as the dialog shows them. */
function pinValue(text: string): PinValue {
  const items = text.split(/,\s+/).filter(item => item !== '');
  return items.length === 1 ? items[0] : items;
}

/** What the dialog changes about `mirror`; throws on a field it cannot read. */
export function editedSettings({fields, hooks}: EditOverlay, mirror: Mirror): MirrorSettings {
  const [reference, license, ...values] = fields.map(field => field.trim());
  if (reference === '') throw new Error('`ref` cannot be empty');
  parseRef(reference);
  const scratch = values.pop() ?? '';
  const rows = hooks.map((hook, index): [HookId, string] => [hook, values[index]]);
  if (scratch !== '') rows.push(parseNewPin(scratch));
  // An emptied value removes the pin.
  const pins = new Map(rows.filter(([, text]) => text !== '').map(([hook, text]) => [hook, pinValue(text)]));

  const settings: MirrorSettings = {};
  if (reference !== mirror.reference) settings.reference = reference;
  if (license !== (mirror.entry.license ?? '')) settings.license = license || null;
  if (!isDeepStrictEqual(pins, mirror.entry.pins)) settings.pins = pins;
  return settings;
}
