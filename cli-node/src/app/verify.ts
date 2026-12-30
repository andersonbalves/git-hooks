// `verify`: everything that must be true for the catalog to be trusted.
// Offline and fast, it reads only the working tree: is what is on disk exactly
// what the manifest, the locks and the rules say it should be?
import {readFileSync} from 'node:fs';
import {join} from 'node:path';
import type {Catalog} from '../domain/catalog.ts';
import {errorFinding, errorsOf, type Finding, sortFindings} from '../domain/finding.ts';
import {messageOf} from '../domain/ids.ts';
import {exportCatalog, licenseFindings} from '../domain/policy.ts';
import {isMissing, sha256} from '../infra/fs.ts';
import {generate, stalePaths} from './build.ts';
import {licenseTexts, loadCatalog, unmanagedFiles} from './load.ts';
import {checkRecommendations, recommendationsText} from './recommendations.ts';

export interface VerifyOptions {
  /** Warnings fail too. */
  strict?: boolean;
  /** Skip the "generated files are up to date" check. */
  skipGenerated?: boolean;
}

export interface Report {
  /** Sorted: errors first. */
  findings: Finding[];
  mirrors: number;
  hooks: number;
  /** Files whose sha256 was compared against a lock. */
  verifiedFiles: number;
}

export function passes(report: Report, options: VerifyOptions): boolean {
  return (options.strict ? report.findings : errorsOf(report.findings)).length === 0;
}

export function verify(root: string, options: VerifyOptions = {}): Report {
  return verifyCatalog(root, loadCatalog(root), options);
}

/** The checks, over an already loaded catalog. */
export function verifyCatalog(root: string, catalog: Catalog, options: VerifyOptions = {}): Report {
  const findings = [...catalog.findings];
  for (const [slug, name] of unmanagedFiles(root, catalog)) {
    findings.push(
      errorFinding(
        'unexpected_mirrored_file',
        slug,
        `${name} looks like mirrored content but is in no lock`,
        `run \`harness-tui sync ${slug}\`, or list it under \`extra_files\``,
      ),
    );
  }

  let verifiedFiles = 0;
  for (const mirror of catalog.mirrors) {
    const {slug, lock, dir} = mirror;
    if (!lock) continue;
    findings.push(...licenseFindings(mirror));
    const syncHint = `run \`harness-tui sync ${slug}\``;
    for (const [name, digest] of lock.files) {
      let bytes: Uint8Array;
      try {
        bytes = readFileSync(join(root, dir, name));
      } catch (error) {
        findings.push(
          isMissing(error)
            ? errorFinding('file_missing', slug, `${name} is listed in the lock but missing`, syncHint)
            : errorFinding('file_missing', slug, `${name} could not be read: ${messageOf(error)}`),
        );
        continue;
      }
      verifiedFiles++;
      if (sha256(bytes) !== digest) {
        findings.push(
          errorFinding(
            'file_checksum_mismatch',
            slug,
            `${name} differs from the upstream copy recorded in the lock (mirrors are verbatim; use \`pins\`/\`overrides\`, or sync again)`,
            syncHint,
          ),
        );
      }
    }
  }

  const exported = exportCatalog(catalog);
  const hooks = exported.hooks.flat();
  findings.push(
    ...checkRecommendations(recommendationsText(root), catalog, exported).findings,
    ...exported.findings,
  );

  // Generated files are only meaningful once the catalog itself is sound.
  if (!options.skipGenerated && errorsOf(findings).length === 0) {
    const generation = generate(catalog, licenseTexts(root, catalog), recommendationsText(root));
    if (errorsOf(generation.findings).length > 0) findings.push(...generation.findings);
    for (const path of stalePaths(root, generation)) {
      findings.push(
        errorFinding(
          'generated_out_of_date',
          path,
          `${path} is out of date`,
          'run `harness-tui build` and commit the result',
        ),
      );
    }
  }
  return {findings: sortFindings(findings), mirrors: catalog.mirrors.length, hooks: hooks.length, verifiedFiles};
}
