import { createServer, type IncomingMessage, type ServerResponse } from 'node:http';
import type { AddressInfo } from 'node:net';

/**
 * Test-only loopback owner service for native transports that use node:http.
 *
 * The native POS/PMS bridges intentionally bypass global `fetch` and send an
 * explicit Host header, so a `vi.stubGlobal('fetch')` cannot intercept them.
 * This harness listens on 127.0.0.1, records every request and replies with
 * queued exact payloads. Tests stay responsible for their own assertions.
 */
export type NativeReply = Readonly<{
  status?: number;
  headers?: Record<string, string>;
  body?: string | Uint8Array | unknown;
}>;

export type NativeRequest = Readonly<{
  method: string;
  url: string;
  path: string;
  headers: Record<string, string | string[] | undefined>;
  body: string;
  json<T = unknown>(): T;
}>;

export type NativeResponder = (request: NativeRequest) => NativeReply | Promise<NativeReply>;

export type NativeTransport = Readonly<{
  baseUrl: string;
  requests: NativeRequest[];
  enqueue(...replies: (NativeReply | NativeResponder)[]): void;
  enqueueJson(value: unknown, init?: Omit<NativeReply, 'body'>): void;
  waitForRequestCount(count: number): Promise<void>;
  close(): Promise<void>;
}>;

const reserved = new Set([3000, 3001, 3100, 3101, 3103, 3200, 3299, 5432, 5433, 5435, 8080]);
const isReserved = (port: number) => reserved.has(port) || (port >= 3200 && port <= 3299);

async function listen(server: ReturnType<typeof createServer>): Promise<number> {
  await new Promise<void>((resolve, reject) => {
    server.once('error', reject);
    server.listen(0, '127.0.0.1', () => {
      server.off('error', reject);
      resolve();
    });
  });
  return (server.address() as AddressInfo).port;
}

export async function startNativeTransport(): Promise<NativeTransport> {
  const requests: NativeRequest[] = [];
  const queue: (NativeReply | NativeResponder)[] = [];
  const waiters = new Set<() => void>();

  const notify = () => {
    for (const waiter of waiters) waiter();
  };

  const handler = async (incoming: IncomingMessage, outgoing: ServerResponse) => {
    const chunks: Buffer[] = [];
    for await (const chunk of incoming) chunks.push(Buffer.from(chunk));
    const body = Buffer.concat(chunks).toString('utf8');
    const request: NativeRequest = {
      method: incoming.method ?? '',
      url: incoming.url ?? '',
      path: (incoming.url ?? '').split('?')[0]!,
      headers: incoming.headers,
      body,
      json: <T,>() => JSON.parse(body) as T,
    };
    requests.push(request);
    notify();

    const queued = queue.shift();
    if (!queued) {
      outgoing.writeHead(500, { 'content-type': 'application/json' });
      outgoing.end(JSON.stringify({ error: { code: 'UNEXPECTED_NATIVE_REQUEST', message: `No queued reply for ${request.method} ${request.url}` } }));
      return;
    }
    const reply = typeof queued === 'function' ? await queued(request) : queued;
    const payload = reply.body;
    const encoded = payload === undefined ? '' : typeof payload === 'string' || payload instanceof Uint8Array ? payload : JSON.stringify(payload);
    outgoing.writeHead(reply.status ?? 200, { 'content-type': 'application/json', ...reply.headers });
    outgoing.end(encoded);
  };

  let server = createServer((incoming, outgoing) => {
    void handler(incoming, outgoing);
  });
  let port = await listen(server);
  while (isReserved(port)) {
    await new Promise<void>(resolve => server.close(() => resolve()));
    server = createServer((incoming, outgoing) => {
      void handler(incoming, outgoing);
    });
    port = await listen(server);
  }

  return {
    baseUrl: `http://127.0.0.1:${port}`,
    requests,
    enqueue(...replies) {
      queue.push(...replies);
    },
    enqueueJson(value, init = {}) {
      queue.push({ ...init, body: JSON.stringify(value) });
    },
    waitForRequestCount(count) {
      if (requests.length >= count) return Promise.resolve();
      return new Promise<void>((resolve, reject) => {
        const timeout = setTimeout(() => {
          waiters.delete(check);
          reject(new Error(`Timed out waiting for ${count} native requests; received ${requests.length}`));
        }, 5_000);
        const check = () => {
          if (requests.length < count) return;
          clearTimeout(timeout);
          waiters.delete(check);
          resolve();
        };
        waiters.add(check);
        check();
      });
    },
    close() {
      return new Promise<void>((resolve, reject) => server.close(error => (error ? reject(error) : resolve())));
    },
  };
}

/** Assertion view of captured requests with absolute URLs, matching the
 * `[url, init]` shape tests used before the transport bypassed fetch. */
export function wireRequests(transport: NativeTransport): [string, { method: string; headers: NativeRequest['headers']; body: string }][] {
  return transport.requests.map(request => [
    transport.baseUrl + request.url,
    { method: request.method, headers: request.headers, body: request.body },
  ]);
}

export function posOwnerConfig(transport: NativeTransport): string {
  return JSON.stringify({ privateBaseUrl: transport.baseUrl, timeoutMs: 1_000 });
}

export function pmsReadConfig(
  transport: NativeTransport,
  holdings: readonly { origin: string; holdingSlug: string; holdingId: string }[] = [
    { origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001' },
  ],
): string {
  return JSON.stringify({ privateBaseUrl: transport.baseUrl, timeoutMs: 1_000, holdings });
}

/** Identity Access lane 12 additionally requires the registered Holding host
 * and marks the Control Company holding with `companyId: 'platform'`. */
export function lane12Config(
  transport: NativeTransport,
  holdings: readonly { origin: string; host: string; holdingId: string; holdingSlug: string; companyId?: string }[] = [
    { origin: 'https://acme.example.com', host: 'acme.example.com', holdingId: 'h001', holdingSlug: 'acme' },
  ],
): string {
  return JSON.stringify({ privateBaseUrl: transport.baseUrl, timeoutMs: 1_000, holdings });
}

/** People Payroll additionally requires a company id per holding. */
export function ppReadConfig(
  transport: NativeTransport,
  holdings: readonly { origin: string; holdingSlug: string; holdingId: string; companyId: string }[] = [
    { origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001', companyId: 'company' },
  ],
): string {
  return JSON.stringify({ privateBaseUrl: transport.baseUrl, timeoutMs: 1_000, holdings });
}
