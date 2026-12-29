// Reading the catalog from disk.
import {readdirSync, readFileSync} from 'node:fs';
import {join} from 'node:path';
import {assemble, type Catalog, CONFIG_FILE, type LoadedLock, LOCK_FILE, MANIFEST_FILE} from '../domain/catalog.ts';
import type {CatalogConfig} from '../domain/config.ts';
import {messageOf, type Slug} from '../domain/ids.ts';
import {isWhitelisted} from '../domain/license.ts';
import {lockLicenseFiles} from '../domain/lock.ts';
import {relativeDir} from '../domain/manifest.ts';
import {isFile, loadHooks, readIfExists, readText} from '../infra/fs.ts';
import {parseConfig, parseLock, parseManifest} from '../infra/yaml/parse.ts';

/** License file texts per mirror, `[file name, text]`. */
export type LicenseTexts = Map<Slug, [string, string][]>;

function readNamed(root: string, name: string): string {
  try {
    return readText(join(root, name));
  } catch (error) {
    throw new Error(`${name}: ${messageOf(error)}`);
  }
}

/**
 * Reads the config, the manifest, every hooks file and every lock. Fails only
 * for what could not be read at all; the rest becomes findings.
 */
export function loadCatalog(root: string): Catalog {
  const configText = readNamed(root, CONFIG_FILE);
  let config: CatalogConfig;
  try {
    config = parseConfig(configText);
  } catch (error) {
    throw new Error(`${CONFIG_FILE}: ${messageOf(error)}`);
  }
  const manifest = parseManifest(manifestText(root));
  const locks = [...manifest.mirrors].map(([slug, entry]) =>
    readLock(root, slug, relativeDir(entry.category, slug, config.sourceRoot)),
  );
  return assemble(config, manifest, loadHooks(root, config.sourceRoot), locks);
}

/** A missing lock is not a reading failure: it is reported by the catalog. */
function readLock(root: string, slug: Slug, dir: string): LoadedLock {
  try {
    const text = readIfExists(join(root, dir, LOCK_FILE));
    return {slug, lock: text === undefined ? undefined : parseLock(text)};
  } catch (error) {
    return {slug, error: messageOf(error)};
  }
}

/** The manifest exactly as stored, for editors that must keep its comments. */
export function manifestText(root: string): string {
  return readNamed(root, MANIFEST_FILE);
}

/** The text of every license file listed in each mirror's lock. */
export function licenseTexts(root: string, catalog: Catalog): LicenseTexts {
  const texts: LicenseTexts = new Map();
  for (const {slug, lock, dir} of catalog.mirrors) {
    const found = (lock ? lockLicenseFiles(lock) : []).flatMap((name): [string, string][] => {
      const path = join(root, dir, name);
      return isFile(path) ? [[name, readFileSync(path, 'utf8')]] : [];
    });
    texts.set(slug, found);
  }
  return texts;
}

/** Mirrored-looking files that are in no lock: nobody can vouch for them. */
export function unmanagedFiles(root: string, catalog: Catalog): [Slug, string][] {
  return catalog.mirrors.flatMap(({slug, lock, dir, entry}) => {
    if (!lock) return [];
    let names: string[];
    try {
      names = readdirSync(join(root, dir));
    } catch {
      return [];
    }
    return names
      .filter(name => isWhitelisted(name, entry.extraFiles) && !lock.files.has(name) && name !== 'README.md')
      .filter(name => isFile(join(root, dir, name)))
      .map((name): [Slug, string] => [slug, name]);
  });
}
