// Building: the catalog turned into the files it generates.
import {join} from 'node:path';
import type {Catalog} from '../domain/catalog.ts';
import {CATALOG, errorFinding, errorsOf, type Finding, sortFindings} from '../domain/finding.ts';
import {messageOf} from '../domain/ids.ts';
import {exportCatalog, licenseFindings} from '../domain/policy.ts';
import {readIfExists, writeAtomic} from '../infra/fs.ts';
import type {LicenseTexts} from './load.ts';
import {checkRecommendations} from './recommendations.ts';
import {renderCatalogDoc} from './render/catalog_doc.ts';
import {hookGroups} from './render/common.ts';
import {HOOKS_CATALOG_FILE, renderHooksCatalog} from './render/hooks_catalog.ts';
import {renderManifest} from './render/manifest.ts';
import {renderNotices} from './render/notices.ts';
import {renderReadme} from './render/readme.ts';

/** One generated file; `path` is relative to the root, `/`-separated. */
export interface Output {
  path: string;
  content: string;
}

/** What `build` would write, plus everything it found wrong on the way. */
export interface Generation {
  /** Empty when any error was found: a broken catalog overwrites nothing. */
  outputs: Output[];
  findings: Finding[];
}

/** Renders every generated file; the result depends only on the arguments. */
export function generate(catalog: Catalog, texts: LicenseTexts, recommended?: string): Generation {
  const {config, mirrors} = catalog;
  const exported = exportCatalog(catalog);
  const checked = checkRecommendations(recommended, catalog, exported);
  const findings = sortFindings([
    ...catalog.findings,
    ...exported.findings,
    ...checked.findings,
    ...mirrors.filter(mirror => mirror.entry.enabled).flatMap(licenseFindings),
  ]);
  if (errorsOf(findings).length > 0) return {outputs: [], findings};

  let manifest: string;
  try {
    manifest = renderManifest(catalog, exported);
  } catch (error) {
    return {outputs: [], findings: [errorFinding('operation_failed', CATALOG, messageOf(error))]};
  }
  const docs = renderCatalogDoc(hookGroups(catalog, exported), config);
  const outputs = [
    {path: config.output, content: manifest},
    {path: config.docsOutput, content: docs},
  ];
  if (checked.recommendations) {
    outputs.push({path: HOOKS_CATALOG_FILE, content: renderHooksCatalog(catalog, exported, checked.recommendations)});
  }
  if (config.skillCatalogOutput !== undefined) outputs.push({path: config.skillCatalogOutput, content: docs});

  // A mirror is documented only once it is active and both halves are known.
  const documented = mirrors.filter(mirror => mirror.entry.enabled && mirror.source && mirror.lock);
  if (config.noticesOutput !== undefined && documented.length > 0) {
    outputs.push({path: config.noticesOutput, content: renderNotices(config.owner, documented, texts)});
  }
  for (const mirror of documented) {
    outputs.push({path: `${mirror.dir}/README.md`, content: renderReadme(mirror)});
  }
  return {outputs, findings};
}

function staleOutputs(root: string, {outputs}: Generation): Output[] {
  return outputs.filter(output => {
    try {
      return readIfExists(join(root, output.path)) !== output.content;
    } catch {
      return true;
    }
  });
}

/** Generated files whose content on disk is missing or out of date. */
export function stalePaths(root: string, generation: Generation): string[] {
  return staleOutputs(root, generation).map(output => output.path);
}

/** Writes every output that differs from disk and returns their paths. */
export function writeOutputs(root: string, generation: Generation): string[] {
  const stale = staleOutputs(root, generation);
  for (const {path, content} of stale) writeAtomic(join(root, path), content);
  return stale.map(output => output.path);
}
