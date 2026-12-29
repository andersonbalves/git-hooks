// Zip archives from the mirror, treated as untrusted input. Only whitelisted
// top-level files are read, by name; symlinks and path tricks are ignored.
import {buffer} from 'node:stream/consumers';
import yauzl from 'yauzl';
import {HOOKS_FILE} from '../domain/catalog.ts';
import {messageOf} from '../domain/ids.ts';
import {isWhitelisted} from '../domain/license.ts';
import {MAX_BYTES} from './http.ts';

const TYPE_MASK = 0o170000;
const SYMLINK = 0o120000;

/** The whitelisted files of one archive: name to bytes. */
export async function whitelistedFiles(blob: Uint8Array, extra: string[]): Promise<Map<string, Uint8Array>> {
  let archive: yauzl.ZipFile;
  try {
    // Raw names: the library would refuse the whole archive over one bad path.
    archive = await yauzl.fromBufferPromise(Buffer.from(blob), {decodeStrings: false, lazyEntries: true});
  } catch (error) {
    throw new Error(`not a zip archive: ${messageOf(error)}`);
  }
  const files = new Map<string, Uint8Array>();
  for await (const entry of archive.eachEntry()) {
    const name = cleanName(entry.fileName.toString());
    const symlink = ((entry.externalFileAttributes >>> 16) & TYPE_MASK) === SYMLINK;
    if (name === undefined || symlink || !isWhitelisted(name, extra)) continue;
    if (entry.uncompressedSize > MAX_BYTES) throw new Error(`${name}: exceeds the ${MAX_BYTES} byte limit`);
    try {
      files.set(name, await buffer(await archive.openReadStreamPromise(entry)));
    } catch (error) {
      throw new Error(`${name}: ${messageOf(error)}`);
    }
  }
  if (!files.has(HOOKS_FILE)) throw new Error(`the archive holds no ${HOOKS_FILE} at its top level`);
  return files;
}

/**
 * Strips the GitHub archive's wrapper directory and rejects anything that
 * could name a file outside the mirror directory.
 */
export function cleanName(name: string): string | undefined {
  const [root, ...rest] = name.split('/');
  // An empty segment also covers directories, whose names end in `/`.
  if (root === '' || rest.length === 0 || rest.some(part => part === '..' || part === '')) return undefined;
  return rest.join('/');
}
