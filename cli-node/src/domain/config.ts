// `config/catalog.yaml`: the repository's identity and where its generated files go.
// Shared with the legacy Python tool, so unknown keys are ignored.
import {type Finding, warningFinding} from './finding.ts';

export interface CatalogConfig {
  owner: string;
  /** Git URL consumers put under `repo:`; used only in generated docs. */
  repositoryUrl: string;
  sourceRoot: string;
  output: string;
  docsOutput: string;
  noticesOutput?: string;
  skillCatalogOutput?: string;
}

/** Texts that mark a value as still being the shipped placeholder. */
const PLACEHOLDERS = ['<', 'Your Company Name', 'example.com', 'your-org', 'ACME'];

export function placeholderFindings(config: CatalogConfig): Finding[] {
  return [
    ['owner', config.owner],
    ['repository_url', config.repositoryUrl],
  ]
    .filter(([, value]) => PLACEHOLDERS.some(mark => value.includes(mark)))
    .map(([key, value]) =>
      warningFinding(
        'placeholder_configured',
        'config/catalog.yaml',
        `\`${key}\` is still the shipped placeholder: ${JSON.stringify(value)}`,
        'edit config/catalog.yaml when the internal GitHub organization is known',
      ),
    );
}
