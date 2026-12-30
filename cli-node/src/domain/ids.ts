// Validated identifiers. Raw text is parsed once at the boundary; from there
// on these aliases say which rules a string already satisfies.

/** An upstream repository, written `<owner>/<repo>`; also a directory name. */
export type Slug = string;
/** A catalog category (`python`, `commons`, ...), also a directory name. */
export type Category = string;
/** A full 40-hexadecimal commit SHA, lowercased. */
export type Sha = string;
/** A hook id as defined in a `.pre-commit-hooks.yaml`. */
export type HookId = string;
/** A tag, a branch or a SHA; only the upstream can tell which. */
export type RefName = string;

const SEGMENT = /^(?!\.{1,2}$)[A-Za-z0-9._-]{1,100}$/;

/** The text of anything thrown. */
export function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

export function parseSlug(value: string): Slug {
  const parts = value.split('/');
  if (parts.length === 2 && parts.every(part => SEGMENT.test(part))) return value;
  throw new Error(`${JSON.stringify(value)} is not a mirror slug: expected \`<owner>/<repo>\``);
}

export function ownerOf(slug: Slug): string {
  return slug.split('/')[0];
}

export function repoOf(slug: Slug): string {
  return slug.split('/')[1];
}

/** Whether `text` names this mirror: the full slug or its repository name. */
export function matchesSelector(slug: Slug, text: string): boolean {
  return slug === text || repoOf(slug) === text;
}

export function parseCategory(value: string): Category {
  if (/^[a-z][a-z0-9-]{0,99}$/.test(value)) return value;
  throw new Error(
    `${JSON.stringify(value)} is not a category: expected lowercase letters, digits and \`-\`, starting with a letter`,
  );
}

export function parseSha(value: string): Sha {
  if (isCommitLike(value)) return value.toLowerCase();
  throw new Error(`${JSON.stringify(value)} is not a commit SHA: expected 40 hexadecimal characters`);
}

/** The first 12 characters, the abbreviation used in generated files. */
export function shortSha(sha: string): string {
  return sha.slice(0, 12);
}

export function parseHookId(value: string): HookId {
  if (/^[^\s:#[\]{},]{1,100}$/u.test(value)) return value;
  throw new Error(`${JSON.stringify(value)} is not a hook id: expected a non-empty string without whitespace`);
}

export function parseRef(value: string): RefName {
  if (/^\S+$/u.test(value)) return value;
  throw new Error(`${JSON.stringify(value)} is not a ref: expected a non-empty tag, branch or commit`);
}

/** Whether `text` has the shape of a full commit SHA. */
export function isCommitLike(text: string): boolean {
  return /^[0-9a-fA-F]{40}$/.test(text);
}

/** Byte-order comparison, the order every generated file is sorted in. */
export function compareText(a: string, b: string): number {
  return a < b ? -1 : a > b ? 1 : 0;
}
