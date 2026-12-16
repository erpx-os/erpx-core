import 'server-only';
import { createHash } from 'node:crypto';
import { assertionPlan } from '@erpx/workflow-server/public/command-assertions';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { executeNativePlan, executeNativeRun } from '@erpx/platform-runtime-server/public/native-plan';
import type { SqlDatabase, SqlResult, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';

/**
 * Strict owner transport for the native Legal read-plan route.
 *
 * The axum owner resolves one closed read, guard or write kind against its
 * frozen registries and returns one exact statement. This bridge emits no
 * query text, accepts none from a caller, and runs the returned statement on
 * the caller's already-open unit so reads observe uncommitted effects in the
 * caller's transaction. Missing configuration or any configured failure
 * fails closed with no TypeScript fallback. Guards and writes keep the
 * deferred-descriptor shape: planning happens at execution time, so a
 * synchronous repository contract can stage the descriptor and hand it to
 * its native effect runner on the caller's open unit.
 */
type Holding = Readonly<{ origin: string; holdingSlug: string; holdingId?: string }>;
type Settings = Readonly<{ base: string; timeoutMs: number; holdings: readonly Holding[] }>;
type Planned = Readonly<{ sql: string; values: readonly (string | number | boolean | null)[] }>;
type Route = 'read' | 'guard' | 'write';

const PATHS: Record<Route, string> = { read: 'read-plan', guard: 'guard-plan', write: 'write-plan' };
const MAX_VALUES = 64;
const MAX_KIND = 120;
const MAX_SQL = 256 * 1024;
const MAX_BIND = 1_100_000;

const unavailable = (): never => {
  throw new ApiError(503, 'LEGAL_NATIVE_READ_UNAVAILABLE', 'The native Legal read service is unavailable.');
};
const misconfigured = (): never => {
  throw new ApiError(503, 'LEGAL_NATIVE_READ_CONFIG_INVALID', 'The native Legal read transport is misconfigured.');
};
function invalid(): never {
  throw new ApiError(500, 'NATIVE_LEGAL_READ_PLAN_INVALID', 'The native Legal read plan was invalid.');
}
const record = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === 'object' && !Array.isArray(v);
const reservedPorts = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);

function configuration(): Settings {
  const raw = process.env.ERPX_NATIVE_LEGAL_READ_CONFIG ?? process.env.ERPX_NATIVE_LEGAL_CONFIG;
  if (raw === undefined) return unavailable();
  let value: unknown;
  try { value = JSON.parse(raw); } catch { return misconfigured(); }
  if (!record(value) || typeof value.privateBaseUrl !== 'string' || !Array.isArray(value.holdings)) return misconfigured();
  if (typeof value.timeoutMs !== 'number' || !Number.isSafeInteger(value.timeoutMs) || value.timeoutMs < 250 || value.timeoutMs > 30_000) return misconfigured();
  let base: URL;
  try { base = new URL(value.privateBaseUrl); } catch { return misconfigured(); }
  const port = Number(base.port);
  if (
    base.protocol !== 'http:' || !['127.0.0.1', '[::1]'].includes(base.hostname) || !base.port ||
    reservedPorts.has(port) || (port >= 3200 && port <= 3299) || base.username || base.password ||
    value.privateBaseUrl !== base.origin
  ) return misconfigured();
  const holdings = value.holdings.map((item: unknown): Holding => {
    if (!record(item) || typeof item.origin !== 'string' || typeof item.holdingSlug !== 'string') return misconfigured();
    if (item.holdingId !== undefined && typeof item.holdingId !== 'string') return misconfigured();
    let origin: URL;
    try { origin = new URL(item.origin); } catch { return misconfigured(); }
    if (origin.protocol !== 'https:' || item.origin !== origin.origin || origin.username || origin.password ||
        !/^[a-z0-9_-]{1,128}$/.test(item.holdingSlug)) return misconfigured();
    return { origin: item.origin, holdingSlug: item.holdingSlug, holdingId: item.holdingId as string | undefined };
  });
  if (holdings.length < 1 || holdings.length > 64) return misconfigured();
  return { base: base.origin, timeoutMs: value.timeoutMs, holdings };
}

function bindsValid(values: readonly (string | number | boolean | null)[]): boolean {
  if (values.length > MAX_VALUES) return false;
  for (const value of values) {
    if (value === null || typeof value === 'boolean') continue;
    if (typeof value === 'string') {
      if (value.length > MAX_BIND) return false;
    } else if (!Number.isSafeInteger(value) || value < 0) return false;
  }
  return true;
}

async function planRoute(route: Route, kind: string, values: readonly (string | number | boolean | null)[]): Promise<Planned> {
  if (typeof kind !== 'string' || !kind.length || kind.length > MAX_KIND || !bindsValid(values)) invalid();
  const config = configuration();
  const holding = config.holdings[0]!;
  const key = `leg-${route}-` + createHash('sha256').update(kind).update('\u0000').update(JSON.stringify(values)).digest('hex').slice(0, 32);
  const url = new URL(`/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/legal/${PATHS[route]}`, config.base);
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
      },
      body: JSON.stringify({ kind, values }),
      cache: 'no-store',
      redirect: 'error',
      signal: AbortSignal.timeout(config.timeoutMs),
    });
  } catch { return unavailable(); }
  if (response.status !== 200) {
    const payload: unknown = await response.json().catch((): unknown => null);
    const err = record(payload) && record(payload.error) ? payload.error : undefined;
    if (response.status >= 400 && response.status < 500) {
      throw new ApiError(
        response.status,
        typeof err?.code === 'string' ? err.code : 'LEGAL_NATIVE_READ_FAILED',
        typeof err?.message === 'string' ? err.message : 'The native Legal read was rejected.',
      );
    }
    return unavailable();
  }
  const payload: unknown = await response.json().catch((): unknown => null);
  const data = record(payload) && record(payload.data) ? payload.data : undefined;
  const statement = data && record(data.statement) ? data.statement : undefined;
  if (!data || data.kind !== kind || !statement || typeof statement.sql !== 'string') return unavailable();
  const sql = statement.sql;
  if (sql.length > MAX_SQL) return unavailable();
  const valuesOut = statement.values;
  if (!Array.isArray(valuesOut) || valuesOut.length !== sql.split('?').length - 1) return unavailable();
  if (!valuesOut.every((v) => v === null || typeof v === 'string' || typeof v === 'boolean' || (typeof v === 'number' && Number.isSafeInteger(v) && v >= 0))) return unavailable();
  return { sql, values: valuesOut as readonly (string | number | boolean | null)[] };
}

/** Plan one allow-listed Legal statement on the owner and return its exact
 * SQL + stripped binds (for callers that also hand the statement to a
 * derived-source reader, e.g. the executive metric drilldown). */
export async function nativeLegalPlannedStatement(
  kind: string,
  values: readonly (string | number | null)[],
): Promise<Readonly<{ sql: string; values: readonly (string | number | null)[] }>> {
  const planned = await planRoute('read', kind, values);
  return { sql: planned.sql, values: planned.values as readonly (string | number | null)[] };
}

/** Plan on the owner, then execute one allow-listed fixed Legal read on the
 * caller's open unit. */
export async function nativeLegalReadAll<T>(
  kind: string,
  values: readonly (string | number | null)[],
  db: SqlDatabase,
): Promise<SqlResult<T>> {
  const planned = await planRoute('read', kind, values);
  const [result] = await executeNativePlan<T>(db, [{ sql: planned.sql, values: planned.values as readonly (string | number | null)[] }]);
  return result ?? { results: [], success: true, meta: { changes: 0, duration: 0 } };
}

/** Execute one fixed Legal read and return its single row, or null. */
export async function nativeLegalReadFirst<T>(
  kind: string,
  values: readonly (string | number | null)[],
  db: SqlDatabase,
): Promise<T | null> {
  return (await nativeLegalReadAll<T>(kind, values, db)).results[0] ?? null;
}

type GuardContext = Readonly<{ db?: SqlDatabase; key?: string; companyId?: string; now?: number; holdingId?: string }>;

/** Plan one allow-listed caller-unit guard and hand it to the unchanged
 * Workflow assertion writer, which records the audit row and executes the
 * condition on the caller's open unit. Planning is deferred to execution
 * (mirrors the Collaboration guard): the synchronous descriptor stages the
 * kind and binds, and `run()` plans on the owner first. */
export function nativeLegalGuard(
  kind: string,
  key: string,
  step: string,
  values: readonly (string | number | null)[],
  db: SqlDatabase,
): SqlStatement {
  if (typeof kind !== 'string' || !kind.length || kind.length > MAX_KIND || !bindsValid(values)) invalid();
  let context: GuardContext | undefined;
  const bound: (string | number | boolean | null)[] = [...values];
  const execute = async (): Promise<SqlResult<Record<string, unknown>>> => {
    const planned = await planRoute('guard', kind, bound);
    const guard = assertionPlan(context?.db ?? db, context?.key ?? key, step, {
      sql: planned.sql,
      values: planned.values as readonly unknown[],
    }) as SqlStatement & { withContext?: (next: GuardContext) => SqlStatement };
    if (!context) return guard.run();
    return (guard.withContext ? guard.withContext({ ...context, db: context.db ?? db, key: context.key ?? key }) : guard).run();
  };
  const descriptor = {
    __nativeGuard: true as const,
    kind,
    withContext(next: GuardContext) { context = { ...context, ...next }; return descriptor; },
    bind(...extra: (string | number | boolean | null)[]) { bound.push(...extra); return descriptor; },
    run() { return execute(); },
    async first<T = Record<string, unknown>>(): Promise<T | null> { await execute(); return null; },
    async all<T = Record<string, unknown>>(): Promise<SqlResult<T>> { return (await execute()) as unknown as SqlResult<T>; },
    async raw<T = unknown[]>(): Promise<T[]> { return [] as T[]; },
  };
  return descriptor as unknown as SqlStatement;
}

/** One owner-planned caller-unit write descriptor (mirrors the Projects
 * separate-writes precedent). Planning happens at execution time so a
 * retained synchronous repository contract can still hand the descriptor to
 * its native effect runner on the caller's open unit; no SQL is composed
 * here, the descriptor carries no `.sql` string, and row counts stay
 * unchecked exactly as the retired literal's batch semantics. */
export function nativeLegalWriteStatement(
  db: SqlDatabase,
  kind: string,
  values: readonly (string | number | null)[],
): SqlStatement {
  if (!/^legal_write_[a-z0-9_]{1,100}$/.test(kind)) invalid();
  const bound: (string | number | boolean | null)[] = [...values];
  const execute = async (): Promise<SqlResult<Record<string, unknown>>> => {
    const planned = await planRoute('write', kind, bound);
    return executeNativeRun<Record<string, unknown>>(db, { sql: planned.sql, values: planned.values as readonly (string | number | null)[] });
  };
  const descriptor = {
    __nativeWrite: true as const,
    kind,
    bind(...extra: (string | number | boolean | null)[]) { bound.push(...extra); return descriptor; },
    run() { return execute(); },
    async first<T = Record<string, unknown>>(): Promise<T | null> {
      return ((await execute()).results[0] as T | undefined) ?? null;
    },
    async all<T = Record<string, unknown>>(): Promise<SqlResult<T>> {
      return (await execute()) as unknown as SqlResult<T>;
    },
    async raw<T = unknown[]>(): Promise<T[]> { return [] as T[]; },
  };
  return descriptor as unknown as SqlStatement;
}
