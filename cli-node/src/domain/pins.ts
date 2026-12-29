// Proposing pin bumps. A bump is proposed for every pin that mentions the old
// ref's version, and only for those: any other pin is a deliberate choice.
import type {HookId} from './ids.ts';
import {type Pins, type PinValue, pinList} from './manifest.ts';
import {versionText} from './version.ts';

export interface PinBump {
  hook: HookId;
  from: PinValue;
  to: PinValue;
}

/** The hooks whose pins should move from `oldRef` to `newRef`. */
export function proposePinBumps(pins: Pins, oldRef: string, newRef: string): PinBump[] {
  const old = versionText(oldRef);
  const next = versionText(newRef);
  if (old === undefined || next === undefined) return [];
  return [...pins].flatMap(([hook, from]) => {
    if (!pinList(from).some(item => item.includes(old))) return [];
    const to = typeof from === 'string' ? from.replaceAll(old, () => next) : from.map(item => item.replaceAll(old, () => next));
    return [{hook, from, to}];
  });
}
