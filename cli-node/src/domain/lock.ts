// `sync.lock.yaml`: what a manifest entry resolved to the last time it was
// synchronized. Only the tool writes it.
import type {RefName, Sha} from './ids.ts';
import {isLicenseFile} from './license.ts';

export interface LockFile {
  /** The manifest ref at sync time. Differing from the manifest means stale. */
  reference: RefName;
  /** Absent only when the upstream commit could not be resolved. */
  commit?: Sha;
  /** `YYYY-MM-DD`. */
  synced?: string;
  /** The upstream's default branch, as reported by GitHub. */
  branch?: string;
  /** Detected from the license files; the manifest's `license` overrides it. */
  license?: string;
  /** Mirrored file name to sha256 of its bytes. */
  files: Map<string, string>;
}

/** The names in `files` that are license files. */
export function lockLicenseFiles(lock: LockFile): string[] {
  return [...lock.files.keys()].filter(isLicenseFile);
}
