// Child processes: no prompts, and output that does not depend on the locale.
import {execFile} from 'node:child_process';
import {accessSync, constants, statSync} from 'node:fs';
import {delimiter, join} from 'node:path';

export interface Output {
  ok: boolean;
  stdout: string;
  stderr: string;
}

/** Runs a program; fails only when it cannot be started. */
export function run(dir: string, program: string, args: string[]): Promise<Output> {
  return new Promise((resolve, reject) => {
    const env = {...process.env, GIT_TERMINAL_PROMPT: '0', LC_ALL: 'C'};
    const child = execFile(program, args, {cwd: dir, env, maxBuffer: Number.POSITIVE_INFINITY}, (error, stdout, stderr) => {
      if (typeof error?.code === 'string') reject(error.code === 'ENOENT' ? new Error(`could not run \`${program}\`: is it on PATH?`) : error);
      else resolve({ok: !error, stdout, stderr});
    });
    child.stdin?.end();
  });
}

/** Runs Git and returns what it printed; its own message is the error. */
export async function git(dir: string, ...args: string[]): Promise<string> {
  const {ok, stdout, stderr} = await run(dir, 'git', args);
  if (!ok) throw new Error(`git ${args[0]} failed: ${stderr.trim() || 'no message'}`);
  return stdout;
}

function isExecutable(path: string): boolean {
  try {
    accessSync(path, constants.X_OK);
    return statSync(path).isFile();
  } catch {
    return false;
  }
}

/** Whether a command exists: on `PATH`, or relative to `dir` when it is a path. */
export function commandExists(command: string, dir: string): boolean {
  const windows = process.platform === 'win32';
  const names = windows ? ['', ...(process.env.PATHEXT ?? '.EXE;.CMD;.BAT').split(';')].map(ext => command + ext) : [command];
  const folders = /[/\\]/.test(command) ? [dir] : (process.env.PATH ?? '').split(delimiter).filter(Boolean);
  return folders.some(folder => names.some(name => isExecutable(join(folder, name))));
}
