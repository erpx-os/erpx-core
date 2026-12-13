import 'server-only';
import { createHash } from 'node:crypto';
import { Agent, request as httpRequest } from 'node:http';
import { Readable } from 'node:stream';
import { nativeStatement } from '@erpx/platform-runtime-server/public/native-plan';
import type { SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import { currentHoldingId } from '@erpx/platform-runtime-server/public/runtime/holding-scope';

/** Closed native read kind for the inert placeholder statement returned
 * after a successful native owner write. The owner registry owns the fixed
 * statement bytes; this transport only plans the kind and prepares the
 * returned statement on the caller's unit. Marking the prepared statement
 * lets the native commit keep every caller guard in TypeScript while
 * excluding the already committed write placeholders from the guard batch. */
const AG_RD_OWNER_WRITE_NOOP = 'ag_rd_owner_write_noop';

type NoopDb = { prepare(sql: string): SqlStatement };

const noops = new WeakSet<object>();

export function isNativeOwnerWriteNoop(value: unknown): boolean {
  return !!value && typeof value === "object" && noops.has(value as object);
}

/**
 * The single write transport for all remaining Agent owner writes.
 * It sends a typed allow-listed `kind` and positional values to the native
 * axum command router, which EXECUTES the owner SQL and the receipt/audit/
 * outbox ledger in one Rust transaction. No SQL, no JSON SQL mirror and no
 * fallback exist here: a missing transport or invalid reply fails closed.
 */
export type OwnerWriteConfig = Readonly<{
  privateBaseUrl: string;
  holdingSlug: string;
  holdingId: string;
  origin: string;
  timeoutMs: number;
}>;

type OwnerWriteOptions = Readonly<{
  /** Control-side route (default: caller-bound Holding route). */
  control?: boolean;
  companyId?: string;
  now?: number;
}>;

class NativeOwnerWriteError extends Error {
  readonly status?: number;
  constructor(code: string, status?: number) {
    super('The native Agent owner write could not be completed.');
    this.name = 'NativeOwnerWriteError';
    this.status = status;
  }
}

const fail = (status?: number): never => {
  throw new NativeOwnerWriteError('NATIVE_AGENT_OWNER_WRITE_UNAVAILABLE', status);
};
const record = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === 'object' && !Array.isArray(value);
const reservedPorts = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);

function configuration(raw: string | undefined): OwnerWriteConfig {
  if (raw === undefined) return fail();
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    return fail();
  }
  if (!record(value) || typeof value.privateBaseUrl !== 'string') return fail();
  const timeoutMs = value.timeoutMs;
  if (typeof timeoutMs !== 'number' || !Number.isSafeInteger(timeoutMs) || timeoutMs < 250 || timeoutMs > 30000)
    return fail();
  let base: URL;
  try {
    base = new URL(value.privateBaseUrl);
  } catch {
    return fail();
  }
  const port = Number(base.port);
  if (
    base.protocol !== 'http:' ||
    !['127.0.0.1', '[::1]'].includes(base.hostname) ||
    !base.port ||
    reservedPorts.has(port) ||
    (port >= 3200 && port <= 3299) ||
    base.username || base.password || value.privateBaseUrl !== base.origin
  )
    return fail();
  if (
    typeof value.holdingSlug !== 'string' || !/^[a-z0-9_-]+$/.test(value.holdingSlug) ||
    typeof value.holdingId !== 'string' || value.holdingId.length === 0 ||
    typeof value.origin !== 'string' || value.origin !== new URL(value.origin).origin ||
    !value.origin.startsWith('https://')
  )
    return fail();
  return {
    privateBaseUrl: value.privateBaseUrl,
    holdingSlug: value.holdingSlug,
    holdingId: value.holdingId,
    origin: value.origin,
    timeoutMs,
  };
}

function directHttp(
  url: URL,
  headers: Record<string, string>,
  body: string,
  signal: AbortSignal,
): Promise<Response> {
  return new Promise((resolve, reject) => {
    const agent = new Agent({ keepAlive: false, maxSockets: 1, maxTotalSockets: 1, proxyEnv: {} as import('node:http').ProxyEnv });
    const outgoing = httpRequest(
      url,
      { method: 'POST', agent, headers: { ...headers, 'content-length': String(new TextEncoder().encode(body).length) }, signal, maxHeaderSize: 8192 },
      incoming => {
        incoming.once('close', () => agent.destroy());
        try {
          const status = incoming.statusCode ?? 502;
          if (status !== 200) {
            incoming.destroy();
            resolve(new Response(null, { status: status >= 200 && status <= 599 ? status : 502 }));
            return;
          }
          const values = new Headers();
          for (let i = 0; i < incoming.rawHeaders.length; i += 2) values.append(incoming.rawHeaders[i]!, incoming.rawHeaders[i + 1]!);
          resolve(new Response(Readable.toWeb(incoming) as unknown as ReadableStream<Uint8Array>, { status, headers: values }));
        } catch (error) {
          incoming.destroy();
          agent.destroy();
          reject(error);
        }
      },
    );
    outgoing.once('error', error => { agent.destroy(); reject(error); });
    outgoing.write(body);
    outgoing.end();
  });
}

/** Plan the inert placeholder through the mounted native `agent/read-plan`
 * route on the already-resolved write configuration and prepare it on the
 * caller's unit. Only the closed kind and its empty bind list cross the
 * wire; every malformed or failed reply fails closed. */
async function planOwnerWriteNoop(db: NoopDb, config: OwnerWriteConfig): Promise<SqlStatement> {
  const key = 'agent-read-' + createHash('sha256')
    .update(AG_RD_OWNER_WRITE_NOOP).update('\u0000').update('[]')
    .digest('hex').slice(0, 32);
  const url = new URL(
    `/api/v1/holdings/${encodeURIComponent(config.holdingSlug)}/agent/read-plan`,
    config.privateBaseUrl,
  );
  const body = JSON.stringify({ kind: AG_RD_OWNER_WRITE_NOOP, values: [] });
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), config.timeoutMs);
  try {
    const response = await directHttp(url, {
      host: new URL(config.origin).host,
      origin: config.origin,
      'content-type': 'application/json',
      accept: 'application/json',
      'cache-control': 'no-cache',
      'idempotency-key': key,
    }, body, controller.signal);
    if (response.redirected || response.status !== 200 || !response.body) return fail(response.status);
    const text = await response.text();
    if (text.length > 16 * 1024) return fail();
    let payload: unknown;
    try {
      payload = JSON.parse(text);
    } catch {
      return fail();
    }
    const data = record(payload) && record(payload.data) ? payload.data : undefined;
    const statements = data?.statements;
    if (!data || data.kind !== AG_RD_OWNER_WRITE_NOOP || !Array.isArray(statements) || statements.length !== 1)
      return fail();
    const planned = statements[0];
    if (
      !record(planned) ||
      typeof planned.sql !== 'string' ||
      planned.sql.length === 0 ||
      planned.sql.length > 16 * 1024 ||
      !Array.isArray(planned.values) ||
      planned.values.length !== 0
    )
      return fail();
    const statement = nativeStatement(db, { sql: planned.sql, values: planned.values });
    noops.add(statement);
    return statement;
  } catch (error) {
    if (error instanceof NativeOwnerWriteError) throw error;
    return fail();
  } finally {
    clearTimeout(timer);
  }
}

/** Plan the inert placeholder statement with the default write configuration. */
export async function nativeAgentOwnerWriteNoopStatement(db: NoopDb): Promise<SqlStatement> {
  return planOwnerWriteNoop(db, configuration(process.env.ERPX_NATIVE_AGENT_OWNER_WRITE_CONFIG));
}

/** Parsed endpoint shared by owner writes and caller-unit read plans. */
export function nativeOwnerWriteEndpoint(): OwnerWriteConfig {
  return configuration(process.env.ERPX_NATIVE_AGENT_OWNER_WRITE_CONFIG);
}

/** Execute one owner write in Rust. `key` is the Idempotency-Key; `now` is the
 * caller's committed timestamp. Before any write crosses the wire, the inert
 * placeholder statement is planned by the native owner registry on the same
 * resolved configuration; it is returned after a successful write so existing
 * caller batches keep their shape without carrying any write SQL here. */
export async function nativeOwnerWrite(
  kind: string,
  values: readonly unknown[],
  key: string,
  options: OwnerWriteOptions,
  db: NoopDb,
): Promise<SqlStatement> {
  const holding = currentHoldingId();
  const executiveUsage = process.env.NODE_ENV === 'development' && kind === 'ag_provider_usage_insert' && values[5] === 'executive-canvas';
  const scopedConfiguration = executiveUsage
    ? holding === 'h001' && options.companyId === 'acme-co' ? process.env.ERPX_NATIVE_AGENT_EXECUTIVE_ACME_CONFIG
      : holding === 'h002' && options.companyId === 'northstar-co' ? process.env.ERPX_NATIVE_AGENT_EXECUTIVE_NORTHSTAR_CONFIG
      : undefined
    : undefined;
  const config = configuration(scopedConfiguration ?? process.env.ERPX_NATIVE_AGENT_OWNER_WRITE_CONFIG);
  if (
    !/^[a-z0-9_]{1,120}$/.test(kind) || values.length < 1 || values.length > 64 ||
    !/^[A-Za-z0-9:_.-]{8,180}$/.test(key) ||
    (options.companyId !== undefined && options.companyId.length > 200) ||
    (options.now !== undefined && !Number.isSafeInteger(options.now))
  )
    return fail();
  const noop = await planOwnerWriteNoop(db, config);
  const suffix = options.control ? 'owner-write-control' : 'owner-write';
  const url = new URL(
    `/api/v1/holdings/${encodeURIComponent(config.holdingSlug)}/agent/${suffix}`,
    config.privateBaseUrl,
  );
  const body = JSON.stringify({
    kind,
    values,
    companyId: options.companyId ?? '',
    now: options.now ?? Date.now(),
  });
  if (new TextEncoder().encode(body).length > 128 * 1024) return fail();
  const headers: Record<string, string> = {
    host: new URL(config.origin).host,
    origin: config.origin,
    'idempotency-key': key,
    accept: 'application/json',
    'content-type': 'application/json',
    'cache-control': 'no-cache',
  };
  if (options.companyId) headers['x-erpx-context-company'] = options.companyId;
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), config.timeoutMs);
  try {
    const response = await directHttp(url, headers, body, controller.signal);
    if (response.redirected || response.status !== 200 || !response.body) return fail(response.status);
    const text = await response.text();
    if (text.length > 16 * 1024) return fail();
    const payload = JSON.parse(text) as { data?: unknown };
    if (!record(payload) || !record(payload.data) || payload.data.ok !== true || payload.data.kind !== kind)
      return fail();
    return noop;
  } catch (error) {
    if (error instanceof NativeOwnerWriteError) throw error;
    return fail();
  } finally {
    clearTimeout(timer);
  }
}
