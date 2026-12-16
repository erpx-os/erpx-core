import 'server-only';
import { createHash } from 'node:crypto';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { assertionPlan } from '@erpx/workflow-server/public/command-assertions';
import { executeNativeBatch } from '@erpx/platform-runtime-server/public/native-plan';
import { nativeRequest } from '@erpx/platform-runtime-server/public/native-http';
import type { SqlDatabase, SqlResult, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';

/**
 * Strict owner transport for the native Operations `command-plan` read route.
 *
 * The axum owner plans the exact statement for a registered read kind; this
 * bridge emits no SQL, accepts no SQL from a caller, and executes the returned
 * statement on the caller's already-open unit so the read observes uncommitted
 * effects in the caller's serializable transaction. Read kinds carry no
 * receipt/audit/outbox ledger. Missing configuration or any configured failure
 * fails closed with no TypeScript fallback. Planning uses `nativeRequest`
 * (node:http): Node `fetch` forbids overriding `Host`, so a fetch would silently
 * reach the PDA loopback boundary as loopback instead of the exact Holding target.
 */
type Holding = Readonly<{ origin: string; holdingSlug: string; holdingId: string; companyId: string }>;
type Settings = Readonly<{ privateBaseUrl: string; timeoutMs: number; holdings: readonly Holding[] }>;

const unavailable = (): never => {
  throw new ApiError(503, 'OPERATIONS_NATIVE_READ_UNAVAILABLE', 'The native Operations read service is unavailable.');
};
const record = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === 'object' && !Array.isArray(v);
const identifier = (v: unknown): v is string => typeof v === 'string' && v.length > 0 && new TextEncoder().encode(v).length <= 200;
const reservedPorts = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);

function configuration(): Settings {
  const raw = process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG;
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

type Planned = { sql: string; values: unknown[] };

/** Ask the owner to plan one read; only the typed kind and routing values cross
 * the wire. The reply is validated to carry exactly one owner statement. */
async function plan(kind: string, values: readonly unknown[], runtimePredicate?: string, runtimePrefix?: string, runtimeScheduled?: string): Promise<Planned> {
  const config = configuration();
  const holding = config.holdings[0]!;
  const key = 'ops-read-' + createHash('sha256').update(kind).update('\u0000').update(JSON.stringify(values)).update('\u0000').update(runtimePredicate ?? '').update('\u0000').update(runtimePrefix ?? '').update('\u0000').update(runtimeScheduled ?? '').digest('hex').slice(0, 32);
  const url = new URL(`/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/operations/command-plan`, config.privateBaseUrl);
  let response: Response;
  try {
    response = await nativeRequest(url, {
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
      body: JSON.stringify({ kind, values, now: Date.now(), ...(runtimePredicate !== undefined ? { runtimePredicate } : {}), ...(runtimePrefix !== undefined ? { runtimePrefix, runtimeScheduled } : {}) }),
    }, config.timeoutMs);
  } catch { return unavailable(); }
  if (response.status !== 200) {
    const payload = await response.json().catch((): unknown => null);
    const err = record(payload) ? (payload as { error?: { code?: string; message?: string } }).error : undefined;
    if (response.status >= 400 && response.status < 500) {
      throw new ApiError(response.status, err?.code ?? 'OPERATIONS_NATIVE_READ_FAILED', err?.message ?? 'The native Operations read was rejected.');
    }
    return unavailable();
  }
  const payload = await response.json().catch((): unknown => null);
  const statements = record(payload) ? (payload as { data?: { statements?: unknown } }).data?.statements : undefined;
  if (!Array.isArray(statements) || statements.length !== 1) return unavailable();
  const statement = statements[0];
  if (!record(statement) || typeof statement.sql !== 'string' || !Array.isArray(statement.values)) return unavailable();
  return { sql: statement.sql, values: statement.values };
}

/** Plan an owner read in Rust and run it on the caller's open unit. Pure read:
 * the kind selects the SQL; only routing-scoped values cross the wire. */
export async function nativeOperationsReadAll<T>(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
): Promise<SqlResult<T>> {
  const planned = await plan(kind, values);
  const results = await executeNativeBatch<T>(db, [planned]);
  return results[0] ?? { results: [], success: true, meta: { changes: 0, duration: 0 } };
}

/** Return the owner-planned SQL text for a trusted server caller to compose into
 * its own statement. Used only for correlated fragments that cannot execute
 * standalone; the SQL is selected by the Rust allow-list, never by the caller. */
export async function nativeOperationsReadSql(
  kind: string,
  values: readonly unknown[] = [],
): Promise<Planned> {
  return plan(kind, values);
}

/** Plan a fragment read: the Rust owner splices the validated runtime
 * predicate (an already-computed owner where clause) into its fixed
 * template at the registered marker. Guards mirror the Collaboration
 * notification planner — the fragment must be non-empty and carry no `;` —
 * and the owner revalidates before splicing; binds stay in caller order
 * (template binds, then fragment binds). */
export async function nativeOperationsFragmentReadSql(
  kind: string,
  values: readonly unknown[],
  runtimePredicate: string,
): Promise<Planned> {
  if (!runtimePredicate || runtimePredicate.includes(';')) return unavailable();
  return plan(kind, values, runtimePredicate);
}

/** Run a single-row owner read and return its first row (or null). The retired
 * TypeScript `.first()` ran the same statement on the caller's unit and took
 * the first row; the native plan is executed the same way. */
export async function nativeOperationsReadFirst<T>(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
): Promise<T | null> {
  const result = await nativeOperationsReadAll<T>(kind, values, db);
  return result.results[0] ?? null;
}

type GuardContext = Readonly<{ holdingId?: string; companyId?: string; db?: SqlDatabase; key?: string; now?: number }>;

/** Plan one allow-listed Operations guard and hand it to the Workflow
 * assertion writer on the caller's open unit. Planning is deferred until the
 * descriptor runs so retained synchronous owner guard ports keep their shape;
 * no guard SQL is composed in TypeScript. Caller-unit flushes supply
 * `{holdingId, companyId, db, key, now}` through withContext; forward it
 * merged with the creation defaults to the Workflow assertion so it executes
 * on that unit. Without a caller context the inner descriptor is left
 * untouched, preserving the prior fallback exactly. */
export function nativeOperationsGuard(
  db: SqlDatabase,
  key: string,
  step: string,
  kind: string,
  values: readonly unknown[],
): SqlStatement {
  let context: GuardContext | undefined;
  const execute = async (): Promise<SqlResult<Record<string, unknown>>> => {
    const statement = await plan(kind, values);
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
    withContext(next: GuardContext) {
      context = { ...context, ...next };
      return descriptor;
    },
    bind() {
      return descriptor;
    },
    run() {
      return execute();
    },
    async first<T>() {
      await execute();
      return null as T | null;
    },
    async all<T>() {
      await execute();
      return { results: [] as T[], success: true, meta: { changes: 0, duration: 0 } } as SqlResult<T>;
    },
    async raw<T>() {
      return [] as T[];
    },
  };
  return descriptor as unknown as SqlStatement;
}

/** Plan one allow-listed Operations fragment guard and hand it to the
 *  Workflow assertion writer on the caller's open unit. The Rust owner
 *  splices the validated runtime predicate (an already-computed owner
 *  where clause) into its fixed template at the registered marker;
 *  planning is deferred until the descriptor runs, exactly as
 *  `nativeOperationsGuard`. Unsafe fragments fail closed. */
export function nativeOperationsFragmentGuard(
  db: SqlDatabase,
  key: string,
  step: string,
  kind: string,
  values: readonly unknown[],
  runtimePredicate: string,
): SqlStatement {
  let context: GuardContext | undefined;
  const execute = async (): Promise<SqlResult<Record<string, unknown>>> => {
    if (!runtimePredicate || runtimePredicate.includes(';')) return unavailable();
    const statement = await plan(kind, values, runtimePredicate);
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
    withContext(next: GuardContext) {
      context = { ...context, ...next };
      return descriptor;
    },
    bind() {
      return descriptor;
    },
    run() {
      return execute();
    },
    async first<T>() {
      await execute();
      return null as T | null;
    },
    async all<T>() {
      await execute();
      return { results: [] as T[], success: true, meta: { changes: 0, duration: 0 } } as SqlResult<T>;
    },
    async raw<T>() {
      return [] as T[];
    },
  };
  return descriptor as unknown as SqlStatement;
}

/** Plan a fragment read and run it on the caller's open unit. Reuses the
 * fragment plumbing above (`nativeOperationsFragmentReadSql`): the Rust
 * owner splices the validated runtime predicate into its fixed template at
 * the registered marker, and the returned binds stay in caller order
 * (template binds before and after the marker, fragment binds at the
 * marker), exactly as the caller composed them. */
export async function nativeOperationsFragmentReadAll<T>(
  kind: string,
  values: readonly unknown[],
  runtimePredicate: string,
  db: SqlDatabase,
): Promise<SqlResult<T>> {
  const planned = await nativeOperationsFragmentReadSql(kind, values, runtimePredicate);
  const results = await executeNativeBatch<T>(db, [planned]);
  return results[0] ?? { results: [], success: true, meta: { changes: 0, duration: 0 } };
}

/** Run a single-row fragment read and return its first row (or null). */
export async function nativeOperationsFragmentReadFirst<T>(
  kind: string,
  values: readonly unknown[],
  runtimePredicate: string,
  db: SqlDatabase,
): Promise<T | null> {
  const result = await nativeOperationsFragmentReadAll<T>(kind, values, runtimePredicate, db);
  return result.results[0] ?? null;
}

