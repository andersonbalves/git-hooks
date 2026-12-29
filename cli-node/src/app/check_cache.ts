// Upstream checks remembered between sessions, each tied to the pinned state
// it was made against so a moved mirror never shows an outdated answer.
import type {Mirror} from '../domain/catalog.ts';
import {readText, writeAtomic} from '../infra/fs.ts';
import type {MirrorCheck} from './check.ts';

export interface CheckedMirror {
  check: MirrorCheck;
  /** The mirror's ref and locked commit when it was checked. */
  reference: string;
  commit: string | null;
  /** Unix seconds. */
  at: number;
}

export function rememberCheck(check: MirrorCheck, mirror: Mirror, at: number): CheckedMirror {
  return {check, reference: mirror.reference, commit: mirror.lock?.commit ?? null, at};
}

/**
 * The answer for `mirror` as it is now: unchanged when it did not move, up to
 * date when it moved to the proposed target, else nothing: it must be asked again.
 */
export function revalidate(checked: CheckedMirror, mirror: Mirror): CheckedMirror | undefined {
  const {reference} = mirror;
  const commit = mirror.lock?.commit ?? null;
  if (checked.reference === reference && checked.commit === commit) return checked;
  const {status} = checked.check;
  if (status.decision !== 'update_available' || status.target !== reference) return undefined;
  if (status.commit !== null && status.commit !== commit) return undefined;
  return {...checked, check: {...checked.check, status: {decision: 'up_to_date'}}, reference, commit};
}

/** The remembered checks. A missing or unreadable cache is an empty one. */
export function loadChecks(path: string): CheckedMirror[] {
  try {
    const checks = JSON.parse(readText(path));
    return checks.every((item: CheckedMirror) => item.check.slug && item.check.status.decision) ? checks : [];
  } catch {
    return [];
  }
}

/** Remembers every check that got an answer. */
export function saveChecks(path: string, checks: CheckedMirror[]): void {
  writeAtomic(path, JSON.stringify(checks.filter(({check}) => check.status.decision !== 'unreachable')));
}
