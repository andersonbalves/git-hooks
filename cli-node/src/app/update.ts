// Moving a mirror to a newer ref, with the pins that track it.
import {type Catalog, findMirror, type Mirror} from '../domain/catalog.ts';
import {messageOf, parseRef, type Slug} from '../domain/ids.ts';
import type {Pins} from '../domain/manifest.ts';
import {type PinBump, proposePinBumps} from '../domain/pins.ts';
import type {MirrorCheck} from './check.ts';
import {type Change, editManifest} from './edit.ts';
import {type Remote, type Synced, syncMirror} from './sync.ts';

/** One mirror's intended move. */
export interface UpdatePlan {
  slug: Slug;
  from: string;
  to: string;
  /** The pinned requirements that track the ref, proposed to move along. */
  pinBumps: PinBump[];
  /** The entry's whole pins map after the bumps; absent when nothing moves. */
  pinsAfter?: Pins;
  /** The target's commit, when known. */
  targetCommit?: string;
  targetDate?: string;
}

export function planUpdate(mirror: Mirror, target: string, commit?: string, date?: string): UpdatePlan {
  const {slug, reference, entry} = mirror;
  const pinBumps = target === reference ? [] : proposePinBumps(entry.pins, reference, target);
  const moved = pinBumps.map(({hook, to}) => [hook, to] as const);
  const pinsAfter = pinBumps.length === 0 ? undefined : new Map([...entry.pins, ...moved]);
  return {slug, from: reference, to: target, pinBumps, pinsAfter, targetCommit: commit, targetDate: date};
}

/** Whether nothing would change at all. */
export function isNoop({from, to, pinBumps}: UpdatePlan): boolean {
  return from === to && pinBumps.length === 0;
}

/** The manifest changes a plan applies. */
export function updateChanges({slug, to, pinsAfter}: UpdatePlan): Change[] {
  const changes: Change[] = [{kind: 'set_ref', slug, reference: parseRef(to)}];
  if (pinsAfter) changes.push({kind: 'set_pins', slug, pins: pinsAfter});
  return changes;
}

/** One plan per active mirror whose check proposes a target. */
export function planUpdates(catalog: Catalog, checks: MirrorCheck[]): UpdatePlan[] {
  return checks.flatMap(({slug, status}) => {
    const mirror = findMirror(catalog, slug);
    if (!mirror?.entry.enabled || status.decision !== 'update_available') return [];
    return [planUpdate(mirror, status.target, status.commit ?? undefined, status.date ?? undefined)];
  });
}

/** Edits `config/mirrors.yaml`, then syncs the mirror at its new ref. */
export async function applyUpdate(root: string, catalog: Catalog, plan: UpdatePlan, remote: Remote): Promise<Synced> {
  const mirror = findMirror(catalog, plan.slug);
  if (!mirror) throw new Error(`${plan.slug}: not in the catalog`);
  editManifest(root, updateChanges(plan));
  remote.progress('config/mirrors.yaml updated');
  try {
    return await syncMirror(root, catalog.manifest, {...mirror, reference: plan.to}, remote);
  } catch (error) {
    throw new Error(`${plan.slug}: ${messageOf(error)}`);
  }
}
