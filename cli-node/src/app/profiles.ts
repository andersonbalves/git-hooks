// `profiles.yaml`: recommended hook selections. Only their references to the
// catalog are checked here; prek validates the `builtin` ids.
import {join} from 'node:path';
import {errorFinding, type Finding} from '../domain/finding.ts';
import {messageOf} from '../domain/ids.ts';
import {readIfExists} from '../infra/fs.ts';
import {parseYaml, type YamlNode} from '../infra/yaml/parse.ts';

export const PROFILES_FILE = 'profiles.yaml';
const LEVELS = ['light', 'default', 'strict'];

interface HookUse {
  id: string;
  alias?: string;
}

interface Level {
  /** `<profile>.<level>`, for messages. */
  name: string;
  builtin: HookUse[];
  catalog: HookUse[];
}

function parseProfiles(text: string): Level[] {
  return parseYaml(text, root => {
    const profiles = root.fields(['profiles']).get('profiles') ?? root.fail('missing field `profiles`');
    return [...profiles.entries()].flatMap(([profile, node]) => {
      const fields = node.fields(['detect', 'ask', ...LEVELS]);
      const field = (key: string) => fields.get(key) ?? node.fail(`missing field \`${key}\``);
      for (const key of ['detect', 'ask']) for (const item of field(key).list()) item.text();
      return LEVELS.map(label => {
        const level = field(label).fields(['builtin', 'catalog']);
        const uses = (key: string) => level.get(key)?.list().map(hookUse) ?? [];
        return {name: `${profile}.${label}`, builtin: uses('builtin'), catalog: uses('catalog')};
      });
    });
  });
}

/** A consumer hook entry; its other keys are prek's business. */
function hookUse(node: YamlNode): HookUse {
  const entries = node.entries();
  const id = entries.get('id') ?? node.fail('missing field `id`');
  return {id: id.text(), alias: entries.get('alias')?.optionalText()};
}

/**
 * Problems in `profiles.yaml`, given the hook ids the catalog exports. A
 * repository without the file has none.
 */
export function profileFindings(root: string, exported: Set<string>): Finding[] {
  let levels: Level[];
  try {
    const text = readIfExists(join(root, PROFILES_FILE));
    if (text === undefined) return [];
    levels = parseProfiles(text);
  } catch (error) {
    return [errorFinding('profile_invalid', PROFILES_FILE, messageOf(error))];
  }

  const findings: Finding[] = [];
  for (const {name, builtin, catalog} of levels) {
    for (const {id} of catalog) {
      if (exported.has(id)) continue;
      findings.push(
        errorFinding(
          'profile_invalid',
          PROFILES_FILE,
          `${name}: the catalog exports no hook \`${id}\``,
          'replace or remove the hook in profiles.yaml',
        ),
      );
    }
    const seen = new Set<string>();
    for (const {id, alias} of [...builtin, ...catalog]) {
      const key = alias ?? id;
      if (seen.has(key)) {
        findings.push(errorFinding('profile_invalid', PROFILES_FILE, `${name}: \`${key}\` is listed twice`));
      }
      seen.add(key);
    }
  }
  return findings;
}
