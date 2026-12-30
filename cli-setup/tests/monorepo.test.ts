import {spawnSync} from 'node:child_process';
import {existsSync} from 'node:fs';
import {join} from 'node:path';
import {expect, test} from 'vitest';
import {commandExists} from '../src/infra/process.ts';
import {catalogRepository, cli, git, readIn, repository, writeTree} from './support.ts';

/** A local hook that fails and says where it ran, so that nothing is downloaded. */
const failing = (name: string) => `
[[repos]]
repo = "local"
hooks = [
  { id = "mark-${name}", name = "mark-${name}", language = "system", entry = "sh -c 'exit 1'", always_run = false },
]
`;

test.skipIf(!commandExists('prek', '.'))('prek installs every type, and a commit runs only the hooks of its project', async () => {
  const root = repository({'api/pyproject.toml': '', 'web/package.json': '{}\n'});
  expect((await cli(root, catalogRepository(), 'init', '--yes')).code).toBe(0);
  for (const type of ['pre-commit', 'commit-msg', 'pre-push']) expect(existsSync(join(root, '.git/hooks', type)), type).toBe(true);

  // Keeps the global settings written by the tool, with hooks that need no network.
  for (const dir of ['', 'api/', 'web/']) {
    const settings = readIn(root, `${dir}prek.toml`).split('\n[[repos]]')[0];
    writeTree(root, {[`${dir}prek.toml`]: `${settings}${dir ? failing(dir.slice(0, -1)) : 'repos = []\n'}`});
  }
  git(root, 'add', '-A');
  git(root, 'commit', '-q', '--no-verify', '-m', 'start');
  writeTree(root, {'api/m.py': 'x = 1\n'});
  git(root, 'add', '-A');
  const {status, stdout, stderr} = spawnSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@example.com', 'commit', '-m', 'feat: x'], {cwd: root, encoding: 'utf8'});
  expect(status).not.toBe(0);
  expect(stdout + stderr).toMatch(/mark-api.*Failed/);
  expect(stdout + stderr).not.toMatch(/mark-web.*Failed/);
});
