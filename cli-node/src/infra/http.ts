// Downloads over HTTP(S), from the configured mirror. The operating system's
// certificates and the standard proxy variables are honored; mirrors that need
// credentials take `HARNESS_MIRROR_TOKEN` (bearer).
import http from 'node:http';
import tls from 'node:tls';

/** Fails anything bigger than the largest upstream archive seen in practice. */
export const MAX_BYTES = 64 * 1024 * 1024;
const TIMEOUT_SECONDS = 180;

/** The bytes of a mirror archive, or a rejection saying why it failed. */
export interface Downloader {
  get(url: string): Promise<Uint8Array>;
}

let configured = false;

/** Both APIs arrived after 24.0 (24.5 and 24.14); older ones use Node flags. */
function configureNetwork(): void {
  if (configured) return;
  configured = true;
  tls.setDefaultCACertificates?.([...tls.getCACertificates('default'), ...tls.getCACertificates('system')]);
  http.setGlobalProxyFromEnv?.();
}

export class Http implements Downloader {
  async get(url: string): Promise<Uint8Array> {
    configureNetwork();
    const token = process.env.HARNESS_MIRROR_TOKEN?.trim();
    const headers = {'User-Agent': 'harness-tui', ...(token ? {Authorization: `Bearer ${token}`} : {})};
    try {
      const response = await fetch(url, {headers, signal: AbortSignal.timeout(TIMEOUT_SECONDS * 1000)});
      if (!response.ok) {
        await response.body?.cancel();
        throw new Error(statusProblem(response.status));
      }
      const chunks: Uint8Array[] = [];
      let size = 0;
      for await (const chunk of response.body ?? []) {
        size += chunk.length;
        if (size > MAX_BYTES) throw new Error(`exceeds the ${MAX_BYTES} byte limit`);
        chunks.push(chunk);
      }
      return Buffer.concat(chunks);
    } catch (error) {
      throw new Error(`${url}: ${networkProblem(error as Error)}`);
    }
  }
}

/** An HTTP status as a message that says what to do. */
export function statusProblem(status: number): string {
  if (status === 401 || status === 403) {
    return 'HTTP 401/403; the mirror may need credentials (HARNESS_MIRROR_TOKEN)';
  }
  return status === 404 ? '404; does the ref exist upstream?' : `HTTP ${status}`;
}

function networkProblem(error: Error): string {
  if (error.name === 'TimeoutError') return `timed out after ${TIMEOUT_SECONDS}s`;
  // `fetch` hides the reason ("self-signed certificate", "ECONNREFUSED") in the cause.
  if (!(error.cause instanceof Error)) return error.message;
  const missing = !http.setGlobalProxyFromEnv
    ? '; before Node 24.14, a proxy or a private CA needs NODE_USE_ENV_PROXY=1 and NODE_OPTIONS=--use-system-ca'
    : '';
  return `${error.cause.message || (error.cause as NodeJS.ErrnoException).code}${missing}`;
}
