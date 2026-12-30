// `config/mirrors.yaml`: the hand-maintained mirror catalog and source of truth.
// Every entry states an intent; what it resolves to lives in the lock.
import {posix} from 'node:path';
import {errorFinding, type Finding, findingLine} from './finding.ts';
import type {Json} from './hook.ts';
import {type Category, type HookId, ownerOf, type RefName, repoOf, type Slug} from './ids.ts';

/** `ref` for entries that declare none when the file sets no `default_ref`. */
const DEFAULT_REF = 'main';
/** Download from GitHub itself when no mirror is configured. */
const GITHUB = 'https://github.com';

export interface MirrorsFile {
  /** Replaces `https://github.com` in every archive URL. */
  githubMirrorUrl?: string;
  defaultRef?: RefName;
  /** Original (hand-authored) hooks toggled off from the exported catalog. */
  disabledHooks: HookId[];
  /** Keyed by slug; the file's order is preserved for display. */
  mirrors: Map<Slug, MirrorEntry>;
}

export interface MirrorEntry {
  category: Category;
  /** Disabled mirrors keep their settings but have no local files or hooks. */
  enabled: boolean;
  /** Defaults to `https://github.com/<slug>`. */
  upstream?: string;
  /** Overrides the file-level `github_mirror_url` for this mirror. */
  githubMirrorUrl?: string;
  /** Tag, branch or commit. Absent means "follow `default_ref`". */
  reference?: RefName;
  /** Overrides the license detected at sync time. */
  license?: string;
  /** Replaces `additional_dependencies` of the given hooks when generating. */
  pins: Pins;
  /** Hooks toggled off from export while keeping their pins and overrides. */
  disabledHooks: HookId[];
  /** Hooks permanently excluded, each with the reason. */
  drop: DropEntry[];
  /** Any other hook key to replace when generating. */
  overrides: Map<HookId, Json>;
  /** Extra top-level files to mirror besides the hooks and license files. */
  extraFiles: string[];
}

/** One requirement or a list of them; both read the same to the build. */
export type PinValue = string | string[];
export type Pins = Map<HookId, PinValue>;

export interface DropEntry {
  id: HookId;
  reason?: string;
}

/** An entry that states only its category. */
export function newEntry(category: Category): MirrorEntry {
  return {
    category,
    enabled: true,
    upstream: undefined,
    githubMirrorUrl: undefined,
    reference: undefined,
    license: undefined,
    pins: new Map(),
    disabledHooks: [],
    drop: [],
    overrides: new Map(),
    extraFiles: [],
  };
}

export function pinList(pin: PinValue): string[] {
  return typeof pin === 'string' ? [pin] : pin;
}

/** An invalid manifest, carrying every finding that explains it. */
export class ManifestError extends Error {
  readonly findings: Finding[];

  constructor(findings: Finding[]) {
    super(findings.map(findingLine).join('\n'));
    this.findings = findings;
  }
}

/** Rules the types cannot express: a dropped hook is not pinned. */
export function validateManifest(file: MirrorsFile): void {
  const findings = [...file.mirrors].flatMap(([slug, entry]) =>
    entry.drop
      .filter(drop => entry.pins.has(drop.id))
      .map(drop =>
        errorFinding(
          'drop_conflicts',
          slug,
          `\`${drop.id}\` is dropped and also pinned in the manifest`,
          'remove the pin or the `drop` entry',
        ),
      ),
  );
  if (findings.length > 0) throw new ManifestError(findings);
}

/** The ref an entry follows: its own, else the file default, else `main`. */
export function effectiveRef(file: MirrorsFile, slug: Slug): string {
  return file.mirrors.get(slug)?.reference ?? file.defaultRef ?? DEFAULT_REF;
}

/** The archive host for a mirror: its own, else the file's, else GitHub. */
export function effectiveMirror(file: MirrorsFile, slug: Slug): string {
  return (file.mirrors.get(slug)?.githubMirrorUrl ?? file.githubMirrorUrl ?? GITHUB).replace(/\/+$/, '');
}

/** `{mirror}/{owner}/{repo}/archive/{ref}.zip`, at the entry's ref by default. */
export function archiveUrl(file: MirrorsFile, slug: Slug, reference = effectiveRef(file, slug)): string {
  return `${effectiveMirror(file, slug)}/${slug}/archive/${encodeSegment(reference)}.zip`;
}

export function upstreamUrl(entry: MirrorEntry, slug: Slug): string {
  return entry.upstream ?? `${GITHUB}/${slug}`;
}

/** `<source_root>/<category>/<owner>/<repo>`, relative to the root. */
export function relativeDir(category: Category, slug: Slug, sourceRoot: string): string {
  return posix.join(sourceRoot, category, ownerOf(slug), repoOf(slug));
}

/** Percent-encodes one URL path segment, leaving unreserved characters alone. */
export function encodeSegment(segment: string): string {
  return encodeURIComponent(segment).replace(
    /[!'()*]/g,
    char => `%${char.charCodeAt(0).toString(16).toUpperCase()}`,
  );
}
