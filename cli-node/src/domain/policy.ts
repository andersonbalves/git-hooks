// Catalog rules: how a mirror's adaptations turn upstream hooks into the hooks
// this repository exports, and what makes a source invalid.
import {type Catalog, effectiveLicense, findMirror, type Mirror, type Source} from './catalog.ts';
import {CATALOG, errorFinding, type Finding, warningFinding} from './finding.ts';
import {dependenciesOf, type Hook, isObject, languageOf, sortedEntries} from './hook.ts';
import type {HookId} from './ids.ts';
import {licensePolicy} from './license.ts';
import {pinList} from './manifest.ts';

/** Languages that install nothing, so a pin on them is meaningless. */
export const ENVLESS_LANGUAGES = [
  'docker_image',
  'fail',
  'pygrep',
  'script',
  'system',
  'unsupported',
  'unsupported_script',
];

/** Languages that run a file shipped inside the upstream repository. */
export const REPO_DEPENDENT_LANGUAGES = ['docker', 'script', 'unsupported_script'];

/** The catalog as it is exported: adaptations applied, rules checked. */
export interface Export {
  /** Exported hooks per source, parallel to `Catalog.sources`. */
  hooks: Hook[][];
  findings: Finding[];
}

/** `pkg==1.2.3`, `pkg@1.2.3`, `mod@v1.2.3` or the Rust `cli:crate:1.2.3`. */
export function isPinned(dependency: string): boolean {
  return /==|@v?\d|:\d/.test(dependency);
}

/** Applies every mirror's adaptations and runs the catalog rules. */
export function exportCatalog(catalog: Catalog): Export {
  const disabledOriginals = catalog.manifest.disabledHooks;
  const originals = new Set(
    catalog.sources.filter(source => source.kind === 'original').flatMap(source => source.hooks.map(hook => hook.id)),
  );
  const findings = disabledOriginals
    .filter(id => !originals.has(id))
    .map(id =>
      errorFinding(
        'adaptation_unknown_hook',
        CATALOG,
        `\`disabled_hooks\` target \`${id}\` is not in any originals manifest`,
      ),
    );
  const seen = new Map<HookId, string>();

  const exported = catalog.sources.map(source => {
    const mirror = source.slug === undefined ? undefined : findMirror(catalog, source.slug);
    if (mirror && !mirror.entry.enabled) return [];
    const subject = source.slug ?? source.rel;
    const hooks = mirror
      ? adapt(source, mirror, findings)
      : source.hooks.filter(hook => !disabledOriginals.includes(hook.id));

    // Originals are exempt: their runners ship in this very package.
    if (mirror) for (const hook of hooks) findings.push(...mirroredHookFindings(hook, subject));
    if (hooks.length === 0) findings.push(warningFinding('exports_no_hooks', subject, 'exports no hooks'));
    for (const hook of hooks) {
      const first = seen.get(hook.id);
      if (first === undefined) {
        seen.set(hook.id, source.rel);
        continue;
      }
      findings.push(
        errorFinding(
          'duplicate_hook_id',
          subject,
          `duplicate hook id \`${hook.id}\`: ${first} and ${source.rel} (pre-commit keeps only the last one; drop one of them)`,
        ),
      );
    }
    return hooks;
  });
  return {hooks: exported, findings};
}

function mirroredHookFindings(hook: Hook, subject: string): Finding[] {
  const findings: Finding[] = [];
  const language = languageOf(hook);
  if (REPO_DEPENDENT_LANGUAGES.includes(language)) {
    findings.push(
      errorFinding(
        'repo_dependent_language',
        subject,
        `\`${hook.id}\` uses language \`${language}\`, which runs a file from the upstream repository and cannot be mirrored`,
        `add \`${hook.id}\` to \`drop\` in config/mirrors.yaml`,
      ),
    );
  }
  if (ENVLESS_LANGUAGES.includes(language)) return findings;
  const dependencies = dependenciesOf(hook);
  if (dependencies.length === 0) {
    findings.push(
      errorFinding(
        'hook_unpinned_dependency',
        subject,
        `\`${hook.id}\` has no pinned dependency to install its tool`,
        `add \`${hook.id}: <tool>==<version>\` under this mirror's \`pins:\` in config/mirrors.yaml`,
      ),
    );
  }
  for (const dependency of dependencies.filter(dependency => !isPinned(dependency))) {
    findings.push(
      errorFinding('dependency_not_pinned', subject, `\`${hook.id}\` dependency \`${dependency}\` is not pinned`),
    );
  }
  return findings;
}

/** Applies `drop`, `pins` and `overrides` to one mirror's hooks. */
function adapt(source: Source, {slug, entry}: Mirror, findings: Finding[]): Hook[] {
  const present = new Set(source.hooks.map(hook => hook.id));
  const unknownTarget = (label: string, id: HookId) =>
    errorFinding('adaptation_unknown_hook', slug, `\`${label}\` target \`${id}\` is not in the upstream manifest`);

  for (const {id} of entry.drop) {
    if (!present.has(id)) findings.push(unknownTarget('drop', id));
    if (entry.pins.has(id) || entry.overrides.has(id)) {
      findings.push(errorFinding('drop_conflicts', slug, `\`${id}\` is dropped and also pinned/overridden`));
    }
  }
  for (const [label, ids] of [
    ['pins', [...entry.pins.keys()]],
    ['overrides', [...entry.overrides.keys()]],
    ['disabled_hooks', entry.disabledHooks],
  ] as const) {
    for (const id of ids) if (!present.has(id)) findings.push(unknownTarget(label, id));
  }

  return source.hooks
    .filter(hook => !entry.drop.some(drop => drop.id === hook.id) && !entry.disabledHooks.includes(hook.id))
    .map(hook => {
      const fields = new Map(hook.fields);
      const pin = entry.pins.get(hook.id);
      const language = languageOf(hook);
      if (pin !== undefined && ENVLESS_LANGUAGES.includes(language)) {
        findings.push(
          errorFinding(
            'pin_without_environment',
            slug,
            `pin for \`${hook.id}\` but language \`${language}\` installs no environment`,
          ),
        );
      } else if (pin !== undefined) {
        fields.set('additional_dependencies', pinList(pin));
      }
      const overrides = entry.overrides.get(hook.id);
      if (isObject(overrides)) for (const [key, value] of sortedEntries(overrides)) fields.set(key, value);
      return {id: hook.id, fields};
    });
}

/** Findings about a mirror's effective license. */
export function licenseFindings(mirror: Mirror): Finding[] {
  const license = effectiveLicense(mirror);
  if (license === undefined) {
    return [
      errorFinding(
        'license_unidentified',
        mirror.slug,
        'no license known for this mirror',
        `set \`license\` under \`${mirror.slug}\` in config/mirrors.yaml`,
      ),
    ];
  }
  switch (licensePolicy(license)) {
    case 'permissive':
      return [];
    case 'weak_copyleft':
      return [
        warningFinding('license_weak_copyleft', mirror.slug, `license \`${license}\` is weak copyleft, review it`),
      ];
    case 'strong_copyleft':
      return [
        errorFinding(
          'license_strong_copyleft',
          mirror.slug,
          `license \`${license}\` is copyleft; mirrored files must be permissively licensed (author an equivalent hook in originals/ instead)`,
        ),
      ];
  }
}
