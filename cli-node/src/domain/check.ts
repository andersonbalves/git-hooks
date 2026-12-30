// Deciding whether a mirror has an update upstream. Pure.
import {isCommitLike} from './ids.ts';
import {newerTags, newestStableTag} from './version.ts';

export type Decision =
  | {decision: 'up_to_date'}
  | {decision: 'update_available'; target: string; commit: string | null; date: string | null}
  | {decision: 'unreachable'; reason: string};

export type RefKind = 'tag' | 'branch' | 'commit';

/** A full SHA is a commit; the tag list decides the rest. */
export function classify(reference: string, tags: string[]): RefKind {
  if (isCommitLike(reference)) return 'commit';
  return tags.includes(reference) ? 'tag' : 'branch';
}

export interface Inputs {
  /** All upstream tag names. */
  tags: string[];
  /** The commit a branch ref points to now. */
  head?: string;
  /** The commit recorded in the lock, when synced. */
  lockedCommit?: string | null;
}

/** Compares the pinned ref with the upstream state. */
export function evaluate(reference: string, {tags, head, lockedCommit}: Inputs): Decision {
  const proposal = (target: string | undefined): Decision =>
    target === undefined
      ? {decision: 'up_to_date'}
      : {decision: 'update_available', target, commit: null, date: null};
  switch (classify(reference, tags)) {
    case 'tag':
      return proposal(newerTags(reference, tags).at(-1));
    case 'branch':
      if (head === undefined) {
        return {decision: 'unreachable', reason: `could not resolve the head of \`${reference}\``};
      }
      return head === lockedCommit
        ? {decision: 'up_to_date'}
        : {decision: 'update_available', target: reference, commit: head, date: null};
    case 'commit':
      // A pinned commit cannot move; the question is whether a release exists.
      return proposal(newestStableTag(tags));
  }
}
