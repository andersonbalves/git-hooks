// The assembled catalog: manifest entries, their locks and the hook files on
// disk, with any structural drift between the three turned into findings.
import type {CatalogConfig} from './config.ts';
import {errorFinding, type Finding, warningFinding} from './finding.ts';
import type {Hook} from './hook.ts';
import {compareText, matchesSelector, messageOf, parseSlug, type Slug} from './ids.ts';
import {NOASSERTION} from './license.ts';
import {type LockFile, lockLicenseFiles} from './lock.ts';
import {effectiveRef, type MirrorEntry, type MirrorsFile, relativeDir} from './manifest.ts';

export const MANIFEST_FILE = 'config/mirrors.yaml';
export const CONFIG_FILE = 'config/catalog.yaml';
/** Everything below it is written by `build`. */
export const GENERATED_DIR = 'config/generated/';
/** Name of the hooks file inside every source directory. */
export const HOOKS_FILE = '.pre-commit-hooks.yaml';
/** Name of the lock file inside every mirror directory. */
export const LOCK_FILE = 'sync.lock.yaml';
/** Directory name for hooks authored in this repository. */
export const ORIGINALS = 'originals';

/** One `.pre-commit-hooks.yaml`, verbatim and parsed. */
export interface Source {
  /** Directory holding the file, relative to the root, `/`-separated. */
  rel: string;
  category: string;
  /** `unknown` is a path that matches no known layout. */
  kind: 'original' | 'mirror' | 'unknown';
  /** Set for mirrors only. */
  slug?: Slug;
  /** The file exactly as stored. The generated manifest splices this text. */
  text: string;
  hooks: Hook[];
  /** Why the file cannot be used; `hooks` is empty when this is set. */
  error?: string;
}

export function hooksFileOf(source: Source): string {
  return `${source.rel}/${HOOKS_FILE}`;
}

/** One manifest entry together with what is known about it on disk. */
export interface Mirror {
  slug: Slug;
  entry: MirrorEntry;
  /** The manifest's effective ref: the entry's own, or the default. */
  reference: string;
  lock?: LockFile;
  /** Mirror directory relative to the root, `/`-separated. */
  dir: string;
  /** Absent when no hooks file was found. */
  source?: Source;
}

/** The manifest's license override when set, else the one detected at sync. */
export function effectiveLicense(mirror: Mirror): string | undefined {
  return mirror.entry.license ?? mirror.lock?.license;
}

export interface Catalog {
  config: CatalogConfig;
  manifest: MirrorsFile;
  /** Every hooks file, sorted by path: the order of the generated files. */
  sources: Source[];
  /** Every manifest entry, in manifest order. */
  mirrors: Mirror[];
  /** Structural drift found while assembling. */
  findings: Finding[];
}

/** A hooks file as read from disk: its text and hooks, or why there are none. */
export interface LoadedSource {
  rel: string;
  text?: string;
  hooks?: Hook[];
  error?: string;
}

/** A mirror's lock as read from disk: missing, invalid, or parsed. */
export interface LoadedLock {
  slug: Slug;
  lock?: LockFile;
  error?: string;
}

/**
 * Applies the layout rules. Nothing here fails: a catalog that cannot be used
 * is returned with the reasons in `findings`.
 */
export function assemble(
  config: CatalogConfig,
  manifest: MirrorsFile,
  loadedSources: LoadedSource[],
  loadedLocks: LoadedLock[],
): Catalog {
  const findings: Finding[] = [];
  const sources = loadedSources
    .map(loaded => classify(loaded, config.sourceRoot, findings))
    .sort((a, b) => compareText(a.rel, b.rel));
  const bySlug = new Map(sources.map(source => [source.slug, source]));
  const locks = new Map(loadedLocks.map(loaded => [loaded.slug, loaded]));
  const invalidLocks = new Set<Slug>();

  const mirrors = [...manifest.mirrors].map(([slug, entry]): Mirror => {
    const problem = locks.get(slug)?.error;
    if (problem !== undefined) {
      invalidLocks.add(slug);
      findings.push(
        errorFinding(
          'lock_invalid',
          slug,
          `${LOCK_FILE} is invalid: ${problem}`,
          `run \`harness-tui sync ${slug}\` to rewrite it`,
        ),
      );
    }
    return {
      slug,
      entry,
      reference: effectiveRef(manifest, slug),
      lock: locks.get(slug)?.lock,
      dir: relativeDir(entry.category, slug, config.sourceRoot),
      source: bySlug.get(slug),
    };
  });

  findings.push(...sourceFindings(sources, new Set(manifest.mirrors.keys())));
  for (const mirror of mirrors) findings.push(...mirrorFindings(mirror, invalidLocks.has(mirror.slug)));
  return {config, manifest, sources, mirrors, findings};
}

function sourceFindings(sources: Source[], declared: Set<Slug>): Finding[] {
  const findings: Finding[] = [];
  for (const source of sources) {
    if (source.error !== undefined) {
      findings.push(
        errorFinding('hooks_file_invalid', source.rel, source.error, `fix or remove ${hooksFileOf(source)}`),
      );
    }
    if (source.slug !== undefined && !declared.has(source.slug)) {
      findings.push(
        errorFinding(
          'orphan_mirror_directory',
          source.slug,
          `${hooksFileOf(source)} is not declared in config/mirrors.yaml`,
          `add an entry for \`${source.slug}\` under \`mirrors:\` or delete the directory`,
        ),
      );
    }
  }
  return findings;
}

function mirrorFindings(mirror: Mirror, invalidLock: boolean): Finding[] {
  const {slug, entry, source, lock, dir} = mirror;
  const syncHint = `run \`harness-tui sync ${slug}\``;
  if (!entry.enabled) {
    if (!source && !lock) return [];
    return [
      errorFinding(
        'manifest_invalid',
        slug,
        `mirror is disabled in config/mirrors.yaml but its local files are still under ${dir}`,
        `delete ${dir}/ or re-enable \`${slug}\``,
      ),
    ];
  }
  const findings: Finding[] = [];
  if (!source) {
    findings.push(errorFinding('mirror_missing_hooks_file', slug, `no ${HOOKS_FILE} under ${dir}`, syncHint));
  } else if (source.rel !== dir) {
    findings.push(
      errorFinding(
        'manifest_invalid',
        slug,
        `declared in category \`${entry.category}\` but its files are at ${source.rel}`,
        'move the directory or change `category`',
      ),
    );
  }
  if (!lock) {
    if (!invalidLock) {
      findings.push(errorFinding('lock_missing', slug, `${dir}/${LOCK_FILE} does not exist`, syncHint));
    }
    return findings;
  }
  if (lock.reference !== mirror.reference) {
    findings.push(
      errorFinding(
        'lock_stale',
        slug,
        `lock was synced at \`${lock.reference}\` but config/mirrors.yaml says \`${mirror.reference}\``,
        syncHint,
      ),
    );
  }
  if (lock.commit === undefined) {
    findings.push(errorFinding('lock_commit_missing', slug, 'lock records no commit SHA', syncHint));
  }
  if (lock.branch === undefined) {
    findings.push(warningFinding('lock_branch_missing', slug, 'lock records no upstream default branch'));
  }
  if (lockLicenseFiles(lock).length === 0) {
    findings.push(
      errorFinding(
        'license_file_missing',
        slug,
        'no license file mirrored',
        'upstream files may only be copied under a permissive license; author an equivalent hook in originals/ instead',
      ),
    );
  }
  if (entry.license === undefined && lock.license === NOASSERTION) {
    findings.push(
      errorFinding(
        'license_unidentified',
        slug,
        'the mirrored license files match no known license',
        `set \`license\` under \`${slug}\` in config/mirrors.yaml`,
      ),
    );
  }
  return findings;
}

export function findMirror(catalog: Catalog, slug: Slug | undefined): Mirror | undefined {
  return catalog.mirrors.find(mirror => mirror.slug === slug);
}

/**
 * The mirrors command-line selectors resolve to. A selector is a slug or a
 * repository name; a name shared by two slugs is ambiguous.
 */
export function selectMirrors(catalog: Catalog, selectors: string[]): Mirror[] {
  if (selectors.length === 0) return catalog.mirrors;
  return selectors.map(selector => {
    const matches = catalog.mirrors.filter(mirror => matchesSelector(mirror.slug, selector));
    if (matches.length === 0) throw new Error(`\`${selector}\` is not a mirror in config/mirrors.yaml`);
    if (matches.length > 1) {
      const candidates = matches.map(mirror => mirror.slug).join(', ');
      throw new Error(`\`${selector}\` matches more than one mirror: ${candidates}`);
    }
    return matches[0];
  });
}

/** Decides from its path whether a loaded file is an original or a mirror. */
function classify(loaded: LoadedSource, sourceRoot: string, findings: Finding[]): Source {
  const {rel, text = '', hooks = [], error} = loaded;
  const underRoot = rel.startsWith(`${sourceRoot}/`) ? rel.slice(sourceRoot.length + 1) : rel;
  const parts = underRoot.split('/');
  const base = {rel, category: parts[0], text, hooks, error};
  if (parts.length === 2 && parts[1] === ORIGINALS) return {...base, kind: 'original'};
  if (parts.length === 3) {
    try {
      return {...base, kind: 'mirror', slug: parseSlug(`${parts[1]}/${parts[2]}`)};
    } catch (problem) {
      findings.push(errorFinding('hooks_file_invalid', rel, messageOf(problem)));
    }
  } else {
    findings.push(
      errorFinding(
        'hooks_file_invalid',
        rel,
        `expected under <category>/${ORIGINALS}/ or <category>/<org>/<repo>/, found ${rel}`,
      ),
    );
  }
  return {...base, kind: 'unknown'};
}
