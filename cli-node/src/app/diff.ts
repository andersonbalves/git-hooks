// `diff`: what changed upstream between the pinned commit and a target.
import {type Catalog, findMirror} from '../domain/catalog.ts';
import {classify} from '../domain/check.ts';
import {ownerOf, repoOf, type Slug} from '../domain/ids.ts';
import type {Comparison, GitHubApi} from '../infra/github.ts';

/** Compares the pinned commit with `to`, or with the branch a mirror follows. */
export async function compareUpstream(
  catalog: Catalog,
  github: GitHubApi,
  slug: Slug,
  to?: string,
): Promise<Comparison> {
  const mirror = findMirror(catalog, slug);
  if (!mirror) throw new Error(`\`${slug}\` is not in config/mirrors.yaml`);
  const owner = ownerOf(slug);
  const repo = repoOf(slug);
  if (to === undefined) {
    const tags = await github.tags(owner, repo);
    if (classify(mirror.reference, tags.map(tag => tag.name)) !== 'branch') {
      throw new Error(`\`${slug}\` is pinned at \`${mirror.reference}\`; pass the target with \`--to\``);
    }
  }
  return github.compare(owner, repo, mirror.lock?.commit ?? mirror.reference, to ?? mirror.reference);
}
