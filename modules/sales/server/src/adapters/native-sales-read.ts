import 'server-only';
import { createHash } from 'node:crypto';
import { Agent, request as httpRequest } from 'node:http';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { executeNativeBatch, nativeStatement } from '@erpx/platform-runtime-server/public/native-plan';
import type { SqlDatabase, SqlResult, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import { assertionPlan } from '@erpx/workflow-server/public/command-assertions';
import guardPlanSources from './sales-guard-plans.json' with { type: 'json' };
import lockPlanSources from './sales-lock-plans.json' with { type: 'json' };

/**
 * Strict owner transport for the mounted native Sales read routes. The axum
 * owner plans the exact statement for a registered read kind (`command-plan`,
 * executed by the caller on its already-open unit) or executes an
 * allow-listed kind itself and returns rows (`read-execute`). This bridge
 * emits no SQL and accepts no SQL from a caller. Read kinds carry no
 * receipt/audit/outbox ledger. Missing configuration or any configured
 * failure fails closed with no TypeScript fallback.
 */
type Holding = Readonly<{ origin: string; holdingSlug: string; holdingId: string }>;
type Settings = Readonly<{ privateBaseUrl: string; timeoutMs: number; holdings: readonly Holding[] }>;

/** Owner-planned statement. The caller may run it on its own open unit or
 * compose it into a larger read; no SQL is accepted from the caller. */
type NativeSalesPlan = { sql: string; values: unknown[] };

const unavailable = (): never => {
  throw new ApiError(503, 'SALES_NATIVE_READ_UNAVAILABLE', 'The native Sales read service is unavailable.');
};
const record = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === 'object' && !Array.isArray(v);
const identifier = (v: unknown): v is string => typeof v === 'string' && v.length > 0 && new TextEncoder().encode(v).length <= 200;
const reservedPorts = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);

function configuration(): Settings {
  const raw = process.env.ERPX_NATIVE_SALES_DOCUMENTS_CONFIG;
  if (!raw) return unavailable();
  let value: unknown;
  try { value = JSON.parse(raw); } catch { return unavailable(); }
  if (!record(value) || typeof value.privateBaseUrl !== 'string' || !Array.isArray(value.holdings)) return unavailable();
  if (typeof value.timeoutMs !== 'number' || !Number.isSafeInteger(value.timeoutMs) || value.timeoutMs < 250 || value.timeoutMs > 30_000) return unavailable();
  let base: URL;
  try { base = new URL(value.privateBaseUrl); } catch { return unavailable(); }
  const port = Number(base.port);
  if (
    base.protocol !== 'http:' || !['127.0.0.1', '[::1]'].includes(base.hostname) || !base.port ||
    reservedPorts.has(port) || (port >= 3200 && port <= 3299) || base.username || base.password ||
    value.privateBaseUrl !== base.origin
  ) return unavailable();
  const holdings = value.holdings.map((item: unknown) => {
    if (!record(item) || typeof item.origin !== 'string' || typeof item.holdingSlug !== 'string' ||
        typeof item.holdingId !== 'string' || !identifier(item.holdingId)) return unavailable();
    let origin: URL;
    try { origin = new URL(item.origin); } catch { return unavailable(); }
    if (origin.protocol !== 'https:' || item.origin !== origin.origin || origin.username || origin.password ||
        !/^[a-z0-9_-]+$/.test(item.holdingSlug)) return unavailable();
    return { origin: item.origin, holdingSlug: item.holdingSlug, holdingId: item.holdingId };
  });
  if (holdings.length < 1 || holdings.length > 64) return unavailable();
  return { privateBaseUrl: base.origin, timeoutMs: value.timeoutMs, holdings };
}

/** POST with an explicit Host header; fetch forbids overriding Host. */
function post(
  url: URL,
  headers: Record<string, string>,
  body: string,
  timeoutMs: number,
): Promise<{ status: number; value: unknown }> {
  return new Promise((resolve, reject) => {
    const agent = new Agent({
      keepAlive: false,
      maxSockets: 1,
      maxTotalSockets: 1,
      proxyEnv: {} as import('node:http').ProxyEnv,
    });
    const outgoing = httpRequest(
      url,
      {
        method: 'POST',
        agent,
        headers: { ...headers, 'content-length': String(Buffer.byteLength(body)) },
        signal: AbortSignal.timeout(timeoutMs),
        maxHeaderSize: 8192,
      },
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

/** Ask the mounted axum owner for one registered read on `route` and return
 * its `data` payload. The caller supplies only the kind and its binds. */
async function data(route: string, kind: string, values: readonly unknown[]): Promise<unknown> {
  const config = configuration();
  const holding = config.holdings[0]!;
  const key = 'sal-read-' + createHash('sha256').update(kind).update('\u0000').update(JSON.stringify(values)).digest('hex').slice(0, 32);
  const url = new URL(`/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/sales/${route}`, config.privateBaseUrl);
  let response: { status: number; value: unknown };
  try {
    response = await post(url, {
      host: new URL(holding.origin).host,
      origin: holding.origin,
      accept: 'application/json',
      'content-type': 'application/json',
      'cache-control': 'no-cache',
      'idempotency-key': key,
    }, JSON.stringify({ kind, values, now: Date.now() }), config.timeoutMs);
  } catch { return unavailable(); }
  const payload: unknown = response.value;
  if (response.status !== 200) {
    const err = record(payload) && record(payload.error) ? payload.error : undefined;
    if (response.status >= 400 && response.status < 500) {
      throw new ApiError(
        response.status,
        typeof err?.code === 'string' ? err.code : 'SALES_NATIVE_READ_FAILED',
        typeof err?.message === 'string' ? err.message : 'The native Sales read was rejected.',
      );
    }
    return unavailable();
  }
  return record(payload) ? payload.data : undefined;
}

/** Ask the mounted axum owner to plan one registered read. The returned
 * statement is owned by Rust; the caller supplies only the kind and its binds. */
async function plan(kind: string, values: readonly unknown[]): Promise<NativeSalesPlan> {
  const payload = await data('command-plan', kind, values);
  const statements = record(payload) ? payload.statements : undefined;
  if (!Array.isArray(statements) || statements.length !== 1) return unavailable();
  const statement = statements[0];
  if (!record(statement) || typeof statement.sql !== 'string' || !Array.isArray(statement.values)) return unavailable();
  return { sql: statement.sql, values: statement.values };
}

/** Planner for owners that compose a larger read on their own open unit. */
export async function nativeSalesPlan(
  kind: string,
  values: readonly unknown[],
): Promise<NativeSalesPlan> {
  return plan(kind, values);
}

/** Plan an owner read in Rust and run it on the caller's open unit. Pure read:
 * the kind selects the SQL; only routing-scoped values cross the wire. */
export async function nativeSalesReadAll<T>(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
): Promise<SqlResult<T>> {
  const planned = await plan(kind, values);
  const results = await executeNativeBatch<T>(db, [planned]);
  return results[0] ?? { results: [], success: true, meta: { changes: 0, duration: 0 } };
}

/** Run a single-row owner read and return its first row (or null). */
export async function nativeSalesReadFirst<T>(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
): Promise<T | null> {
  const result = await nativeSalesReadAll<T>(kind, values, db);
  return result.results[0] ?? null;
}

/** Execute one allow-listed owner read in Rust and return its rows. For
 * callers that open their own autocommit handle and need no caller-unit
 * visibility; the Rust owner executes the registered statement on its pool. */
export async function nativeSalesReadRows<T>(
  kind: string,
  values: readonly unknown[],
): Promise<T[]> {
  const payload = await data('read-execute', kind, values);
  const rows = record(payload) ? payload.rows : undefined;
  if (!Array.isArray(rows) || rows.length > 500 || !rows.every(record)) return unavailable();
  return rows as unknown as T[];
}

/** Plan a fixed caller-unit lock in Rust and prepare it on the caller's open
 * unit. The caller batches or runs the returned statement, preserving lock
 * order, transaction scope and result shape. */
export async function nativeSalesLock(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
): Promise<SqlStatement> {
  if (!/^sales_lock_[a-z0-9_]{1,100}$/.test(kind)) return unavailable();
  return nativeStatement(db, await plan(kind, values));
}

const guards = guardPlanSources as Readonly<Record<string, string>>;
const locks = lockPlanSources as Readonly<Record<string, string>>;

function contract(
  source: Readonly<Record<string, string>>,
  family: RegExp,
  kind: string,
  values: readonly unknown[],
  code: string,
): string {
  if (!family.test(kind) || !Object.hasOwn(source, kind)) {
    throw new ApiError(503, code, 'The native Sales owner contract is unavailable.');
  }
  const sql = source[kind]!;
  if (sql.split('?').length - 1 !== values.length) {
    throw new ApiError(503, code, 'The native Sales owner contract is unavailable.');
  }
  return sql;
}

/** Plan one fixed caller-unit guard and hand it to the unchanged Workflow
 * assertion writer. The caller keeps its transaction and descriptor shape. */
export function nativeSalesGuard(
  db: SqlDatabase,
  key: string,
  step: string,
  kind: string,
  values: readonly (string | number | null)[],
): SqlStatement {
  return assertionPlan(db, key, step, {
    sql: contract(guards, /^sales_guard_[a-z0-9_]{1,100}$/, kind, values, 'SALES_GUARD_PLAN_UNAVAILABLE'),
    values,
  });
}

/** Synchronous owner-contract lock batch for callers that must return
 * statements synchronously. The statement is prepared on the caller's open
 * unit, preserving lock order and transaction scope. */
export function nativeSalesLockContract(
  kind: string,
  database: SqlDatabase,
  values: readonly unknown[] = [],
): SqlStatement[] {
  return [nativeStatement(database, {
    sql: contract(locks, /^sales_lock_[a-z0-9_]{1,100}$/, kind, values, 'SALES_LOCK_PLAN_UNAVAILABLE'),
    values: [...values],
  })];
}
