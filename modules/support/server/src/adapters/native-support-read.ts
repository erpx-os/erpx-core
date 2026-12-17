import 'server-only';
import { createHash } from 'node:crypto';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { assertionPlan } from '@erpx/workflow-server/public/command-assertions';
import { executeNativeBatch, nativeStatement } from '@erpx/platform-runtime-server/public/native-plan';
import type { SqlDatabase, SqlResult, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';

/**
 * Strict owner transport for the native Support `command-plan` read route.
 *
 * The axum owner plans the exact statement for a registered read kind; this
 * bridge emits no SQL, accepts no SQL from a caller, and executes the returned
 * statement on the caller's already-open unit so the read observes uncommitted
 * effects in the caller's serializable transaction. Read kinds carry no
 * receipt/audit/outbox ledger. Missing configuration or any configured failure
 * fails closed with no TypeScript fallback. Caller-unit plan transport is
 * the permanent contract for reads, guards and locks in this bridge: the
 * reply shape check, the single planned forward, and the command bridge
 * discriminator stay classified by role in the terminal pin, and pool
 * execution stays held outside this slice pending per-caller audits.
 */
type Holding = Readonly<{ origin: string; holdingSlug: string; holdingId: string; companyId: string }>;
type Settings = Readonly<{ privateBaseUrl: string; timeoutMs: number; holdings: readonly Holding[] }>;

const unavailable = (): never => {
  throw new ApiError(503, 'SUPPORT_NATIVE_READ_UNAVAILABLE', 'The native Support read service is unavailable.');
};
const record = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === 'object' && !Array.isArray(v);
const identifier = (v: unknown): v is string => typeof v === 'string' && v.length > 0 && [...v].length <= 200;
const reservedPorts = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);

function configuration(): Settings {
  const raw = process.env.ERPX_NATIVE_SUPPORT_PLAN_CONFIG;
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

type PlannedSupportRead = {
  sql: string;
  values: readonly unknown[];
  rows?: readonly Record<string, unknown>[];
  guardSatisfied?: boolean;
  locked?: boolean;
};

async function plan(
  kind: string,
  values: readonly unknown[],
  guard = false,
  route: 'command-plan' | 'lock-plan' = 'command-plan',
): Promise<{ plan: PlannedSupportRead }> {
  const config = configuration();
  const holding = config.holdings[0]!;
  const key = (route === 'lock-plan' ? 'sup-lock-' : 'sup-read-') + createHash('sha256').update(kind).update('\u0000').update(JSON.stringify(values)).digest('hex').slice(0, 32);
  const url = new URL(`/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/support/${route}`, config.privateBaseUrl);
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
      throw new ApiError(response.status, err?.code ?? 'SUPPORT_NATIVE_READ_FAILED', err?.message ?? 'The native Support read was rejected.');
    }
    return unavailable();
  }
  const payload = await response.json().catch((): unknown => null);
  const data = record(payload) ? (payload as { data?: { statements?: unknown; rows?: unknown; guardSatisfied?: unknown; locked?: unknown } }).data : undefined;
  if (!record(data)) return unavailable();
  const statements = data.statements;
  if (!Array.isArray(statements) || statements.length !== 1) return unavailable();
  const statement = statements[0];
  if (!record(statement) || typeof statement.sql !== 'string' || !Array.isArray(statement.values)) return unavailable();
  if (guard && statement.guard !== true) return unavailable();
  const rows = data.rows;
  if (rows !== undefined && (!Array.isArray(rows) || rows.length > 5000 || !rows.every(record))) return unavailable();
  const guardSatisfied = data.guardSatisfied;
  if (guardSatisfied !== undefined && typeof guardSatisfied !== 'boolean') return unavailable();
  const locked = data.locked;
  if (locked !== undefined && typeof locked !== 'boolean') return unavailable();
  return {
    plan: {
      sql: statement.sql,
      values: statement.values,
      ...(rows === undefined ? {} : { rows: rows as readonly Record<string, unknown>[] }),
      ...(guardSatisfied === undefined ? {} : { guardSatisfied: guardSatisfied as boolean }),
      ...(locked === undefined ? {} : { locked: locked as boolean }),
    },
  };
}

async function planAndRun<T>(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
): Promise<{ plan: PlannedSupportRead; result: SqlResult<T> }> {
  const { plan: planned } = await plan(kind, values);
  const results = await executeNativeBatch<T>(db, [planned]);
  return {
    plan: planned,
    result: results[0] ?? { results: [], success: true, meta: { changes: 0, duration: 0 } },
  };
}

/** Plan an owner read in Rust and run it on the caller's open unit. Pure read:
 * the kind selects the SQL; only routing-scoped values cross the wire. */
export async function nativeSupportReadAll<T>(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
): Promise<SqlResult<T>> {
  return (await planAndRun<T>(kind, values, db)).result;
}

/** Single-row form of the strict native read. The kind selects the SQL; only
 * routing-scoped values cross the wire and no SQL fallback remains. */
export async function nativeSupportReadFirst<T>(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
): Promise<T | null> {
  return (await planAndRun<T>(kind, values, db)).result.results[0] ?? null;
}

/** Plan a fixed caller-unit lock in Rust and prepare it for the caller's open
 * unit. The caller batches the returned statements, preserving lock order. */
export async function nativeSupportLock(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
): Promise<SqlStatement[]> {
  const { plan: planned } = await plan(kind, values, false, 'lock-plan');
  return [nativeStatement(db, planned)];
}

/** Plan one owner guard condition and hand it to the unchanged Workflow
 * assertion path on the caller's open unit. The condition is selected by the
 * Rust allow-list; this bridge accepts no SQL from a caller and keeps no
 * TypeScript guard mirror. */
export async function nativeSupportGuard(
  kind: string,
  key: string,
  step: string,
  values: readonly unknown[],
  db: SqlDatabase,
): Promise<SqlStatement> {
  const { plan: planned } = await plan(kind, values, true);
  return assertionPlan(db, key, step, planned);
}

/** Synchronous caller-unit guard descriptor for command builders that must
 * return fixed statement arrays. The owner guard is planned on first execution
 * on the caller's open unit; no SQL is composed in TypeScript. Caller-unit
 * flushes supply `{holdingId, companyId, db, key, now}` through withContext;
 * forward it merged with the creation defaults to the Workflow assertion so
 * it executes on that unit. Without a caller context the inner descriptor is
 * left untouched, preserving the prior fallback exactly. */
export function nativeSupportGuardEffect(
  kind: string,
  key: string,
  step: string,
  values: readonly unknown[],
  db: SqlDatabase,
): SqlStatement {
  let context: { holdingId?: string; companyId?: string; db?: SqlDatabase; key?: string; now?: number } | undefined;
  const bound = [...values];
  const execute = async (): Promise<SqlResult> => {
    const { plan: planned } = await plan(kind, bound, true);
    const guard = assertionPlan(context?.db ?? db, context?.key ?? key, step, planned);
    if (!context) return guard.run();
    return guard.withContext({
      ...context,
      db: context.db ?? db,
      key: context.key ?? key,
      now: context.now ?? Date.now(),
    }).run();
  };
  const descriptor = {
    __nativeWrite: true as const,
    kind,
    values: bound,
    bind(...extra: unknown[]) { bound.push(...extra); return descriptor; },
    withContext(next: { holdingId?: string; companyId?: string; db?: SqlDatabase; key?: string; now?: number }) { context = { ...context, ...next }; return descriptor; },
    run() { return execute(); },
    async first() { await execute(); return null; },
    async all() { return execute() as unknown as SqlResult; },
    async raw() { return [] as unknown[]; },
  };
  return descriptor as unknown as SqlStatement;
}

/** Fetch an owner-planned guard condition without binding a caller key. The
 * caller composes the unchanged Workflow assertion synchronously on its own
 * unit, so a snapshot factory can return fixed statement arrays. */
export async function nativeSupportGuardPlan(
  kind: string,
  values: readonly unknown[],
): Promise<{ sql: string; values: readonly unknown[] }> {
  const { plan: planned } = await plan(kind, values, true);
  return planned;
}

/** Same strict native plan, narrowed for the bounded executive metric source
 * drill-down: returns only the routing-scoped values and the executed results.
 * The planned statement text stays inside the bridge and runs on the caller's
 * open unit; it still originates only in the native registry, and no SQL is
 * accepted from the caller. */
export async function nativeSupportReadPlan<T>(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
): Promise<{ values: readonly unknown[]; results: T[] }> {
  const { plan, result } = await planAndRun<T>(kind, values, db);
  return { values: plan.values, results: result.results };
}

const MAX_EVENT_ROWS = 5000;
const eventRow = (value: unknown): Record<string, unknown> => {
  if (
    !record(value) || typeof value.id !== 'string' || !value.id ||
    typeof value.version !== 'number' || !Number.isSafeInteger(value.version) || value.version < 1 ||
    typeof value.action !== 'string' || !value.action
  ) return unavailable();
  return value;
};

/**
 * Strict fail-closed transport for the mounted native Support event-history
 * GET routes. The axum owner executes the `support_ticket_events` /
 * `support_incident_events` row query and returns the complete immutable row
 * projection. This bridge carries no SQL, accepts no SQL from a caller and
 * never falls back to the plan/execute bridge or a TypeScript reader: missing
 * or invalid configuration, an unregistered Holding/caller, a bad selector, a
 * transport failure or a malformed reply fails closed with 503.
 */
export async function nativeSupportEventHistory<T = Record<string, unknown>>(
  actor: WorkContext,
  kind: 'ticket' | 'incident',
  id: string,
): Promise<T[]> {
  const config = configuration();
  const holding = config.holdings.find(
    h => h.holdingSlug === actor.holdingSlug && h.holdingId === actor.holdingId,
  );
  if (!holding || typeof id !== 'string' || !id || [...id].length > 200 || /[\u0000-\u001f\u007f]/.test(id)) {
    throw new ApiError(422, 'SUPPORT_EVENT_HISTORY_RECORD_INVALID', 'Choose one bounded Support record.');
  }
  const owner = kind === 'ticket' ? 'tickets' : 'incidents';
  const path = `/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/support/${owner}/${encodeURIComponent(id)}/events`;
  const url = new URL(path, config.privateBaseUrl);
  let response: Response;
  try {
    response = await fetch(url, {
      method: 'GET',
      headers: {
        host: new URL(holding.origin).host,
        origin: holding.origin,
        accept: 'application/json',
        'cache-control': 'no-cache',
        'x-erpx-context-company': holding.companyId,
        'x-erpx-context-holding': holding.holdingId,
      },
      cache: 'no-store',
      redirect: 'error',
      signal: AbortSignal.timeout(config.timeoutMs),
    });
  } catch { return unavailable(); }
  if (response.status >= 400 && response.status < 500) {
    void response.body?.cancel().catch(() => undefined);
    const payload = await response.json().catch((): unknown => null);
    const err = record(payload) ? (payload as { error?: { code?: string; message?: string } }).error : undefined;
    throw new ApiError(
      response.status,
      err?.code ?? 'SUPPORT_NATIVE_HISTORY_FAILED',
      err?.message ?? 'The native Support history read was rejected.',
    );
  }
  if (
    response.status !== 200 ||
    response.headers.get('content-type')?.split(';')[0]?.trim() !== 'application/json'
  ) {
    void response.body?.cancel().catch(() => undefined);
    return unavailable();
  }
  const payload: unknown = await response.json().catch((): unknown => null);
  if (!record(payload) || !Array.isArray(payload.data) || payload.data.length > MAX_EVENT_ROWS) {
    return unavailable();
  }
  return payload.data.map(value => eventRow(value) as T);
}
