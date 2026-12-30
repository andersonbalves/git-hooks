// Deciding what "there is an update" means for a mirror's ref. Pure: callers
// pass the tags and heads GitHub reported and get a decision.
import {compareText} from './ids.ts';

export interface Version {
  major: bigint;
  minor: bigint;
  patch: bigint;
  /** Pre-release text without the leading `-`; empty for stable versions. */
  pre: string;
}

const NUMBER = '(0|[1-9]\\d*)';
const SEMVER = new RegExp(
  `^${NUMBER}\\.${NUMBER}\\.${NUMBER}(?:-((?:0|[1-9]\\d*|\\d*[A-Za-z-][0-9A-Za-z-]*)(?:\\.(?:0|[1-9]\\d*|\\d*[A-Za-z-][0-9A-Za-z-]*))*))?(?:\\+[0-9A-Za-z-]+(?:\\.[0-9A-Za-z-]+)*)?$`,
);

function compareNumber(a: bigint, b: bigint): number {
  return a < b ? -1 : a > b ? 1 : 0;
}

/**
 * Version order as these repositories mean it: semver, except that a numeric
 * pre-release identifier compares against the leading digits of an
 * alphanumeric one. `4.0.0-alpha.3-1` is a re-publication of `alpha.3`, so it
 * stays below `alpha.8`, which strict semver would get backwards.
 */
export function compareVersions(a: Version, b: Version): number {
  return (
    compareNumber(a.major, b.major) ||
    compareNumber(a.minor, b.minor) ||
    compareNumber(a.patch, b.patch) ||
    comparePrerelease(a.pre, b.pre)
  );
}

function comparePrerelease(a: string, b: string): number {
  if (a === '' || b === '') return a === b ? 0 : a === '' ? 1 : -1;
  const left = a.split('.');
  const right = b.split('.');
  for (let index = 0; index < Math.min(left.length, right.length); index++) {
    const order = compareIdentifier(left[index], right[index]);
    if (order !== 0) return order;
  }
  return left.length - right.length;
}

function compareIdentifier(x: string, y: string): number {
  const isNumber = (text: string) => /^\d+$/.test(text);
  const leading = (text: string) => /^\d+/.exec(text)?.[0];
  if (isNumber(x) && isNumber(y)) return compareNumber(BigInt(x), BigInt(y));
  if (isNumber(x)) {
    const digits = leading(y);
    return digits === undefined ? -1 : compareNumber(BigInt(x), BigInt(digits)) || -1;
  }
  if (isNumber(y)) {
    const digits = leading(x);
    return digits === undefined ? 1 : compareNumber(BigInt(digits), BigInt(y)) || 1;
  }
  return compareText(x, y);
}

/**
 * The first point in `tag` from which the rest is `major.minor.patch`. The
 * text before it is the tag family's prefix (`v`, `cli-v`, nothing...).
 */
export function splitVersion(tag: string): {prefix: string; version: Version} | undefined {
  for (let start = 0; start < tag.length; start++) {
    const match = SEMVER.exec(tag.slice(start));
    if (match) {
      return {
        prefix: tag.slice(0, start),
        version: {major: BigInt(match[1]), minor: BigInt(match[2]), patch: BigInt(match[3]), pre: match[4] ?? ''},
      };
    }
  }
  return undefined;
}

/** The version part of a ref: `v1.2.3` gives `1.2.3`. */
export function versionText(tag: string): string | undefined {
  const split = splitVersion(tag);
  return split && tag.slice(split.prefix.length);
}

/**
 * Tags newer than `current`, ascending. Only tags of the same family count,
 * and pre-releases are only proposed to mirrors already on one.
 */
export function newerTags(current: string, tags: string[]): string[] {
  const now = splitVersion(current);
  if (!now) return [];
  return tags
    .filter(tag => tag !== current)
    .flatMap(tag => {
      const split = splitVersion(tag);
      const eligible =
        split?.prefix === now.prefix &&
        compareVersions(split.version, now.version) > 0 &&
        (now.version.pre !== '' || split.version.pre === '');
      return eligible ? [{tag, version: split.version}] : [];
    })
    .sort((a, b) => compareVersions(a.version, b.version) || compareText(a.tag, b.tag))
    .map(({tag}) => tag);
}

/** The highest stable version among all tags, regardless of family. */
export function newestStableTag(tags: string[]): string | undefined {
  let best: {tag: string; version: Version} | undefined;
  for (const tag of tags) {
    const version = splitVersion(tag)?.version;
    if (!version || version.pre !== '') continue;
    if (!best || compareVersions(version, best.version) > 0) best = {tag, version};
  }
  return best?.tag;
}

/** Whether a move may break users under semver: a new major, or a new minor on `0.x`. */
export function mayBreak(from: string, to: string): boolean {
  const a = splitVersion(from)?.version;
  const b = splitVersion(to)?.version;
  if (!a || !b) return false;
  return a.major !== b.major || (a.major === 0n && a.minor !== b.minor);
}
