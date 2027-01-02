import 'server-only';
import { randomUUID } from 'node:crypto';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { executeNativeAll, executeNativeFirst, executeNativeRun, nativeStatement } from '@erpx/platform-runtime-server/public/native-plan';
import type { SqlDatabase, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import { assertionPlan } from '@erpx/workflow-server/public/command-assertions';

/**
 * Strict client for the single native Organization owner-write axum router.
 * The SQL is owned by the Rust owner crate; this module sends only a typed
 * allow-listed kind, positional values and a command key. There is no TS SQL
 * copy, no fallback writer and no partial projection: an absent transport or
 * an invalid reply fails closed.
 */
type Settings = Readonly<{
  privateBaseUrl: string;
  timeoutMs: number;
  holdings: ReadonlyArray<Readonly<{ origin: string; holdingSlug: string; holdingId: string }>>;
}>;

type Reply = Readonly<{
  data?: Readonly<{ kind?: string; rows?: number | unknown[]; sql?: string; values?: unknown[] }>;
  error?: Readonly<{ code?: string; message?: string }>;
}>;

function configuration(): Settings {
  const raw = process.env.ERPX_NATIVE_ORGANIZATION_CONFIG;
  if (!raw) throw new ApiError(503, 'NATIVE_ORGANIZATION_UNAVAILABLE', 'The native Organization service is unavailable.');
  let value: unknown;
  try { value = JSON.parse(raw); }
  catch { throw new ApiError(503, 'NATIVE_ORGANIZATION_CONFIGURATION_INVALID', 'Organization transport is misconfigured.'); }
  if (!value || typeof value !== 'object' || Array.isArray(value)) throw new ApiError(503, 'NATIVE_ORGANIZATION_CONFIGURATION_INVALID', 'Organization transport is misconfigured.');
  const settings = value as Partial<Settings>;
  if (
    typeof settings.privateBaseUrl !== 'string' ||
    typeof settings.timeoutMs !== 'number' || !Number.isSafeInteger(settings.timeoutMs) ||
    settings.timeoutMs < 250 || settings.timeoutMs > 30000 ||
    !Array.isArray(settings.holdings) || settings.holdings.length < 1 || settings.holdings.length > 64
  )
    throw new ApiError(503, 'NATIVE_ORGANIZATION_CONFIGURATION_INVALID', 'Organization transport is misconfigured.');
  return settings as Settings;
}

function identifier(value: unknown): value is string {
  return typeof value === 'string' && value.length > 0 && [...value].length <= 200;
}

async function post(path: string, headers: Record<string, string>, body: unknown, timeoutMs: number): Promise<Reply> {
  let response: Response;
  try {
    response = await fetch(path, {
      method: 'POST',
      headers,
      body: JSON.stringify(body),
      cache: 'no-store',
      signal: AbortSignal.timeout(timeoutMs),
    });
  } catch {
    throw new ApiError(503, 'NATIVE_ORGANIZATION_UNAVAILABLE', 'The native Organization service is unavailable.');
  }
  const payload = await response.json().catch(() => null) as Reply | null;
  if (!response.ok || !payload?.data)
    throw new ApiError(
      response.status,
      payload?.error?.code ?? 'NATIVE_ORGANIZATION_FAILED',
      payload?.error?.message ?? 'The native Organization request failed.',
    );
  return payload;
}

function command(kind: string, values: unknown[], key: string, now: number, mode?: 'statement') {
  if (!identifier(kind) || values.length > 64 || (values.length < 1 && mode !== 'statement') || !identifier(key))
    throw new ApiError(422, 'ORGANIZATION_OWNER_WRITE_INVALID', 'Review the organization write request.');
  return mode === 'statement' ? { kind, values, now, key: undefined, mode } : { kind, values, now };
}

/** Company-keyed system write. Returns the authoritative owner SQL statement
 * in the caller's own transaction; used only where a cross-owner command must
 * keep the write in its existing unit. */
export async function nativeOrgStatement(
  db: SqlDatabase,
  companyId: string,
  kind: string,
  values: unknown[],
  key: string,
  now = Date.now(),
): Promise<SqlStatement> {
  if (!identifier(companyId))
    throw new ApiError(503, 'NATIVE_ORGANIZATION_AUTHORITY_INVALID', 'The native Organization authority is unavailable.');
  const config = configuration();
  const payload = await post(
    `${config.privateBaseUrl}/api/v1/companies/${encodeURIComponent(companyId)}/organization/owner-write`,
    {
      'content-type': 'application/json',
      'idempotency-key': key,
      'x-erpx-context-company': companyId,
    },
    command(kind, values, key, now, 'statement'),
    config.timeoutMs,
  );
  const data = payload.data!;
  if (typeof data.sql !== 'string' || !Array.isArray(data.values) || data.values.length > 64)
    throw new ApiError(503, 'NATIVE_ORGANIZATION_RESPONSE_INVALID', 'The native owner write was invalid.');
  return nativeStatement(db, { sql: data.sql, values: data.values });
}

/** Execute a read-only owner statement on the caller's unit (retired `all`
 * parity for the roster reads). The SQL is owned by the Rust owner crate; this
 * module sends only the typed kind and Company value. Read kinds are
 * `SELECT`-only by owner-crate unit test; permission checks stay in the
 * TypeScript application and transport never substitutes for the check. An
 * unconfigured or failing native service fails closed; it never reads locally.
 */
export async function nativeOrgAll<T = Record<string, unknown>>(
  db: SqlDatabase,
  companyId: string,
  kind: string,
  values: unknown[],
): Promise<T[]> {
  if (!identifier(companyId))
    throw new ApiError(503, 'NATIVE_ORGANIZATION_AUTHORITY_INVALID', 'The native Organization authority is unavailable.');
  const config = configuration();
  const key = randomUUID();
  const payload = await post(
    `${config.privateBaseUrl}/api/v1/companies/${encodeURIComponent(companyId)}/organization/owner-write`,
    {
      'content-type': 'application/json',
      'idempotency-key': key,
      'x-erpx-context-company': companyId,
    },
    command(kind, values, key, Date.now(), 'statement'),
    config.timeoutMs,
  );
  const data = payload.data!;
  if (typeof data.sql !== 'string' || !Array.isArray(data.values) || data.values.length > 64)
    throw new ApiError(503, 'NATIVE_ORGANIZATION_RESPONSE_INVALID', 'The native owner write was invalid.');
  return (await executeNativeAll<T>(db, { sql: data.sql, values: data.values })).results;
}

/** Execute a single-row read-only owner statement on the caller's unit
 * (retired `first` parity). Same fail-closed native contract as `nativeOrgAll`. */
export async function nativeOrgOne<T = Record<string, unknown>>(
  db: SqlDatabase,
  companyId: string,
  kind: string,
  values: unknown[],
): Promise<T | null> {
  if (!identifier(companyId))
    throw new ApiError(503, 'NATIVE_ORGANIZATION_AUTHORITY_INVALID', 'The native Organization authority is unavailable.');
  const config = configuration();
  const key = randomUUID();
  const payload = await post(
    `${config.privateBaseUrl}/api/v1/companies/${encodeURIComponent(companyId)}/organization/owner-write`,
    {
      'content-type': 'application/json',
      'idempotency-key': key,
      'x-erpx-context-company': companyId,
    },
    command(kind, values, key, Date.now(), 'statement'),
    config.timeoutMs,
  );
  const data = payload.data!;
  if (typeof data.sql !== 'string' || !Array.isArray(data.values) || data.values.length > 64)
    throw new ApiError(503, 'NATIVE_ORGANIZATION_RESPONSE_INVALID', 'The native owner statement was invalid.');
  return (await executeNativeFirst<T>(db, { sql: data.sql, values: data.values })) ?? null;
}

/** Return the authoritative owner SQL predicate and its positional values for
 * a deferred cross-owner assertion (an approval-route check). The caller never
 * supplies SQL text: the Rust owner registry selects the statement by typed
 * `kind`. The predicate is stored verbatim by the cross-owner workflow layer. */
export async function nativeOrgSql(
  companyId: string,
  kind: string,
  values: unknown[],
): Promise<{ query: string; args: (string | number | null)[] }> {
  if (!identifier(companyId))
    throw new ApiError(503, 'NATIVE_ORGANIZATION_AUTHORITY_INVALID', 'The native Organization authority is unavailable.');
  const config = configuration();
  const key = randomUUID();
  const payload = await post(
    `${config.privateBaseUrl}/api/v1/companies/${encodeURIComponent(companyId)}/organization/owner-write`,
    {
      'content-type': 'application/json',
      'idempotency-key': key,
      'x-erpx-context-company': companyId,
    },
    command(kind, values, key, Date.now(), 'statement'),
    config.timeoutMs,
  );
  const data = payload.data!;
  if (typeof data.sql !== 'string' || !Array.isArray(data.values) || data.values.length > 64 ||
      !data.values.every(v => v === null || typeof v === 'string' || typeof v === 'number'))
    throw new ApiError(503, 'NATIVE_ORGANIZATION_RESPONSE_INVALID', 'The native owner statement was invalid.');
  return { query: data.sql, args: data.values as (string | number | null)[] };
}

/** Plan one allow-listed caller-unit lock and return the authoritative owner
 * statement for the caller's already-open unit. The lock SQL and bind order
 * live in the Rust owner registry; the caller keeps its batch order. */
export async function nativeOrgLock(
  db: SqlDatabase,
  companyId: string,
  kind: string,
  values: readonly unknown[] = [],
): Promise<SqlStatement> {
  if (!/^org_lock_[a-z0-9_]{1,100}$/.test(kind))
    throw new ApiError(422, 'ORGANIZATION_LOCK_INVALID', 'Review the organization lock request.');
  const planned = await nativeOrgSql(companyId, kind, [...values]);
  return nativeStatement(db, { sql: planned.query, values: planned.args });
}

async function planUnbound(kind: string, values: readonly unknown[]): Promise<Readonly<{ sql: string; values: unknown[]; rows?: unknown[] }>> {
  const config = configuration();
  const key = randomUUID();
  const payload = await post(
    `${config.privateBaseUrl}/api/v1/organization/owner-write-plan`,
    { 'content-type': 'application/json', 'idempotency-key': key },
    { kind, values },
    config.timeoutMs,
  );
  const data = payload.data!;
  if (typeof data.sql !== 'string' || !Array.isArray(data.values) || data.values.length > 64)
    throw new ApiError(503, 'NATIVE_ORGANIZATION_RESPONSE_INVALID', 'The native owner statement was invalid.');
  if (data.rows !== undefined && (!Array.isArray(data.rows) || !data.rows.every(row => !!row && typeof row === 'object' && !Array.isArray(row))))
    throw new ApiError(503, 'NATIVE_ORGANIZATION_RESPONSE_INVALID', 'The native owner statement was invalid.');
  return Array.isArray(data.rows) ? { sql: data.sql, values: data.values, rows: data.rows } : { sql: data.sql, values: data.values };
}

/** Execute one allow-listed unbound system read on the caller's unit. The read
 * has no Company binding; the owner route returns only its fixed SQL. */
export async function nativeOrgUnboundAll<T = Record<string, unknown>>(
  db: SqlDatabase,
  kind: string,
  values: readonly unknown[] = [],
): Promise<T[]> {
  const planned = await planUnbound(kind, values);
  if (planned.rows) return planned.rows as T[];
  return (await executeNativeAll<T>(db, { sql: planned.sql, values: planned.values })).results;
}

/** Execute one allow-listed unbound system read and return its first row. */
export async function nativeOrgUnboundOne<T = Record<string, unknown>>(
  db: SqlDatabase,
  kind: string,
  values: readonly unknown[] = [],
): Promise<T | null> {
  const planned = await planUnbound(kind, values);
  if (planned.rows) return (planned.rows[0] as T | undefined) ?? null;
  return executeNativeFirst<T>(db, { sql: planned.sql, values: planned.values });
}

const DYNAMIC_KINDS = new Set([
  'org_guard_conversation_rollout_eng',
  'org_guard_conversation_rollout_built',
  'org_guard_executive_workspace_rollout_eng',
  'org_guard_executive_workspace_rollout_built',
]);

async function planDynamicGuard(
  companyId: string,
  kind: string,
  key: string,
  step: string,
  values: unknown[],
): Promise<{ sql: string; values: unknown[] }> {
  if (!identifier(companyId) || !identifier(key) || !identifier(step))
    throw new ApiError(422, 'ORGANIZATION_OWNER_WRITE_INVALID', 'Review the organization write request.');
  const config = configuration();
  const payload = await post(
    `${config.privateBaseUrl}/api/v1/companies/${encodeURIComponent(companyId)}/organization/owner-write`,
    {
      'content-type': 'application/json',
      'idempotency-key': randomUUID(),
      'x-erpx-context-company': companyId,
    },
    { kind, values, key, step, mode: 'assertion' },
    config.timeoutMs,
  );
  const data = payload.data!;
  if (typeof data.sql !== 'string' || !Array.isArray(data.values) || data.values.length > 64 ||
      !data.values.every(v => v === null || typeof v === 'string' || typeof v === 'number'))
    throw new ApiError(503, 'NATIVE_ORGANIZATION_RESPONSE_INVALID', 'The native owner statement was invalid.');
  return { sql: data.sql, values: data.values };
}

/** Plan one allow-listed caller-unit guard and hand it to the unchanged
 * Workflow assertion writer, which records the audit row and executes the
 * condition on the caller's open unit. The condition is selected by the Rust
 * owner registry; this bridge accepts no SQL from a caller. Caller-unit
 * flushes supply `{holdingId, companyId, userId, assignmentId, db, key, now}` through withContext;
 * forward it merged with the creation defaults to the Workflow assertion so
 * it executes on that unit. Without a caller context the creation defaults
 * are forwarded unchanged, as before (the Organization commit flush runs
 * descriptors via run() only). */
export function nativeOrgGuard(
  kind: string,
  key: string,
  step: string,
  values: unknown[],
  db: SqlDatabase,
  companyId: string,
): SqlStatement {
  const bound = [...values];
  let context: { holdingId?: string; companyId?: string; userId?: string; assignmentId?: string; db?: SqlDatabase; key?: string; now?: number } | undefined;
  const planStatement = async (): Promise<SqlStatement> => {
    const effectiveCompanyId = context?.companyId ?? companyId;
    const effectiveDb = context?.db ?? db;
    const effectiveKey = context?.key ?? key;
    if (DYNAMIC_KINDS.has(kind)) {
      const planned = await planDynamicGuard(effectiveCompanyId, kind, effectiveKey, step, bound);
      return nativeStatement(effectiveDb, { sql: planned.sql, values: planned.values });
    }
    const planned = await nativeOrgSql(effectiveCompanyId, kind, bound);
    return assertionPlan(effectiveDb, effectiveKey, step, { sql: planned.query, values: planned.args })
      .withContext({
        ...context,
        companyId: effectiveCompanyId,
        db: effectiveDb,
        key: effectiveKey,
        now: context?.now ?? Date.now(),
      })
      .planStatement();
  };
  const run = async () => {
    const effectiveCompanyId = context?.companyId ?? companyId;
    if (DYNAMIC_KINDS.has(kind)) {
      const planned = await planDynamicGuard(effectiveCompanyId, kind, context?.key ?? key, step, bound);
      return executeNativeRun(context?.db ?? db, { sql: planned.sql, values: planned.values });
    }
    const planned = await nativeOrgSql(effectiveCompanyId, kind, bound);
    const effectiveDb = context?.db ?? db;
    const effectiveKey = context?.key ?? key;
    return assertionPlan(effectiveDb, effectiveKey, step, { sql: planned.query, values: planned.args })
      .withContext({
        ...context,
        companyId: effectiveCompanyId,
        db: effectiveDb,
        key: effectiveKey,
        now: context?.now ?? Date.now(),
      })
      .run();
  };
  const descriptor = {
    __nativeWrite: true as const,
    withContext(next: { holdingId?: string; companyId?: string; userId?: string; assignmentId?: string; db?: SqlDatabase; key?: string; now?: number }) {
      context = { ...context, ...next };
      return descriptor;
    },
    bind(...extra: unknown[]) {
      bound.push(...extra);
      return descriptor;
    },
    planStatement,
    async run() { return run(); },
    async first<T = Record<string, unknown>>(): Promise<T | null> { await run(); return null; },
    async all<T = Record<string, unknown>>() { return run() as Promise<{ results: T[]; success: boolean; meta: { changes: number; duration: number } }>; },
    async raw<T = unknown[]>(): Promise<T[]> { return [] as T[]; },
  };
  return descriptor as unknown as SqlStatement;
}

/** Company-keyed system write executed by the native owner unit with receipt,
 * audit and outbox effects. */
export async function nativeOrgExecute(
  companyId: string,
  kind: string,
  values: unknown[],
  key: string,
  now = Date.now(),
): Promise<{ kind: string; rows: number }> {
  if (!identifier(companyId))
    throw new ApiError(503, 'NATIVE_ORGANIZATION_AUTHORITY_INVALID', 'The native Organization authority is unavailable.');
  const config = configuration();
  const payload = await post(
    `${config.privateBaseUrl}/api/v1/companies/${encodeURIComponent(companyId)}/organization/owner-write`,
    {
      'content-type': 'application/json',
      'idempotency-key': key,
      'x-erpx-context-company': companyId,
    },
    command(kind, values, key, now),
    config.timeoutMs,
  );
  const data = payload.data!;
  if (typeof data.kind !== 'string' || typeof data.rows !== 'number')
    throw new ApiError(503, 'NATIVE_ORGANIZATION_RESPONSE_INVALID', 'The native owner write was invalid.');
  return { kind: data.kind, rows: data.rows };
}
