import 'server-only';
import { Agent, request as httpRequest } from 'node:http';
import type { SqlDatabase, SqlResult, SqlStatement } from '../runtime/types';

/**
 * Generic native owner-write transport. Workflow orchestration can stage an
 * owner effect without importing the owner's business adapter: the exact owner
 * route, kind and binds are explicit, the Host/Origin/Idempotency headers are
 * preserved, and a missing or malformed transport fails closed.
 */

type Settings = Readonly<{ base: URL; host: string; holdingSlug: string; origin: string; timeoutMs: number }>;
type Reply = Readonly<{ data?: Readonly<{ id?: string; kind?: string }>; error?: Readonly<{ code?: string; message?: string }> }>;

export class NativeOwnerWriteError extends Error {
  readonly code: string;
  readonly status: number;
  constructor(code: string, status: number, message: string) {
    super(message);
    this.name = 'NativeOwnerWriteError';
    this.code = code;
    this.status = status;
  }
}

const record = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === 'object' && !Array.isArray(value);

function settings(env: string): Settings {
  const raw = process.env[env];
  if (raw === undefined) throw new NativeOwnerWriteError('OWNER_WRITE_UNAVAILABLE', 503, 'The native owner-write service is not configured.');
  let value: Record<string, unknown>;
  try { value = JSON.parse(raw) as Record<string, unknown>; }
  catch { throw new NativeOwnerWriteError('OWNER_WRITE_CONFIG_INVALID', 503, 'The native owner-write transport is misconfigured.'); }
  let base: URL, origin: URL;
  try {
    base = new URL(String(value.privateBaseUrl));
    origin = new URL(String(value.origin));
  } catch { throw new NativeOwnerWriteError('OWNER_WRITE_CONFIG_INVALID', 503, 'The native owner-write transport is misconfigured.'); }
  if (
    base.protocol !== 'http:' || !['127.0.0.1', '[::1]'].includes(base.hostname) ||
    origin.protocol !== 'https:' ||
    typeof value.host !== 'string' || value.host !== origin.host ||
    typeof value.holdingSlug !== 'string' || !/^[a-z0-9_-]{1,128}$/.test(value.holdingSlug) ||
    !Number.isInteger(value.timeoutMs) || (value.timeoutMs as number) < 250 || (value.timeoutMs as number) > 30_000
  )
    throw new NativeOwnerWriteError('OWNER_WRITE_CONFIG_INVALID', 503, 'The native owner-write transport is misconfigured.');
  return { base: new URL(base.origin), host: value.host, holdingSlug: value.holdingSlug, origin: origin.origin, timeoutMs: value.timeoutMs as number };
}

function post(url: URL, headers: Record<string, string>, body: string, timeoutMs: number): Promise<{ status: number; value: unknown }> {
  return new Promise((resolve, reject) => {
    const agent = new Agent({ keepAlive: false, maxSockets: 1, maxTotalSockets: 1, proxyEnv: {} as import('node:http').ProxyEnv });
    const outgoing = httpRequest(
      url,
      { method: 'POST', agent, headers: { ...headers, 'content-length': String(Buffer.byteLength(body)) }, signal: AbortSignal.timeout(timeoutMs), maxHeaderSize: 8192 },
      incoming => {
        const chunks: Buffer[] = [];
        incoming.on('data', chunk => chunks.push(Buffer.from(chunk)));
        incoming.on('end', () => {
          agent.destroy();
          const text = Buffer.concat(chunks).toString('utf8');
          let value: unknown = null;
          try { value = text ? JSON.parse(text) : null; } catch { value = null; }
          resolve({ status: incoming.statusCode ?? 502, value });
        });
        incoming.on('error', error => { agent.destroy(); reject(error); });
      },
    );
    outgoing.on('error', error => { agent.destroy(); reject(error); });
    outgoing.end(body);
  });
}

export async function nativeOwnerWrite(
  env: string,
  route: string,
  kind: string,
  values: readonly unknown[],
  recordId: string,
  actorId: string,
  key: string,
  companyId?: string,
): Promise<void> {
  if (!/^[a-zA-Z0-9_.-]{1,180}$/.test(kind) || !/^[a-z0-9_-]{1,128}$/.test(route) || !/^[a-zA-Z0-9:_.-]{8,180}$/.test(key) || !Array.isArray(values) || values.length > 64)
    throw new NativeOwnerWriteError('OWNER_WRITE_INVALID', 422, 'Review the native owner-write request.');
  const cfg = settings(env);
  let response: { status: number; value: unknown };
  try {
    response = await post(
      new URL(`/api/v1/holdings/${encodeURIComponent(cfg.holdingSlug)}/${route}/owner-write`, cfg.base),
      { host: cfg.host, origin: cfg.origin, accept: 'application/json', 'content-type': 'application/json', 'idempotency-key': key, 'x-erpx-context-user': actorId },
      JSON.stringify({ kind, values, recordId, ...(companyId ? { companyId } : {}) }),
      cfg.timeoutMs,
    );
  } catch { throw new NativeOwnerWriteError('OWNER_WRITE_UNAVAILABLE', 503, 'The native owner-write service is unavailable.'); }
  if (response.status !== 200) {
    const error = record(response.value) && record(response.value.error) ? response.value.error : {};
    throw new NativeOwnerWriteError(typeof error.code === 'string' ? error.code : 'OWNER_WRITE_FAILED', response.status, typeof error.message === 'string' ? error.message : 'The native owner write could not be completed.');
  }
  const data = record(response.value) && record(response.value.data) ? response.value.data : null;
  if (!data || (data.id !== undefined && typeof data.id !== 'string')) throw new NativeOwnerWriteError('OWNER_WRITE_RESPONSE_INVALID', 503, 'The native owner-write acknowledgement was invalid.');
}

export function nativeOwnerWriteStatement(
  env: string,
  route: string,
  kind: string,
  values: readonly unknown[],
  recordId: string,
  actorId: string,
  key: string,
  companyId?: string,
): SqlStatement {
  const statement: SqlStatement = {
    bind() { return statement; },
    async run<T>(): Promise<SqlResult<T>> {
      await nativeOwnerWrite(env, route, kind, values, recordId, actorId, key, companyId);
      return { results: [], success: true, meta: { changes: 1, duration: 0 } };
    },
    async first<T>(): Promise<T | null> { throw new NativeOwnerWriteError('OWNER_WRITE_READ_UNSUPPORTED', 503, 'This native statement is write-only.'); },
    async all<T>(): Promise<SqlResult<T>> { throw new NativeOwnerWriteError('OWNER_WRITE_READ_UNSUPPORTED', 503, 'This native statement is write-only.'); },
    async raw<T>(): Promise<T[]> { throw new NativeOwnerWriteError('OWNER_WRITE_READ_UNSUPPORTED', 503, 'This native statement is write-only.'); },
  };
  return statement;
}

export type { SqlDatabase };
