// Local Git repository operations, executed via the `git` CLI. Use cases
// depend on `GitOps` so tests can run against a fake.
import {isWorkBranch} from '../domain/release.ts';
import {compareText} from '../domain/ids.ts';
import {textLines} from '../domain/text.ts';
import {type Output, run} from './process.ts';

export interface LogEntry {
  sha: string;
  subject: string;
}

export interface GitOps {
  currentBranch(root: string): Promise<string>;
  isDirty(root: string): Promise<boolean>;
  changedFiles(root: string): Promise<string[]>;
  fileAtHead(root: string, relPath: string): Promise<string | undefined>;
  /** Reuses the current `feat/*` branch, or leaves `main` for `desired`. */
  ensureWorkBranch(root: string, desired: string): Promise<string>;
  /** Stages `paths` (all changes when empty) and commits; returns the SHA. */
  stageAndCommit(root: string, paths: string[], message: string): Promise<string>;
  /** Puts `paths` back as in `HEAD`, deleting untracked files inside them. */
  restorePaths(root: string, paths: string[]): Promise<void>;
  /** Removes `relPath` from the index, leaving the file on disk alone. */
  unstage(root: string, relPath: string): Promise<void>;
  headSha(root: string): Promise<string>;
  aheadCount(root: string, base: string): Promise<number>;
  commitSubjectsSince(root: string, base: string): Promise<string[]>;
  /** How many commits ahead of `main` are not on `origin/<branch>` yet. */
  unpushedCount(root: string, branch: string): Promise<number>;
  isHeadPushed(root: string, branch: string): Promise<boolean>;
  resetLastCommit(root: string): Promise<void>;
  pushBranch(root: string, branch: string): Promise<void>;
  checkoutPrBranch(root: string, branch: string): Promise<void>;
  /** Updates local `main` from origin and returns its SHA. */
  syncMain(root: string): Promise<string>;
  /** The latest first-parent commits of `main`, newest first. */
  recentMainCommits(root: string): Promise<LogEntry[]>;
  tags(root: string): Promise<string[]>;
}

/** Trimmed, non-empty output lines. */
function trimmedLines(text: string): string[] {
  return textLines(text)
    .map(line => line.trim())
    .filter(line => line !== '');
}

export class GitCli implements GitOps {
  async git(root: string, args: string[]): Promise<string> {
    const out = await run(root, 'git', args);
    if (!out.ok) throw new Error(`git ${args.join(' ')}: ${out.details()}`);
    return out.stdout;
  }

  /** For commands whose exit code is the answer. */
  #try(root: string, args: string[]): Promise<Output> {
    return run(root, 'git', args);
  }

  async #refExists(root: string, reference: string): Promise<boolean> {
    return (await this.#try(root, ['rev-parse', '--verify', '--quiet', reference])).ok;
  }

  async #hasOrigin(root: string): Promise<boolean> {
    return (await this.#try(root, ['remote', 'get-url', 'origin'])).ok;
  }

  async #resolveBase(root: string, base: string): Promise<string> {
    return (await this.#refExists(root, `origin/${base}`)) ? `origin/${base}` : base;
  }

  async #count(root: string, range: string): Promise<number> {
    return Number(await this.git(root, ['rev-list', '--count', range]));
  }

  async currentBranch(root: string): Promise<string> {
    const symbolic = await this.#try(root, ['symbolic-ref', '--quiet', '--short', 'HEAD']);
    if (symbolic.ok) return symbolic.stdout.trim();
    return (await this.git(root, ['rev-parse', '--short', 'HEAD'])).trim();
  }

  async isDirty(root: string): Promise<boolean> {
    return (await this.git(root, ['status', '--porcelain'])).trim() !== '';
  }

  async changedFiles(root: string): Promise<string[]> {
    // A detected rename would list only its destination and hide the unit it left.
    const names = ['diff', '--name-only', '--no-renames'];
    const outputs = [
      (await this.#refExists(root, 'HEAD')) ? await this.git(root, [...names, 'HEAD']) : '',
      await this.git(root, [...names, '--cached']),
      await this.git(root, ['ls-files', '--others', '--exclude-standard']),
    ];
    return [...new Set(outputs.flatMap(trimmedLines))].sort(compareText);
  }

  async fileAtHead(root: string, relPath: string): Promise<string | undefined> {
    const out = await this.#try(root, ['show', `HEAD:${relPath}`]);
    return out.ok ? out.stdout : undefined;
  }

  async ensureWorkBranch(root: string, desired: string): Promise<string> {
    const current = await this.currentBranch(root);
    if (isWorkBranch(current)) return current;
    if (current !== 'main' && current !== 'master') {
      throw new Error(
        `current branch \`${current}\` is neither \`main\` nor a \`feat/*\` work branch; switch to \`main\` or a \`feat/*\` branch first`,
      );
    }
    // Offline, the last known `origin/main` is still the best base.
    if (await this.#hasOrigin(root)) await this.#try(root, ['fetch', 'origin', 'main']);
    // A local `main` with commits of its own is kept as the base.
    const remoteMain = 'refs/remotes/origin/main';
    const behind =
      (await this.#refExists(root, remoteMain)) &&
      (await this.#try(root, ['merge-base', '--is-ancestor', 'HEAD', remoteMain])).ok;
    const base = behind ? 'origin/main' : 'HEAD';
    if (await this.#refExists(root, `refs/heads/${desired}`)) {
      await this.git(root, ['checkout', desired]);
      // Left over from a batch that was already merged: start from the current `main`.
      if (behind && (await this.aheadCount(root, 'main')) === 0) await this.git(root, ['merge', '--ff-only', base]);
    } else {
      await this.git(root, ['checkout', '--no-track', '-b', desired, base]);
    }
    return desired;
  }

  async stageAndCommit(root: string, paths: string[], message: string): Promise<string> {
    await this.git(root, ['add', '-A', ...(paths.length > 0 ? ['--', ...paths] : [])]);
    await this.git(root, ['commit', '-m', message]);
    return this.headSha(root);
  }

  async restorePaths(root: string, paths: string[]): Promise<void> {
    await this.git(root, ['restore', '--source=HEAD', '--staged', '--worktree', '--', ...paths]);
    await this.git(root, ['clean', '-fdq', '--', ...paths]);
  }

  async unstage(root: string, relPath: string): Promise<void> {
    await this.git(root, ['reset', '--quiet', 'HEAD', '--', relPath]);
  }

  async headSha(root: string): Promise<string> {
    return (await this.git(root, ['rev-parse', 'HEAD'])).trim();
  }

  async aheadCount(root: string, base: string): Promise<number> {
    const resolved = await this.#resolveBase(root, base);
    return (await this.#refExists(root, resolved)) ? this.#count(root, `${resolved}..HEAD`) : 0;
  }

  async commitSubjectsSince(root: string, base: string): Promise<string[]> {
    const resolved = await this.#resolveBase(root, base);
    if (!(await this.#refExists(root, resolved))) return [];
    return trimmedLines(await this.git(root, ['log', '--reverse', '--format=%s', `${resolved}..HEAD`]));
  }

  async unpushedCount(root: string, branch: string): Promise<number> {
    const remote = `origin/${branch}`;
    return (await this.#refExists(root, remote)) ? this.#count(root, `${remote}..HEAD`) : this.aheadCount(root, 'main');
  }

  async isHeadPushed(root: string, branch: string): Promise<boolean> {
    const remote = `refs/remotes/origin/${branch}`;
    if (!(await this.#refExists(root, remote))) return false;
    return (await this.#try(root, ['merge-base', '--is-ancestor', 'HEAD', remote])).ok;
  }

  async resetLastCommit(root: string): Promise<void> {
    // `--keep` refuses to overwrite edits made since the last dirty check.
    await this.git(root, ['reset', '--keep', 'HEAD~1']);
  }

  async pushBranch(root: string, branch: string): Promise<void> {
    await this.git(root, ['push', '-u', 'origin', branch]);
  }

  async checkoutPrBranch(root: string, branch: string): Promise<void> {
    if (!(await this.#hasOrigin(root))) {
      await this.git(root, ['checkout', branch]);
      return;
    }
    await this.git(root, ['fetch', 'origin', branch]);
    const remote = `origin/${branch}`;
    if (!(await this.#refExists(root, `refs/heads/${branch}`))) {
      await this.git(root, ['checkout', '-b', branch, remote]);
      return;
    }
    const unpushed = await this.#count(root, `${remote}..${branch}`);
    if (unpushed > 0) {
      throw new Error(
        `local \`${branch}\` has ${unpushed} commit(s) that are not on origin; push them with \`harness-tui pr\` (or drop them) and try again`,
      );
    }
    await this.git(root, ['checkout', branch]);
    await this.git(root, ['merge', '--ff-only', remote]);
  }

  async syncMain(root: string): Promise<string> {
    if (await this.#hasOrigin(root)) await this.git(root, ['fetch', 'origin', 'main', '--tags']);
    await this.git(root, ['checkout', 'main']);
    if (await this.#refExists(root, 'origin/main')) await this.git(root, ['merge', '--ff-only', 'origin/main']);
    return this.headSha(root);
  }

  async recentMainCommits(root: string): Promise<LogEntry[]> {
    const base = await this.#resolveBase(root, 'main');
    if (!(await this.#refExists(root, base))) return [];
    const out = await this.git(root, ['log', '--first-parent', '-n', '50', '--format=%H %s', base]);
    return trimmedLines(out).map(line => ({sha: line.slice(0, line.indexOf(' ')), subject: line.slice(line.indexOf(' ') + 1)}));
  }

  async tags(root: string): Promise<string[]> {
    if (await this.#hasOrigin(root)) await this.#try(root, ['fetch', 'origin', '--tags', '--quiet']);
    return trimmedLines(await this.git(root, ['tag', '--list', 'v*']));
  }
}
