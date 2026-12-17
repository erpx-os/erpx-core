import 'server-only';
import { createHash } from 'node:crypto';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { executeNativeBatch, executeNativeRun, nativeStatement } from '@erpx/platform-runtime-server/public/native-plan';
import type { SqlDatabase, SqlResult, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import { assertionPlan } from '@erpx/workflow-server/public/command-assertions';

/**
 * Strict owner transport for the native Procurement `command-plan` read route.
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
  throw new ApiError(503, 'PROCUREMENT_NATIVE_READ_UNAVAILABLE', 'The native Procurement read service is unavailable.');
};
const record = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === 'object' && !Array.isArray(v);
const identifier = (v: unknown): v is string => typeof v === 'string' && v.length > 0 && [...v].length <= 200;
const reservedPorts = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);

function configuration(): Settings {
  const raw = process.env.ERPX_NATIVE_PROCUREMENT_CONFIG;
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
        !identifier(item.companyId) || !/^[a-z0-9_-]+$/.test(item.holdingSlug)) return unavailable();
    return { origin: item.origin, holdingSlug: item.holdingSlug, holdingId: item.holdingId, companyId: item.companyId };
  });
  if (holdings.length < 1 || holdings.length > 64) return unavailable();
  return { privateBaseUrl: base.origin, timeoutMs: value.timeoutMs, holdings };
}

/** Plan one owner statement route in Rust without executing it. The kind
 * selects the SQL; only routing-scoped values cross the wire. */
async function planStatement(
  route: 'command-plan' | 'lock-plan',
  kind: string,
  values: readonly unknown[],
): Promise<{ sql: string; values: unknown[]; affected?: number }> {
  const config = configuration();
  const holding = config.holdings[0]!;
  const key = 'procurement-read-' + createHash('sha256').update(kind).update('\u0000').update(JSON.stringify(values)).digest('hex').slice(0, 32);
  const url = new URL(`/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/procurement/${route}`, config.privateBaseUrl);
  let response: Response;
  try {
    response = await fetch(url, {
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
      body: JSON.stringify({ kind, values, now: Date.now() }),
      cache: 'no-store',
      redirect: 'error',
      signal: AbortSignal.timeout(config.timeoutMs),
    });
  } catch { return unavailable(); }
  if (response.status !== 200) {
    void response.body?.cancel().catch(() => undefined);
    const payload = await response.json().catch((): unknown => null);
    const err = record(payload) ? (payload as { error?: { code?: string; message?: string } }).error : undefined;
    if (response.status >= 400 && response.status < 500) {
      throw new ApiError(response.status, err?.code ?? 'PROCUREMENT_NATIVE_READ_FAILED', err?.message ?? 'The native Procurement read was rejected.');
    }
    return unavailable();
  }
  const payload = await response.json().catch((): unknown => null);
  const statements = record(payload) ? (payload as { data?: { statements?: unknown } }).data?.statements : undefined;
  if (!Array.isArray(statements) || statements.length !== 1) return unavailable();
  const statement = statements[0];
  if (!record(statement) || typeof statement.sql !== 'string' || !Array.isArray(statement.values)) return unavailable();
  const affected = record(payload) ? (payload as { data?: { affected?: unknown } }).data?.affected : undefined;
  if (affected !== undefined && (typeof affected !== 'number' || !Number.isSafeInteger(affected) || affected < 0)) return unavailable();
  return { sql: statement.sql, values: statement.values, ...(affected === undefined ? {} : { affected }) };
}

/** Plan an owner read in Rust without executing it. Pure read: the kind selects
 * the SQL; only routing-scoped values cross the wire. */
export async function nativeProcurementReadPlan(
  kind: string,
  values: readonly unknown[],
): Promise<{ sql: string; values: unknown[]; affected?: number }> {
  return planStatement('command-plan', kind, values);
}

/** Plan one zero-bind owner SQL fragment in Rust and return its exact bytes.
 * The caller splices its own refs, aliases, tails and binds around the
 * fragment in the original bind order; the fragment itself is never executed
 * standalone and no SQL text is sent to the native owner. */
export async function nativeProcurementFragment(kind: string): Promise<string> {
  if (!/^procurement_frag_[a-z0-9_]{1,100}$/.test(kind)) return unavailable();
  return (await nativeProcurementReadPlan(kind, [])).sql;
}

/** Plan a fixed caller-unit lock in Rust and prepare it for the caller's open
 * unit. The caller batches the returned statement, preserving lock order. */
export async function nativeProcurementLock(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
): Promise<SqlStatement> {
  if (!/^procurement_lock_[a-z0-9_]{1,100}$/.test(kind)) return unavailable();
  return nativeStatement(db, await planStatement('lock-plan', kind, values));
}

/** Plan an owner read in Rust, run it on the caller's open unit, and return
 * the executed result plus the owner-planned binds. Callers that attribute
 * the planned binds (executive metric sources) read them from the return
 * instead of planning twice. Pure read: the kind picks the SQL; only
 * routing-scoped values cross the wire. */
export async function nativeProcurementReadAllPlanned<T>(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
): Promise<{ result: SqlResult<T>; values: unknown[] }> {
  const planned = await nativeProcurementReadPlan(kind, values);
  const results = await executeNativeBatch<T>(db, [planned]);
  return { result: results[0] ?? { results: [], success: true, meta: { changes: 0, duration: 0 } }, values: planned.values };
}

/** Plan an owner read in Rust and run it on the caller's open unit. Pure read:
 * the kind selects the SQL; only routing-scoped values cross the wire. */
export async function nativeProcurementReadAll<T>(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
): Promise<SqlResult<T>> {
  return (await nativeProcurementReadAllPlanned<T>(kind, values, db)).result;
}

/** Run a single-row owner read and return its first row (or null). */
export async function nativeProcurementReadFirst<T>(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
): Promise<T | null> {
  const result = await nativeProcurementReadAll<T>(kind, values, db);
  return result.results[0] ?? null;
}

type GuardContext = Readonly<{ holdingId?: string; companyId?: string; db?: SqlDatabase; key?: string; now?: number }>;

/** Plan one allow-listed Procurement guard and hand it to the Workflow
 * assertion writer on the caller's open unit. Planning is deferred until the
 * descriptor runs so retained synchronous guard lists keep their shape; no
 * guard SQL is composed in TypeScript. Caller-unit flushes supply
 * `{holdingId, companyId, db, key, now}` through withContext; forward it
 * merged with the creation defaults to the Workflow assertion so it executes
 * on that unit. Without a caller context the inner descriptor is left
 * untouched, preserving the prior fallback exactly. */
export function nativeProcurementGuard(
  db: SqlDatabase,
  key: string,
  step: string,
  kind: string,
  values: readonly unknown[],
): SqlStatement {
  let context: GuardContext | undefined;
  const execute = async (): Promise<SqlResult<Record<string, unknown>>> => {
    const statement = await nativeProcurementReadPlan(kind, values);
    const guard = assertionPlan(context?.db ?? db, context?.key ?? key, step, { sql: statement.sql, values: statement.values });
    if (!context) return guard.run();
    return guard.withContext({
      ...context,
      db: context.db ?? db,
      key: context.key ?? key,
      now: context.now ?? Date.now(),
    }).run();
  };
  const descriptor = {
    __nativeWrite: true,
    kind,
    values,
    withContext(next: GuardContext) { context = { ...context, ...next }; return descriptor; },
    bind() { return descriptor; },
    run() { return execute(); },
    async first<T>() { await execute(); return null as T | null; },
    async all<T>() { await execute(); return { results: [] as T[], success: true, meta: { changes: 0, duration: 0 } } as SqlResult<T>; },
    async raw<T>() { return [] as T[]; },
  };
  return descriptor as unknown as SqlStatement;
}

/** One owner-planned caller-unit write descriptor. Planning happens at
 * execution time (through the command-plan route's planned-write branch) so
 * a retained synchronous repository contract can still hand the descriptor
 * to its native effect runner on the caller's open unit; no SQL is composed
 * here and row counts stay unchecked exactly as the retired literal's batch
 * semantics. Unknown or mismatched kinds fail closed at creation. Caller-unit
 * flushes supply their context through withContext (spread-merged); the write
 * executes on `context.db` when supplied, else the creation db. */
export function nativeProcurementWriteStatement(
  db: SqlDatabase,
  kind: string,
  values: readonly unknown[],
): SqlStatement {
  if (!/^procurement_write_[a-z0-9_]{1,100}$/.test(kind)) return unavailable();
  let context: GuardContext | undefined;
  const bound = [...values];
  const execute = async (): Promise<SqlResult<Record<string, unknown>>> => {
    const planned = await nativeProcurementReadPlan(kind, bound);
    if (planned.affected !== undefined) {
      return { results: [], success: true, meta: { changes: planned.affected, duration: 0 } };
    }
    return executeNativeRun<Record<string, unknown>>(context?.db ?? db, planned);
  };
  const descriptor = {
    __nativeWrite: true as const,
    kind,
    values: bound,
    withContext(next: GuardContext) { context = { ...context, ...next }; return descriptor; },
    bind(...extra: unknown[]) { bound.push(...extra); return descriptor; },
    run() { return execute(); },
    async first<T = Record<string, unknown>>(): Promise<T | null> {
      return ((await execute()).results[0] as T | undefined) ?? null;
    },
    async all<T = Record<string, unknown>>(): Promise<SqlResult<T>> {
      return (await execute()) as unknown as SqlResult<T>;
    },
    async raw<T = unknown[]>(): Promise<T[]> { return []; },
  };
  return descriptor as unknown as SqlStatement;
}
