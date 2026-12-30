// Findings: everything the checks have to say about the catalog. The `code`
// is part of the tool's interface and never changes meaning.
import {compareText} from './ids.ts';

export type Severity = 'error' | 'warning';

export type Code =
  | 'manifest_unreadable'
  | 'manifest_invalid'
  | 'config_unreadable'
  | 'config_invalid'
  | 'mirror_missing_directory'
  | 'mirror_missing_hooks_file'
  | 'hooks_file_invalid'
  | 'hooks_file_unreadable'
  | 'lock_missing'
  | 'lock_unreadable'
  | 'lock_invalid'
  | 'lock_stale'
  | 'lock_commit_missing'
  | 'lock_branch_missing'
  | 'orphan_mirror_directory'
  | 'empty_directory'
  | 'file_missing'
  | 'file_checksum_mismatch'
  | 'unexpected_mirrored_file'
  | 'license_file_missing'
  | 'license_unidentified'
  | 'license_strong_copyleft'
  | 'license_weak_copyleft'
  | 'license_github_disagrees'
  | 'duplicate_hook_id'
  | 'adaptation_unknown_hook'
  | 'drop_conflicts'
  | 'pin_without_environment'
  | 'hook_unpinned_dependency'
  | 'dependency_not_pinned'
  | 'repo_dependent_language'
  | 'exports_no_hooks'
  | 'generated_out_of_date'
  | 'placeholder_configured'
  | 'profile_invalid'
  | 'synced_long_ago'
  | 'ref_not_found_upstream'
  | 'tool_unavailable'
  | 'network_unavailable'
  | 'operation_failed';

/** The subject of findings about the catalog as a whole. */
export const CATALOG = 'catalog';

export interface Finding {
  severity: Severity;
  code: Code;
  /** `catalog`, a mirror slug, or a path relative to the root. */
  subject: string;
  message: string;
  /** The command or edit that resolves the finding. */
  hint?: string;
}

function finding(severity: Severity, code: Code, subject: string, message: string, hint?: string): Finding {
  return {severity, code, subject, message, ...(hint === undefined ? {} : {hint})};
}

export function errorFinding(code: Code, subject: string, message: string, hint?: string): Finding {
  return finding('error', code, subject, message, hint);
}

export function warningFinding(code: Code, subject: string, message: string, hint?: string): Finding {
  return finding('warning', code, subject, message, hint);
}

/** The one-line, greppable form: `error: <subject>: <message>`. */
export function findingLine(found: Finding): string {
  return `${found.severity}: ${found.subject}: ${found.message}`;
}

/** Errors first, then by subject and message, so output is stable. */
export function sortFindings(findings: Finding[]): Finding[] {
  return findings.sort(
    (a, b) =>
      compareText(a.severity, b.severity) || compareText(a.subject, b.subject) || compareText(a.message, b.message),
  );
}

export function errorsOf(findings: Finding[]): Finding[] {
  return findings.filter(found => found.severity === 'error');
}

export function warningsOf(findings: Finding[]): Finding[] {
  return findings.filter(found => found.severity === 'warning');
}
