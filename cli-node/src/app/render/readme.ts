// The `README.md` of each mirror directory: what is mirrored, how it was
// adapted, and how to move it to a new version.
import {effectiveLicense, HOOKS_FILE, type Mirror} from '../../domain/catalog.ts';
import {isObject, sortedEntries} from '../../domain/hook.ts';
import {compareText, shortSha} from '../../domain/ids.ts';
import {type PinValue, pinList, upstreamUrl} from '../../domain/manifest.ts';

export function renderReadme(mirror: Mirror): string {
  const {slug, reference, lock, entry} = mirror;
  const upstream = upstreamUrl(entry, slug);
  const out = [
    `# ${slug} (internal mirror)`,
    '',
    `Upstream pre-commit hook definitions mirrored from [\`${upstream}\`](${upstream}).`,
    '',
    '## Upstream Sync Metadata',
    '',
    '| Field | Value |',
    '| :--- | :--- |',
    `| **Upstream Repository** | ${upstream} |`,
    `| **Synced Version / Tag** | \`${reference}\` |`,
    `| **Synced Commit SHA** | \`${lock?.commit === undefined ? 'unknown' : shortSha(lock.commit)}\` |`,
    `| **Last Synced Date** | ${lock?.synced ?? 'unknown'} |`,
    `| **License** | \`${effectiveLicense(mirror) ?? ''}\` (mirrored \`LICENSE*\` files below) |`,
    '',
    '## Quick Update Links',
    '',
    `- **Releases / Tags:** ${upstream}/tags`,
  ];
  if (lock?.branch) out.push(`- **Diff since last sync:** ${upstream}/compare/${reference}...${lock.branch}`);
  out.push(
    `- **Upstream \`${HOOKS_FILE}\` history:** ${upstream}/commits?path=${HOOKS_FILE}`,
    '',
    '## Synced Files & Local Modifications',
    '',
    `- \`${HOOKS_FILE}\` — verbatim copy from upstream \`${reference}\` (checksum recorded in \`sync.lock.yaml\`).`,
  );
  for (const name of [...(lock?.files.keys() ?? [])].sort(compareText)) {
    if (name !== HOOKS_FILE) out.push(`- \`${name}\` — verbatim copy from upstream \`${reference}\`.`);
  }
  out.push(
    '- `sync.lock.yaml` — the commit, checksums and license that `harness-tui sync` recorded; do not edit by hand.',
    '- `README.md` — generated from `config/mirrors.yaml` and `sync.lock.yaml` by `harness-tui build`; do not edit by hand.',
    '',
  );

  const {pins, disabledHooks, drop, overrides} = entry;
  if (pins.size > 0) {
    out.push('### Pins', '', ...[...pins].map(([hook, pin]) => `- \`${hook}\`: ${requirements(pin)}`));
    out.push(
      '',
      'Injected as `additional_dependencies` when consolidating the root manifest, because the upstream repository installs its own tool through its own package, which is not mirrored here.',
      '',
    );
  }
  if (disabledHooks.length > 0) {
    out.push('### Disabled hooks', '', ...disabledHooks.map(hook => `- \`${hook}\``), '');
  }
  if (drop.length > 0) {
    out.push('### Dropped hooks', '', ...drop.map(({id, reason}) => `- \`${id}\` — ${reason ?? 'no reason given'}`), '');
  }
  if (overrides.size > 0) {
    out.push('### Overrides', '');
    for (const [hook, value] of overrides) {
      if (!isObject(value)) continue;
      const keys = sortedEntries(value).map(([key]) => `\`${key}\``);
      out.push(`- \`${hook}\`: ${keys.join(', ')}`);
    }
    out.push('');
  }
  if (pins.size + disabledHooks.length + drop.length + overrides.size === 0) {
    out.push('None: the exported manifest is the verbatim upstream definition.', '');
  }
  out.push(
    '## How to Update',
    '',
    `1. Open the **Diff since last sync** link above and inspect changes to \`${HOOKS_FILE}\` (and license files).`,
    `2. Run \`harness-tui update ${slug}\` to move to a newer version (it moves \`ref\` and the pins in \`config/mirrors.yaml\`, syncs and rebuilds).`,
    '3. Review the **Pins** above against the upstream change (tool versions may need a bump).',
    '4. Run `harness-tui build`.',
  );
  return `${out.join('\n')}\n`;
}

/** Pin requirements as inline code, or `(none)` for an empty list. */
function requirements(pin: PinValue): string {
  return (
    pinList(pin)
      .map(item => `\`${item}\``)
      .join(', ') || '(none)'
  );
}
