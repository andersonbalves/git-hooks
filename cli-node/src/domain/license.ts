// License detection and the catalog's license policy. Detection is a set of
// conservative heuristics: when nothing matches it says `NOASSERTION` and a
// human sets `license` in the manifest.
import {compareText} from './ids.ts';

/** What detection reports when it cannot name a license. */
export const NOASSERTION = 'NOASSERTION';

/** Whether a mirrored file counts as a license file (notices do not). */
export function isLicenseFile(name: string): boolean {
  return /^(?:LICENSE|LICENCE|COPYING|COPYRIGHT)[^/]*$/i.test(name);
}

/** Whether `sync` copies a top-level file out of an upstream archive. */
export function isWhitelisted(name: string, extra: string[]): boolean {
  return (
    /^(?:\.pre-commit-hooks\.yaml|(?:LICENSE|LICENCE|NOTICE|COPYING|COPYRIGHT)[^/]*)$/i.test(name) ||
    extra.includes(name)
  );
}

/** Titles with their SPDX id, and whether the version next to them joins it. */
const TITLES: [RegExp, string, boolean][] = [
  [/GNU\s+AFFERO\s+GENERAL\s+PUBLIC\s+LICENSE/i, 'AGPL', true],
  [/GNU\s+LESSER\s+GENERAL\s+PUBLIC\s+LICENSE/i, 'LGPL', true],
  [/GNU\s+(?:GENERAL|LIBRARY)\s+PUBLIC\s+LICENSE/i, 'GPL', true],
  [/Apache\s+License\s*,?\s*(?:Version\s+)?2\.0/i, 'Apache-2.0', false],
  [/MIT\s+License/i, 'MIT', false],
  [/Mozilla\s+Public\s+License/i, 'MPL-2.0', false],
  [/(?:BSD\s+\d-Clause|\d-Clause\s+BSD)/i, 'BSD', false],
  [/ISC\s+License/i, 'ISC', false],
  [/\bUnlicense\b/i, 'Unlicense', false],
];

const NOTICES: [RegExp, string][] = [
  [
    /Permission\s+is\s+hereby\s+granted,\s+free\s+of\s+charge,\s+to\s+any\s+person\s+obtaining\s+a\s+copy\s+of\s+this\s+software\s+and\s+associated\s+documentation/,
    'MIT',
  ],
  [/Permission\s+to\s+use,\s+copy,\s+modify,\s+and(?:\/or)?\s+distribute\s+this\s+software/i, 'ISC'],
];

/**
 * Best-effort SPDX id for one license text. A text often quotes other licenses
 * by name, so among the titles present the one that appears first wins.
 */
export function detectLicense(text: string): string | undefined {
  let first: {match: RegExpExecArray; spdx: string; versioned: boolean} | undefined;
  for (const [pattern, spdx, versioned] of TITLES) {
    const match = pattern.exec(text);
    if (match && (!first || match.index < first.match.index)) first = {match, spdx, versioned};
  }
  if (first) {
    if (first.spdx === 'BSD') return `BSD-${/\d/.exec(first.match[0])?.[0] ?? '3'}-Clause`;
    const near = text.slice(first.match.index, first.match.index + 400);
    const version = first.versioned ? /Version\s+(\d+(?:\.\d+)?)/i.exec(near) : null;
    return version ? `${first.spdx}-${version[1]}` : first.spdx;
  }
  const notice = NOTICES.find(([pattern]) => pattern.test(text));
  if (notice) return notice[1];
  if (/Redistribution\s+and\s+use\s+in\s+source\s+and\s+binary\s+forms/i.test(text)) {
    return `BSD-${/Neither\s+the\s+name/i.test(text) ? 3 : 2}-Clause`;
  }
  if (text.includes('www.apache.org/licenses/LICENSE-2.0')) return 'Apache-2.0';
  return /CC0|Creative\s+Commons\s+Zero/i.test(text) ? 'CC0-1.0' : undefined;
}

/** Every distinct detection over the license files in name order. */
export function detectLicenseIn(files: Iterable<[string, string]>): string {
  const found = [...files]
    .filter(([name]) => isLicenseFile(name))
    .sort(([a], [b]) => compareText(a, b))
    .flatMap(([, text]) => detectLicense(text) ?? []);
  return [...new Set(found)].join(' OR ') || NOASSERTION;
}

/** Weak copyleft is mirrored with a warning; strong copyleft never is. */
export type LicensePolicy = 'permissive' | 'weak_copyleft' | 'strong_copyleft';

export function licensePolicy(license: string): LicensePolicy {
  if (/(?:^|[^A-Za-z])(?:AGPL|LGPL|GPL|SSPL|EUPL)/i.test(license)) return 'strong_copyleft';
  if (/(?:^|[^A-Za-z])(?:MPL|EPL|CDDL)(?:[^A-Za-z]|$)/i.test(license)) return 'weak_copyleft';
  return 'permissive';
}
