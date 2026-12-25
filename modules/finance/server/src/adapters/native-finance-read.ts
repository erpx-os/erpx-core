import 'server-only';
import { createHash } from 'node:crypto';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { nativeRequest } from '@erpx/platform-runtime-server/public/native-http';
import { executeNativeBatch, nativeStatement } from '@erpx/platform-runtime-server/public/native-plan';
import { nativeCommercialCapabilityPredicate, type CommercialCapabilityPurpose } from '@erpx/commercial-server/public/native-owner-read';
import type { SqlDatabase, SqlResult, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
/**
 * Strict owner transport for the native Finance `command-plan` read route.
 *
 * The axum owner plans the exact statement for a registered read kind; this
 * bridge emits no SQL, accepts no SQL from a caller, and executes the returned
 * statement on the caller's already-open unit so the read observes uncommitted
 * effects in the caller's serializable transaction. Read kinds carry no
 * receipt/audit/outbox ledger. Missing configuration or any configured failure
 * fails closed with no TypeScript fallback.
 */
type Holding = Readonly<{ origin: string; holdingSlug: string; holdingId: string; companyId: string }>;
type Settings = Readonly<{ privateBaseUrl: string; timeoutMs: number; holdings: readonly Holding[] }>;
const unavailable = (): never => {
  throw new ApiError(503, 'FINANCE_NATIVE_READ_UNAVAILABLE', 'The native Finance read service is unavailable.');
};
const record = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === 'object' && !Array.isArray(v);
const reservedPorts = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);
function configuration(): Settings {
  const raw = process.env.ERPX_NATIVE_FINANCE_READ_CONFIG;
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
        typeof item.holdingId !== 'string' || typeof item.companyId !== 'string') return unavailable();
    let origin: URL;
    try { origin = new URL(item.origin); } catch { return unavailable(); }
    if (origin.protocol !== 'https:' || item.origin !== origin.origin || origin.username || origin.password ||
        !/^[a-z0-9_-]{1,128}$/.test(item.holdingSlug)) return unavailable();
    return { origin: item.origin, holdingSlug: item.holdingSlug, holdingId: item.holdingId, companyId: item.companyId };
  });
  if (holdings.length < 1 || holdings.length > 64) return unavailable();
  return { privateBaseUrl: base.origin, timeoutMs: value.timeoutMs, holdings };
}
/** Test seam: the production transport always preserves the explicit Host. */
let financeReadTransport: ((url: URL, init: RequestInit) => Promise<Response>) | undefined;
export function setNativeFinanceReadTransportForTest(
  transport: (url: URL, init: RequestInit) => Promise<Response>,
): void {
  financeReadTransport = transport;
}
/** Plan one owner statement in Rust and prepare it for the caller's unit. The
 * kind selects the SQL; only routing-scoped values cross the wire. */
async function financePlanStatements(
  kind: string,
  values: readonly unknown[],
  path: 'command-plan' | 'lock-plan',
  suppliedKey?: string,
  operation?: string,
  fragments?: readonly string[],
  scheduledFragment?: string,
): Promise<Array<{ sql: string; values: readonly unknown[] }>> {
  const config = configuration();
  const holding = config.holdings.find(item => values.includes(item.companyId)) ?? config.holdings[0]!;
  const key = suppliedKey ?? 'fin-read-' + createHash('sha256').update(kind).update('\u0000').update(JSON.stringify(values)).update(fragments ? JSON.stringify(fragments) : '').update(scheduledFragment ?? '').digest('hex').slice(0, 32);
  const url = new URL(`/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/finance/${path}`, config.privateBaseUrl);
  let response: Response;
  try {
    const init: RequestInit = {
      method: 'POST',
      headers: {
        host: new URL(holding.origin).host,
        origin: holding.origin,
        'content-type': 'application/json',
        accept: 'application/json',
        'cache-control': 'no-cache',
        'idempotency-key': key,
        'x-erpx-context-company': holding.companyId,
      },
      body: JSON.stringify({ kind, values, now: Date.now(), ...(operation ? { operation } : {}), ...(fragments ? { fragments: [...fragments] } : {}), ...(scheduledFragment ? { scheduledFragment } : {}) }),
      cache: 'no-store',
      redirect: 'error',
      signal: AbortSignal.timeout(config.timeoutMs),
    };
    response = financeReadTransport
      ? await financeReadTransport(url, init)
      : await nativeRequest(url, {
          method: 'POST',
          headers: Object.fromEntries(new Headers(init.headers).entries()),
          body: typeof init.body === 'string' ? init.body : undefined,
          signal: init.signal ?? undefined,
        }, config.timeoutMs);
  } catch { return unavailable(); }
  if (response.status !== 200) {
    const payload = await response.json().catch((): unknown => null);
    const err = record(payload) ? (payload as { error?: { code?: string; message?: string } }).error : undefined;
    if (response.status >= 400 && response.status < 500) {
      throw new ApiError(response.status, err?.code ?? 'FINANCE_NATIVE_READ_FAILED', err?.message ?? 'The native Finance read was rejected.');
    }
    return unavailable();
  }
  const payload = await response.json().catch((): unknown => null);
  const statements = record(payload) ? (payload as { data?: { statements?: unknown } }).data?.statements : undefined;
  if (!Array.isArray(statements) || statements.length !== 1) return unavailable();
  return statements.map((statement: unknown) => {
    if (!record(statement) || typeof statement.sql !== 'string' || !Array.isArray(statement.values)) return unavailable();
    return { sql: statement.sql, values: statement.values };
  });
}
async function financePlan<T>(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
  suppliedKey?: string,
  operation?: string,
  fragments?: readonly string[],
  scheduledFragment?: string,
): Promise<SqlResult<T>> {
  const results = await executeNativeBatch<T>(db, await financePlanStatements(kind, values, 'command-plan', suppliedKey, operation, fragments, scheduledFragment));
  return results[0] ?? { results: [], success: true, meta: { changes: 0, duration: 0 } };
}
export async function nativeFinanceReadAll<T>(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
): Promise<SqlResult<T>> {
  return financePlan<T>(kind, values, db);
}
/** Plan one owner read and return its SQL/values without executing it, for
 * callers that compose native-owned SQL into a cursor page. */
export async function nativeFinanceReadStatement(
  kind: string,
  values: readonly unknown[],
): Promise<{ sql: string; values: readonly unknown[] }> {
  const [statement] = await financePlanStatements(kind, values, 'command-plan');
  if (!statement) throw new ApiError(503, 'FINANCE_NATIVE_READ_UNAVAILABLE', 'The native Finance read is unavailable.');
  return statement;
}
/** Plan a fixed caller-unit lock in Rust and prepare it for the caller's open
 * unit. The caller batches the returned statement, preserving lock order and
 * the surrounding serializable transaction. */
export async function nativeFinanceLock(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
): Promise<SqlStatement[]> {
  if (!/^finance_lock_[a-z0-9_]{1,100}$/.test(kind)) return unavailable();
  return (await financePlanStatements(kind, values, 'lock-plan')).map(plan => nativeStatement(db, plan));
}
type FinanceLockContext = { db?: SqlDatabase };
type FinanceLock = SqlStatement & { __nativeWrite: true; withContext(next: FinanceLockContext): FinanceLock; planStatement(): Promise<SqlStatement> };
/** Owner-planned caller-unit lock descriptor. Plans on execution so callers
 * can keep synchronous effect arrays and batch the returned statement in
 * order with the surrounding guards and writes. */
export function nativeFinanceLockEffect(kind: string, values: readonly unknown[], db?: SqlDatabase): FinanceLock {
  if (!/^finance_lock_[a-z0-9_]{1,100}$/.test(kind)) return unavailable();
  const bound = [...values];
  const context: FinanceLockContext = { db };
  const execute = async (): Promise<SqlResult> => {
    if (!context.db) return unavailable();
    const [result] = await executeNativeBatch(context.db, await financePlanStatements(kind, bound, 'lock-plan'));
    return result ?? { results: [], success: true, meta: { changes: 0, duration: 0 } };
  };
  const descriptor: FinanceLock = {
    __nativeWrite: true as const,
    withContext(next: FinanceLockContext) { Object.assign(context, next); return descriptor; },
    async planStatement() {
      const db = context.db;
      if (!db) return unavailable();
      const [statement] = await financePlanStatements(kind, bound, 'lock-plan');
      return nativeStatement(db, statement!);
    },
    bind(...extra: unknown[]) { bound.push(...extra); return descriptor; },
    async run<T = Record<string, unknown>>() { return await execute() as SqlResult<T>; },
    async first<T = Record<string, unknown>>() { return ((await execute()).results[0] ?? null) as T | null; },
    async all<T = Record<string, unknown>>() { return await execute() as SqlResult<T>; },
    async raw<T = unknown[]>() { return (await execute()).results as T[]; },
  };
  return descriptor;
}
type FinanceGuardContext = { db?: SqlDatabase; companyId?: string };
type FinanceGuard = SqlStatement & { __nativeWrite: true; withContext(next: FinanceGuardContext): FinanceGuard; planStatement(): Promise<SqlStatement> };
export function nativeFinanceGuard(kind: string, key: string, step: string, values: readonly unknown[]): FinanceGuard {
  const context: FinanceGuardContext = {};
  const execute = async (): Promise<SqlResult> => {
    if (!context.db) return unavailable();
    return financePlan(kind, values, context.db, key, step);
  };
  const descriptor = {
    __nativeWrite: true as const,
    withContext(next: FinanceGuardContext) { Object.assign(context, next); return descriptor; },
    async planStatement() {
      const db = context.db;
      if (!db) return unavailable();
      const [statement] = await financePlanStatements(kind, values, 'command-plan', key, step);
      return nativeStatement(db, statement!);
    },
    bind() { return descriptor; },
    async run<T = Record<string, unknown>>() { return await execute() as SqlResult<T>; },
    async first<T = Record<string, unknown>>() { await execute(); return null as T | null; },
    async all<T = Record<string, unknown>>() { const result = await execute(); return { ...result, results: [] as T[] }; },
    async raw<T = unknown[]>() { await execute(); return [] as T[]; },
  };
  return descriptor;
}
/** Planned owner read returning a single row. The retired TypeScript
 * `.first()` ran the same statement on the caller's unit and took `rows[0]`;
 * the native plan is executed the same way and the first row is returned (or
 * null), so the shape and fail-closed behavior are unchanged. */
export async function nativeFinanceReadFirst<T>(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
): Promise<T | null> {
  const result = await nativeFinanceReadAll<T>(kind, values, db);
  return result.results[0] ?? null;
}
/** Plan a fragment-template read (ops/collaboration precedent): the owner
 * planner validates every fragment against its closed allow-list, splices
 * the joined fragments at the template marker, and returns the assembled
 * statement for execution on the caller's unit. Fragment text comes from
 * owner builders in this process, never from a request; the planner fails
 * closed on any unlisted or unsafe fragment. */
export async function nativeFinanceFragmentReadFirst<T>(
  kind: string,
  fragments: readonly string[],
  values: readonly unknown[],
  db: SqlDatabase,
  scheduledFragment?: string,
): Promise<T | null> {
  const result = await financePlan<T>(kind, values, db, undefined, undefined, fragments, scheduledFragment);
  return result.results[0] ?? null;
}
/** Planned owner read returning one named column of the first row. Mirrors the
 * retired `.first<T>(column)` used by the VAT count ports: a count row is
 * `{count: ...}`, so extracting the column yields the scalar rather than
 * the whole row object. A zero-row result mirrors `.first(column)`'s null. The
 * registered SQL bytes are unchanged; only the caller-side projection differs. */
export async function nativeFinanceReadScalarFirst<T>(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
  column: string,
): Promise<T | null> {
  const result = await nativeFinanceReadAll<Record<string, unknown>>(kind, values, db);
  const row = result.results[0];
  if (!row || typeof row !== 'object') return null;
  const value = (row as Record<string, unknown>)[column];
  return value === undefined ? null : value as T;
}
const capabilityPredicateCache = new Map<string, Promise<string>>();
/** Plan the Commercial purchased-capability predicate fragment through the
 * native owner-read registry (byte-identical to the retired sync builder),
 * cached per exact values for this process; evicts on rejection. */
export function financeCapabilityPredicate(company: string, capability: string, purpose: CommercialCapabilityPurpose, now: string): Promise<string> {
  const key = JSON.stringify([company, capability, purpose, now]);
  let sql = capabilityPredicateCache.get(key);
  if (!sql) {
    sql = nativeCommercialCapabilityPredicate(company, capability, purpose, now);
    sql.catch(() => capabilityPredicateCache.delete(key));
    capabilityPredicateCache.set(key, sql);
  }
  return sql;
}
