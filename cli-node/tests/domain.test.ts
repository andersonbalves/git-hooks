import {describe, expect, test} from 'vitest';
import {assemble, effectiveLicense, hooksFileOf, type LoadedLock, selectMirrors} from '../src/domain/catalog.ts';
import {classify, evaluate} from '../src/domain/check.ts';
import {placeholderFindings} from '../src/domain/config.ts';
import {errorFinding, type Finding, findingLine, sortFindings, warningFinding} from '../src/domain/finding.ts';
import {
  alwaysRuns,
  argsOf,
  dependenciesOf,
  languageOf,
  nameOf,
  passesFilenames,
  stagesOf,
  stringOf,
  toHook,
} from '../src/domain/hook.ts';
import {matchesSelector, ownerOf, parseCategory, parseSha, parseSlug, repoOf, shortSha} from '../src/domain/ids.ts';
import {detectLicense, detectLicenseIn, isLicenseFile, isWhitelisted, licensePolicy} from '../src/domain/license.ts';
import {lockLicenseFiles} from '../src/domain/lock.ts';
import {
  archiveUrl,
  effectiveMirror,
  effectiveRef,
  encodeSegment,
  ManifestError,
  pinList,
  relativeDir,
} from '../src/domain/manifest.ts';
import {proposePinBumps} from '../src/domain/pins.ts';
import {exportCatalog, isPinned, licenseFindings} from '../src/domain/policy.ts';
import {
  type CatalogCommit,
  calVerText,
  commitSubject,
  isWorkBranch,
  mergeCommitSubject,
  nextCalVer,
  parseCalVer,
  parseCommitSubject,
  parseMergeCommitSubject,
  prependChangelog,
  renderPrBody,
  workBranchName,
} from '../src/domain/release.ts';
import {mayBreak, newerTags, newestStableTag, splitVersion, versionText} from '../src/domain/version.ts';
import {parseConfig, parseHooks, parseLock, parseManifest} from '../src/infra/yaml/parse.ts';
import {CONFIG} from './support.ts';

const SHA = '9026c9127e153371d7a78dfcb0c45ae2046a3d10';
const COMMIT_REF = 'f10ac2774dac100dfdbf014647487520a8ffe08d';

const codes = (findings: Finding[]) => findings.map(finding => finding.code).sort();
const loaded = (rel: string, text: string) => ({rel, text, hooks: parseHooks(text)});
const lock = (slug: string, reference: string): LoadedLock => ({
  slug,
  lock: {reference, commit: SHA, branch: 'main', license: 'MIT', files: new Map([['LICENSE', 'abc']])},
});

describe('ids', () => {
  test('a slug keeps the case of GitHub names', () => {
    expect(ownerOf(parseSlug('astral-sh/ruff-pre-commit'))).toBe('astral-sh');
    expect(repoOf(parseSlug('Yelp/detect-secrets'))).toBe('detect-secrets');
  });

  test.each(['no-slash', '../evil', 'org/../evil', 'org/..', 'org/.', '/repo', 'org/', 'a/b/c', 'org/re po', ''])(
    'slug %j could escape its directory',
    bad => expect(() => parseSlug(bad)).toThrow(),
  );

  test('a category is a lowercase directory name', () => {
    expect(parseCategory('notebooks')).toBe('notebooks');
    for (const bad of ['Python', '2python', 'py thon', '', 'python/x', '-python']) {
      expect(() => parseCategory(bad), bad).toThrow();
    }
  });

  test('a sha is normalized to lowercase', () => {
    const sha = parseSha('3E8A8703264A0000000000000000000000000000');
    expect(shortSha(sha)).toBe('3e8a8703264a');
    expect(() => parseSha('3e8a8703')).toThrow();
  });

  test('a selector matches the slug or the repository name', () => {
    const slug = 'astral-sh/ruff-pre-commit';
    expect(matchesSelector(slug, slug)).toBe(true);
    expect(matchesSelector(slug, 'ruff-pre-commit')).toBe(true);
    expect(matchesSelector(slug, 'astral-sh')).toBe(false);
  });
});

describe('versions', () => {
  test('only semver-breaking moves are flagged', () => {
    expect(mayBreak('v1.9.0', 'v2.0.0')).toBe(true);
    expect(mayBreak('v0.24.2', 'v0.25.0')).toBe(true);
    expect(mayBreak('v2.6.9', 'v2.7.0')).toBe(false);
    expect(mayBreak('0.22.2', '0.22.3')).toBe(false);
    expect(mayBreak('main', 'main')).toBe(false);
  });

  test('a version is found after any prefix', () => {
    expect(splitVersion('v0.17.6')?.prefix).toBe('v');
    expect(splitVersion('1.10.0')?.prefix).toBe('');
    expect(splitVersion('cli-v1.7.0')?.prefix).toBe('cli-v');
    expect(versionText('v3.14.1-1')).toBe('3.14.1-1');
    expect(versionText('v4.0.0-alpha.8')).toBe('4.0.0-alpha.8');
    expect(splitVersion('latest')).toBeUndefined();
    expect(splitVersion('v1.0')).toBeUndefined();
  });

  test('newer tags stay in the family and prefer stable', () => {
    const all = ['v0.17.6', 'v0.17.10', 'v0.18.0', 'v0.9.0', 'cli-v9.0.0', 'v1.0.0-rc.1', 'v0.18.1'];
    expect(newerTags('v0.17.6', all)).toEqual(['v0.17.10', 'v0.18.0', 'v0.18.1']);
    expect(newerTags('v0.18.1', all)).toEqual([]);
    expect(newerTags('main', all)).toEqual([]);
    expect(newerTags(COMMIT_REF, all)).toEqual([]);
  });

  test('pre-releases are only proposed to pre-releases', () => {
    const all = ['v3.5.0', 'v4.0.0-alpha.8', 'v4.0.0-beta.1', 'v4.0.0', 'v5.0.0-rc.1'];
    expect(newerTags('v3.5.0', all)).toEqual(['v4.0.0']);
    expect(newerTags('v4.0.0-alpha.8', all)).toEqual(['v4.0.0-beta.1', 'v4.0.0', 'v5.0.0-rc.1']);
  });

  test('a dash suffix is a re-release, not a newer version', () => {
    // mirrors-prettier publishes `v4.0.0-alpha.3-1` as a rebuilt alpha.3.
    const all = ['v4.0.0-alpha.3', 'v4.0.0-alpha.3-1', 'v4.0.0-alpha.8', 'v4.0.0-alpha.10'];
    expect(newerTags('v4.0.0-alpha.8', all)).toEqual(['v4.0.0-alpha.10']);
    expect(newerTags('v4.0.0-alpha.3', all)).toEqual(all.slice(1));
    expect(newestStableTag(all)).toBeUndefined();
    expect(newestStableTag(['1.0.0', '1.0.0-1', '1.0.1'])).toBe('1.0.1');
  });
});

describe('check', () => {
  const update = (target: string, commit: string | null = null) => ({
    decision: 'update_available',
    target,
    commit,
    date: null,
  });

  test('tags are compared within their family', () => {
    const tags = ['v0.17.6', 'v0.18.0', 'cli-v9.0.0'];
    expect(evaluate('v0.17.6', {tags})).toEqual(update('v0.18.0'));
    expect(evaluate('v0.18.0', {tags})).toEqual({decision: 'up_to_date'});
  });

  test('branches compare the head with the locked commit', () => {
    const tags = ['v1.0.0'];
    expect(evaluate('main', {tags, head: 'abc', lockedCommit: 'abc'})).toEqual({decision: 'up_to_date'});
    expect(evaluate('main', {tags, head: 'def', lockedCommit: 'abc'})).toEqual(update('main', 'def'));
    expect(evaluate('main', {tags}).decision).toBe('unreachable');
  });

  test('commits hear about the newest stable release', () => {
    expect(evaluate(COMMIT_REF, {tags: ['v1.0.0', 'v1.2.0', 'v2.0.0-rc.1', 'x-9']})).toEqual(update('v1.2.0'));
    expect(evaluate(COMMIT_REF, {tags: ['latest']})).toEqual({decision: 'up_to_date'});
  });

  test('the tag list decides what a ref is', () => {
    expect(classify('v1.0.0', ['v1.0.0'])).toBe('tag');
    expect(classify('v1.0.0', [])).toBe('branch');
    expect(classify(COMMIT_REF, [])).toBe('commit');
  });
});

describe('findings', () => {
  test('errors sort before warnings, then by subject', () => {
    const findings = sortFindings([
      warningFinding('synced_long_ago', 'b/b', 'old'),
      errorFinding('lock_stale', 'c/c', 'stale', 'run sync'),
      errorFinding('lock_missing', 'a/a', 'gone'),
    ]);
    expect(findings.map(findingLine)).toEqual(['error: a/a: gone', 'error: c/c: stale', 'warning: b/b: old']);
    expect(findings.map(finding => 'hint' in finding)).toEqual([false, true, false]);
  });
});

describe('hooks', () => {
  const hook = (fields: Record<string, never> | object) => toHook(new Map(Object.entries({id: 'x', ...fields})));

  test('accessors apply the defaults of pre-commit', () => {
    const plain = hook({stages: ['pre-commit', 'pre-push']});
    expect([languageOf(plain), nameOf(plain), passesFilenames(plain), alwaysRuns(plain)]).toEqual([
      'system',
      'x',
      true,
      false,
    ]);
    expect(stagesOf(plain)).toEqual(['pre-commit', 'pre-push']);
    expect(dependenciesOf(plain)).toEqual([]);
    expect(stringOf(3.12)).toBe('3.12');
  });

  test('a hook without a text id is rejected', () => {
    expect(() => toHook(new Map())).toThrow('string `id`');
    expect(() => toHook(new Map([['id', ['a', 'b']]]))).toThrow();
  });
});

describe('licenses', () => {
  test.each([
    ['MIT License\n\nCopyright (c) x', 'MIT'],
    ['Apache License\nVersion 2.0', 'Apache-2.0'],
    ['Apache License, Version 2.0', 'Apache-2.0'],
    ['GNU GENERAL PUBLIC LICENSE\nVersion 3', 'GPL-3'],
    ['GNU AFFERO GENERAL PUBLIC LICENSE\nVersion 3', 'AGPL-3'],
    ['GNU LESSER GENERAL PUBLIC LICENSE\nVersion 2.1', 'LGPL-2.1'],
    ['Mozilla Public License, version 2.0', 'MPL-2.0'],
    ['The 3-Clause BSD', 'BSD-3-Clause'],
    ['ISC License', 'ISC'],
    ['Apache License\nVersion 2.0\n\nIncludes software under\nthe GNU Lesser General Public License.', 'Apache-2.0'],
    ['Mozilla Public License, version 2.0\n\nor the GNU General Public License, Version 2.0', 'MPL-2.0'],
    [
      'Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation',
      'MIT',
    ],
    ['Permission to use, copy, modify, and/or distribute this software for any purpose', 'ISC'],
    ['Redistribution and use in source and binary forms ... Neither the name of the copyright holder', 'BSD-3-Clause'],
    ['Redistribution and use in source and binary forms ...', 'BSD-2-Clause'],
    ['See www.apache.org/licenses/LICENSE-2.0', 'Apache-2.0'],
    ['CC0 1.0 Universal', 'CC0-1.0'],
    ['All rights reserved.', undefined],
  ])('%j', (text, expected) => expect(detectLicense(text)).toBe(expected));

  test('several license files are joined in name order', () => {
    expect(
      detectLicenseIn([
        ['LICENSE-MIT', 'MIT License'],
        ['NOTICE', 'Apache License Version 2.0'],
        ['README.md', 'ISC License'],
        ['LICENSE-APACHE', 'Apache License\nVersion 2.0'],
      ]),
    ).toBe('Apache-2.0 OR MIT');
    expect(detectLicenseIn([['LICENSE', 'proprietary']])).toBe('NOASSERTION');
    expect(detectLicenseIn([['README.md', 'MIT License']])).toBe('NOASSERTION');
  });

  test('the policy separates strong from weak copyleft', () => {
    expect(licensePolicy('Apache-2.0 OR MIT')).toBe('permissive');
    for (const strong of ['GPL-3', 'AGPL-3.0', 'LGPL-2.1']) expect(licensePolicy(strong)).toBe('strong_copyleft');
    for (const weak of ['MPL-2.0', 'EPL-2.0', 'CDDL-1.0']) expect(licensePolicy(weak)).toBe('weak_copyleft');
  });

  test('notices are mirrored but are not licenses', () => {
    for (const name of ['LICENSE', 'LICENSE-APACHE', 'COPYING.md']) expect(isLicenseFile(name)).toBe(true);
    expect(isLicenseFile('NOTICE')).toBe(false);
    expect(isWhitelisted('NOTICE', [])).toBe(true);
    expect(isWhitelisted('setup.py', [])).toBe(false);
    expect(isWhitelisted('setup.py', ['setup.py'])).toBe(true);
    expect(isWhitelisted('docs/LICENSE', [])).toBe(false);
  });
});

describe('config and lock', () => {
  test('unknown configuration keys are ignored and placeholders flagged', () => {
    const config = parseConfig(`${CONFIG}notices_output: N.md\ngithub_api: ""\n`);
    expect(config.noticesOutput).toBe('N.md');
    const placeholder = parseConfig(CONFIG.replace('ACME', '"<Your Company Name>"').replace('acme', '<your-org>'));
    expect(codes(placeholderFindings(placeholder))).toEqual(['placeholder_configured', 'placeholder_configured']);
  });

  test('a lock reads a bare date and may lack its commit', () => {
    const lock = parseLock(`ref: v1.0.0\ncommit: ${SHA}\nsynced: 2026-11-28\nlicense: MIT\nfiles:\n  LICENSE: abc\n`);
    expect(lock.synced).toBe('2026-11-28');
    expect(lockLicenseFiles(lock)).toEqual(['LICENSE']);
    expect(parseLock('ref: main\ncommit: null\nfiles: {}\n').commit).toBeUndefined();
  });

  test('unknown keys and malformed fields of a lock are rejected', () => {
    expect(() => parseLock('ref: main\ncommmit: abc\nfiles: {}\n')).toThrow('commmit');
    expect(() => parseLock('ref: main\ncommit: not-a-sha\nfiles: {}\n')).toThrow();
  });
});

describe('manifest', () => {
  test('a minimal entry follows the defaults', () => {
    const file = parseManifest('mirrors:\n  org/tool:\n    category: python\n');
    expect(effectiveRef(file, 'org/tool')).toBe('main');
    expect(effectiveMirror(file, 'org/tool')).toBe('https://github.com');
    expect(archiveUrl(file, 'org/tool')).toBe('https://github.com/org/tool/archive/main.zip');
  });

  test('ref, mirror and category compose the archive URL', () => {
    const file = parseManifest(`github_mirror_url: https://artifactory.example.com/github/
default_ref: develop
mirrors:
  org/tool:
    category: python
    ref: v1.2.3
  org/other:
    category: rust
    github_mirror_url: https://mirror.example.com
`);
    expect(archiveUrl(file, 'org/tool')).toBe('https://artifactory.example.com/github/org/tool/archive/v1.2.3.zip');
    expect(archiveUrl(file, 'org/other')).toBe('https://mirror.example.com/org/other/archive/develop.zip');
    expect(relativeDir('rust', 'org/other', 'pre_commit_hooks')).toBe('pre_commit_hooks/rust/org/other');
    expect(encodeSegment('release 1.0')).toBe('release%201.0');
    expect(encodeSegment('feat/x')).toBe('feat%2Fx');
  });

  const withEntry = (lines: string) => `mirrors:\n  org/tool:\n    category: python\n${lines}`;

  test('pins read as one requirement or a list', () => {
    const file = parseManifest(withEntry('    pins:\n      a: x==1.0.0\n      b: [y==2.0.0, z==3.0.0]\n'));
    expect([...(file.mirrors.get('org/tool')?.pins ?? [])].map(([, pin]) => pinList(pin))).toEqual([
      ['x==1.0.0'],
      ['y==2.0.0', 'z==3.0.0'],
    ]);
  });

  test('unknown keys and bad values are rejected with a reason', () => {
    expect(() => parseManifest(withEntry('    licence: MIT\n'))).toThrow('licence');
    expect(() => parseManifest('mirrors:\n  org/../../etc:\n    category: python\n')).toThrow();
    expect(() => parseManifest(withEntry('    pins:\n      a: 42\n'))).toThrow();
  });

  test('dropping and pinning the same hook is an error', () => {
    try {
      parseManifest(withEntry('    pins:\n      a: x==1.0.0\n    drop:\n      - id: a\n'));
      expect.unreachable();
    } catch (error) {
      expect(codes((error as ManifestError).findings)).toEqual(['drop_conflicts']);
    }
  });
});

describe('pin bumps', () => {
  test('only the requirements that track the ref move', () => {
    const pins = new Map<string, string | string[]>([
      ['a', 'ruff==0.17.6'],
      ['b', ['black==25.1.0', 'cli:typos-cli:0.17.6']],
      ['c', 'other==1.0.0'],
    ]);
    expect(proposePinBumps(pins, 'v0.17.6', 'v0.18.0').map(bump => bump.to)).toEqual([
      'ruff==0.18.0',
      ['black==25.1.0', 'cli:typos-cli:0.18.0'],
    ]);
  });

  test('refs that are not releases propose nothing', () => {
    const pins = new Map([['a', 'a==1.0.0']]);
    expect(proposePinBumps(pins, 'main', 'abc')).toEqual([]);
    expect(proposePinBumps(pins, 'v1.0', 'v1.1')).toEqual([]);
  });
});

describe('assembling', () => {
  const MANIFEST = 'mirrors:\n  org/tool:\n    category: python\n';
  const TAGGED = `${MANIFEST}    ref: v1.0.0\n`;
  const build = (manifest: string, sources: [string, string][] = [], locks: LoadedLock[] = []) =>
    assemble(
      parseConfig(CONFIG),
      parseManifest(manifest),
      sources.map(([rel, text]) => loaded(`pre_commit_hooks/${rel}`, text)),
      locks,
    );

  test('sources are sorted by path', () => {
    const catalog = build(
      TAGGED,
      [
        ['python/org/tool', '- id: a\n'],
        ['python/originals', '- id: b\n'],
        ['commons/originals', '- id: c\n'],
      ],
      [lock('org/tool', 'v1.0.0')],
    );
    expect(catalog.sources.map(hooksFileOf)).toEqual([
      'pre_commit_hooks/commons/originals/.pre-commit-hooks.yaml',
      'pre_commit_hooks/python/org/tool/.pre-commit-hooks.yaml',
      'pre_commit_hooks/python/originals/.pre-commit-hooks.yaml',
    ]);
    expect(catalog.findings).toEqual([]);
  });

  test('drift between manifest, locks and disk becomes findings', () => {
    expect(codes(build(MANIFEST).findings)).toEqual(['lock_missing', 'mirror_missing_hooks_file']);
    expect(codes(build(MANIFEST, [], [{slug: 'org/tool', error: 'commit: not a sha'}]).findings)).toEqual([
      'lock_invalid',
      'mirror_missing_hooks_file',
    ]);
    const stale = build(`${MANIFEST}    ref: v2.0.0\n`, [['python/org/tool', '- id: a\n']], [lock('org/tool', 'v1.0.0')]);
    expect(codes(stale.findings)).toEqual(['lock_stale']);
    expect(codes(build(MANIFEST, [['rust/org/tool', '- id: a\n']]).findings)).toEqual([
      'lock_missing',
      'manifest_invalid',
    ]);
    expect(codes(build('mirrors: {}', [['python/org/other', '- id: a\n']]).findings)).toEqual([
      'orphan_mirror_directory',
    ]);
  });

  test('odd paths become findings', () => {
    const catalog = build(MANIFEST, [
      ['deep/a/b/c', '- id: a\n'],
      ['python/org/bad dir', '- id: b\n'],
    ]);
    expect(catalog.sources.map(source => source.kind)).toEqual(['unknown', 'unknown']);
    expect(codes(catalog.findings).filter(code => code === 'hooks_file_invalid')).toHaveLength(2);
  });

  test('mirrors select by slug or unique repository name', () => {
    const catalog = build('mirrors:\n  a/ruff:\n    category: python\n  b/ruff:\n    category: rust\n  c/x:\n    category: rust\n');
    expect(selectMirrors(catalog, [])).toHaveLength(3);
    expect(selectMirrors(catalog, ['x'])[0].slug).toBe('c/x');
    expect(() => selectMirrors(catalog, ['c'])).toThrow('is not a mirror');
    expect(() => selectMirrors(catalog, ['ruff'])).toThrow('a/ruff, b/ruff');
  });

  test('the manifest license wins over the detected one', () => {
    const [mirror] = build(`${MANIFEST}    license: ISC\n`, [], [lock('org/tool', 'main')]).mirrors;
    expect(effectiveLicense(mirror)).toBe('ISC');
  });
});

describe('policy', () => {
  const PINNED = '- id: check\n  language: python\n  additional_dependencies: [tool==1.0.0]\n';
  const catalogWith = (settings: string, upstream: string, originals?: string) =>
    assemble(
      parseConfig(CONFIG),
      parseManifest(`mirrors:\n  org/tool:\n    category: python\n    ref: v1.0.0\n${settings}`),
      [
        loaded('pre_commit_hooks/python/org/tool', upstream),
        ...(originals === undefined ? [] : [loaded('pre_commit_hooks/python/originals', originals)]),
      ],
      [lock('org/tool', 'v1.0.0')],
    );
  const problems = (...args: Parameters<typeof catalogWith>) => codes(exportCatalog(catalogWith(...args)).findings);

  test('pins replace dependencies and drops remove hooks', () => {
    const {hooks, findings} = exportCatalog(
      catalogWith(
        '    pins:\n      check: [tool==1.0.0, extra==2.0.0]\n    drop:\n      - id: docker\n',
        '- id: check\n  language: python\n  additional_dependencies: [tool]\n- id: docker\n  language: docker\n',
      ),
    );
    expect(findings).toEqual([]);
    expect(hooks[0].map(dependenciesOf)).toEqual([['tool==1.0.0', 'extra==2.0.0']]);
  });

  test('overrides replace any other key', () => {
    const overrides = '    overrides:\n      check:\n        args: [--fix]\n        stages: [pre-commit]\n';
    const [[hook]] = exportCatalog(catalogWith(overrides, `${PINNED}  args: [--check]\n`)).hooks;
    expect([argsOf(hook), stagesOf(hook)]).toEqual([['--fix'], ['pre-commit']]);
  });

  test('a hook with an environment needs a pinned dependency', () => {
    expect(problems('', '- id: check\n  language: python\n')).toEqual(['hook_unpinned_dependency']);
    expect(problems('', PINNED.replace('==1.0.0', ''))).toEqual(['dependency_not_pinned']);
    expect(problems('', `${PINNED}- id: grep\n  language: pygrep\n`)).toEqual([]);
  });

  test('adaptations must name hooks that exist', () => {
    const settings =
      '    pins:\n      ghost: t==1.0.0\n    overrides:\n      phantom:\n        args: [--x]\n    drop:\n      - id: missing\n';
    expect(problems(settings, PINNED)).toEqual(Array(3).fill('adaptation_unknown_hook'));
  });

  test('languages that need the repository cannot be mirrored', () => {
    expect(problems('', PINNED.replace('python', 'script'))).toEqual(['repo_dependent_language']);
  });

  test('pins without an environment and duplicate ids are errors', () => {
    const system = '- id: check\n  language: system\n';
    expect(problems('    pins:\n      check: tool==1.0.0\n', system, system)).toEqual([
      'duplicate_hook_id',
      'pin_without_environment',
    ]);
  });

  test('originals are exempt from the pin rule', () => {
    const {hooks, findings} = exportCatalog(catalogWith('', PINNED, '- id: mine\n  language: python\n'));
    expect(findings).toEqual([]);
    expect(hooks.flat().map(hook => hook.id)).toEqual(['check', 'mine']);
  });

  test('the license policy reads the effective license', () => {
    const [mirror] = catalogWith('    license: GPL-3.0\n', PINNED).mirrors;
    expect(licenseFindings(mirror)).toMatchObject([{code: 'license_strong_copyleft', subject: 'org/tool'}]);
  });

  test('pinned means an exact version in any ecosystem', () => {
    for (const pinned of ['ruff==0.17.6', 'eslint@10.16.0', 'golang.org/x/tools@v0.1.0', 'cli:cargo-deny:0.22.2']) {
      expect(isPinned(pinned), pinned).toBe(true);
    }
    for (const loose of ['pre-commit-hooks', 'black', 'cli:cargo-deny']) expect(isPinned(loose), loose).toBe(false);
  });
});

describe('releases', () => {
  test('CalVer rejects invalid tags', () => {
    expect(calVerText(parseCalVer('v2026.12.02.1'))).toBe('v2026.12.02.1');
    for (const bad of ['2026.12.02.1', 'v2026.12.2.1', 'v2026.12.02.0', 'v2026.12.02.01', 'v2026.02.30.1', 'v1.2.3']) {
      expect(() => parseCalVer(bad), bad).toThrow();
    }
  });

  test('the sequence restarts every day', () => {
    expect(calVerText(nextCalVer('2026-12-02', []))).toBe('v2026.12.02.1');
    const tags = ['v2026.12.01.4', 'v2026.12.02.1', 'v2026.12.02.2', 'unrelated'];
    expect(calVerText(nextCalVer('2026-12-02', tags))).toBe('v2026.12.02.3');
  });

  test('work branches live under feat/', () => {
    expect(workBranchName('2026-12-02')).toBe('feat/20261202');
    expect(['feat/20261202', 'feat/custom', 'feat/', 'main'].map(isWorkBranch)).toEqual([true, true, false, false]);
  });

  test('every commit round-trips through its subject', () => {
    const slug = 'astral-sh/ruff-pre-commit';
    const category = 'commons';
    const commits: CatalogCommit[] = [
      {kind: 'mirror_add', slug, reference: 'v0.18.0'},
      {kind: 'mirror_bump', slug, from: 'v0.17.6', to: 'v0.18.0'},
      {kind: 'mirror_remove', slug},
      {kind: 'mirror_enable', slug, reference: 'v0.18.0'},
      {kind: 'mirror_disable', slug},
      {kind: 'mirror_configure', slug, detail: 'pins'},
      {kind: 'originals_add', category, hook: 'diff-coverage'},
      {kind: 'originals_update', category, target: 'diff-coverage'},
      {kind: 'originals_remove', category, hook: 'diff-coverage'},
      {kind: 'originals_fix', category, summary: 'handle empty diff range'},
      {kind: 'release', version: parseCalVer('v2026.12.02.1')},
    ];
    for (const commit of commits) expect(parseCommitSubject(commitSubject(commit))).toEqual(commit);
  });

  test('merge subjects round-trip', () => {
    const version = parseCalVer('v2026.12.02.2');
    expect(parseMergeCommitSubject(mergeCommitSubject(version, 30))).toEqual({version, number: 30});
    expect(parseMergeCommitSubject('chore(release): v2026.12.02.2')).toBeUndefined();
  });

  test('the changelog puts new releases first and rewrites one in place', () => {
    const first = parseCalVer('v2026.12.02.1');
    const second = parseCalVer('v2026.12.02.2');
    const initial = prependChangelog(undefined, first, ['feat(mirror): remove a/b']);
    expect(initial).toMatch(/^# Changelog\n[^]*## \[v2026\.12\.02\.1\] - 2026-12-02/);
    expect(prependChangelog(initial, first, ['feat(mirror): remove a/b'])).toBe(initial);
    const both = prependChangelog(initial, second, ['feat(mirror): disable c/d']);
    expect(both.indexOf('[v2026.12.02.2]')).toBeLessThan(both.indexOf('[v2026.12.02.1]'));
    const replaced = prependChangelog(both, second, ['feat(mirror): remove c/d']);
    expect(replaced.split('## [v2026.12.02.2]')).toHaveLength(2);
    expect(replaced).not.toContain('(disabled)');
  });

  test('the PR body groups commits and skips release ones', () => {
    const body = renderPrBody('feat/20261202', [
      'feat(mirror): bump astral-sh/ruff-pre-commit from v0.17.6 to v0.18.0',
      'feat(mirror): add gitleaks/gitleaks@v8.30.1',
      'fix(originals): commons - handle empty diff range',
      'feat(cli): polish footer spacing',
      'chore(release): v2026.12.02.1',
    ]);
    for (const text of [
      '4 commits',
      '### Mirrors — Added & Enabled',
      '- **astral-sh/ruff-pre-commit**: `v0.17.6` -> `v0.18.0`',
      '### Originals',
      '### Tooling & Maintenance',
    ]) {
      expect(body).toContain(text);
    }
    expect(body).not.toContain('v2026.12.02.1');
  });
});
