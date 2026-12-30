// Child processes. Every spawn disables terminal prompts and normalizes the
// locale, so output never depends on the user's language and never blocks.
import {execFile} from 'node:child_process';
import {CATALOG, errorFinding, type Finding} from '../domain/finding.ts';

/** What a finished child process had to say. */
export class Output {
  readonly ok: boolean;
  readonly stdout: string;
  readonly stderr: string;

  constructor(ok: boolean, stdout: string, stderr: string) {
    this.ok = ok;
    this.stdout = stdout;
    this.stderr = stderr;
  }

  /** Everything the process said: Git hooks print every check they ran. */
  details(): string {
    return [this.stderr.trim(), this.stdout.trim()].filter(text => text !== '').join('\n') || this.problem();
  }

  /** The first problem line, for error messages. */
  problem(): string {
    const line = `${this.stderr}\n${this.stdout}`.split('\n').find(line => line.trim() !== '');
    return line?.trim() ?? `exited with ${this.ok ? '0' : 'non-zero'}`;
  }
}

/** Runs `program args...` in `dir`. Fails only when it cannot be spawned. */
export function run(dir: string | undefined, program: string, args: string[]): Promise<Output> {
  return new Promise((resolve, reject) => {
    const env = {...process.env, GIT_TERMINAL_PROMPT: '0', GH_PROMPT_DISABLED: '1', LC_ALL: 'C'};
    const child = execFile(program, args, {cwd: dir, env, maxBuffer: Number.POSITIVE_INFINITY}, (error, stdout, stderr) => {
      if (error?.code === 'ENOENT') reject(new Error(`could not run \`${program}\`: is it on PATH?`));
      else if (typeof error?.code === 'string') reject(error);
      else resolve(new Output(!error, stdout, stderr));
    });
    child.stdin?.end();
  });
}

/** Whether `program` can be spawned at all. */
export async function available(program: string): Promise<boolean> {
  return run(undefined, program, ['--version']).then(
    () => true,
    () => false,
  );
}

/** A finding for when a required tool is missing. */
export function missingTool(name: string, hint: string): Finding {
  return errorFinding('tool_unavailable', CATALOG, `\`${name}\` is not on PATH`, hint);
}
