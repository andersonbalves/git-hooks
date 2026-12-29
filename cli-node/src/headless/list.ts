// The `list` subcommand: every mirror and its sync state.
import {stringify as stringifyToml} from 'smol-toml';
import {type Catalog, effectiveLicense, type Mirror, selectMirrors} from '../domain/catalog.ts';
import {errorsOf} from '../domain/finding.ts';
import {shortSha} from '../domain/ids.ts';
import {upstreamUrl} from '../domain/manifest.ts';
import {type Export, exportCatalog} from '../domain/policy.ts';
import {keyValue} from '../infra/yaml/emit.ts';
import type {Role} from '../theme.ts';
import {stdoutLine, type Ui} from './ui.ts';

export type Format = 'table' | 'json' | 'yaml' | 'toml';

/** One row of `list`, also the JSON/YAML/TOML schema. */
type Row = {
  slug: string;
  category: string;
  ref: string;
  /** Short commit SHA from the lock, when synced. */
  commit: string | null;
  /** The license the catalog exports, when known. */
  license: string | null;
  upstream: string;
  /** Hooks this mirror exports after `drop`. */
  hooks: number;
  synced: string | null;
  status: 'ok' | 'disabled' | 'unsynced' | 'stale lock' | 'no hooks file' | 'error';
};

const STATUS_ROLES: Record<Row['status'], Role> = {
  ok: 'success',
  disabled: 'muted',
  unsynced: 'pending',
  'stale lock': 'error',
  'no hooks file': 'error',
  error: 'error',
};

export function list(ui: Ui, catalog: Catalog, selectors: string[], format: Format): void {
  const exported = exportCatalog(catalog);
  const rows = selectMirrors(catalog, selectors).map(mirror => rowOf(catalog, exported, mirror));
  switch (format) {
    case 'table':
      return stdoutLine(table(ui, rows));
    case 'json':
      return stdoutLine(JSON.stringify(rows, null, 2));
    case 'yaml':
      return stdoutLine(rows.length === 0 ? '[]' : rows.map(yamlItem).join('\n'));
    case 'toml': {
      const present = rows.map(row => Object.fromEntries(Object.entries(row).filter(([, value]) => value !== null)));
      return stdoutLine(stringifyToml({mirrors: present}));
    }
  }
}

export function rowOf(catalog: Catalog, exported: Export, mirror: Mirror): Row {
  const {slug, entry, reference, lock, source} = mirror;
  return {
    slug,
    category: entry.category,
    ref: reference,
    commit: lock?.commit === undefined ? null : shortSha(lock.commit),
    license: effectiveLicense(mirror) ?? null,
    upstream: upstreamUrl(entry, slug),
    hooks: source ? exported.hooks[catalog.sources.indexOf(source)].length : 0,
    synced: lock?.synced ?? null,
    status: statusOf(catalog, mirror),
  };
}

function statusOf(catalog: Catalog, {slug, entry, reference, lock, source}: Mirror): Row['status'] {
  if (!entry.enabled) return 'disabled';
  if (!source) return 'no hooks file';
  if (!lock) return 'unsynced';
  if (lock.reference !== reference) return 'stale lock';
  return errorsOf(catalog.findings).some(finding => finding.subject === slug) ? 'error' : 'ok';
}

function yamlItem(row: Row): string {
  const lines = Object.entries(row).flatMap(([key, value]) =>
    // Quoted, because a bare date or number is not text to every YAML reader.
    typeof value === 'string' && /^\d[\d.-]*$/.test(value) ? `${key}: "${value}"` : keyValue(key, value),
  );
  return lines.map((line, index) => `${index === 0 ? '- ' : '  '}${line}`).join('\n');
}

function table(ui: Ui, rows: Row[]): string {
  const header = ['slug', 'category', 'ref', 'commit', 'license', 'hooks', 'status'];
  const cells = rows.map(row => [
    row.slug,
    row.category,
    row.ref,
    row.commit ?? '-',
    row.license ?? '-',
    String(row.hooks),
    row.status,
  ]);
  const widths = header.map((title, column) => Math.max(title.length, ...cells.map(row => row[column].length)));
  const line = (row: string[], paint = (text: string) => text) => {
    const padded = row.map((cell, column) => cell.padEnd(widths[column]));
    return `| ${[...padded.slice(0, -1), paint(padded[padded.length - 1])].join(' | ')} |`;
  };
  return [
    line(header),
    `|${widths.map(width => '-'.repeat(width + 2)).join('|')}|`,
    ...cells.map((row, index) => line(row, text => ui.paint(STATUS_ROLES[rows[index].status], text))),
  ].join('\n');
}
