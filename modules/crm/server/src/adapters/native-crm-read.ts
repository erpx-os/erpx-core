import 'server-only';
import { createHash } from 'node:crypto';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { executeNativeBatch, nativeStatement } from '@erpx/platform-runtime-server/public/native-plan';
import { assertionPlan } from '@erpx/workflow-server/public/command-assertions';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import type { SqlDatabase, SqlResult, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';

/**
 * Strict owner transport for the native CRM `command-plan` read route.
 *
 * The axum owner plans the exact statement for a registered read or guard kind;
 * this bridge emits no SQL, accepts no SQL from a caller, and executes the
 * returned statement on the caller's already-open unit so the read observes
 * uncommitted effects in the caller's serializable transaction. Read kinds
 * carry no receipt/audit/outbox ledger. Missing configuration or any configured
 * failure fails closed with no TypeScript fallback.
 */
type Holding = Readonly<{ origin: string; holdingSlug: string; holdingId: string; companyId: string }>;
type Settings = Readonly<{ privateBaseUrl: string; timeoutMs: number; holdings: readonly Holding[] }>;

const unavailable = (): never => {
  throw new ApiError(503, 'CRM_NATIVE_READ_UNAVAILABLE', 'The native CRM read service is unavailable.');
};
const record = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === 'object' && !Array.isArray(v);
const identifier = (v: unknown): v is string => typeof v === 'string' && v.length > 0 && new TextEncoder().encode(v).length <= 200;
const reservedPorts = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);

function configuration(): Settings {
  const raw = process.env.ERPX_NATIVE_CRM_CONFIG;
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

/** Plan an owner statement (read, guard condition or lock) in Rust. Only the
 * kind and routing-scoped values cross the wire; no caller SQL is accepted. */
async function plan(kind: string, values: readonly unknown[], route: 'command-plan' | 'lock-plan' = 'command-plan'): Promise<Readonly<{ sql: string; values: readonly unknown[] }>> {
  const config = configuration();
  const holding = config.holdings[0]!;
  const key = (route === 'lock-plan' ? 'crm-lock-' : 'crm-read-') + createHash('sha256').update(kind).update('\u0000').update(JSON.stringify(values)).digest('hex').slice(0, 32);
  const url = new URL(`/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/crm/${route}`, config.privateBaseUrl);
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
      throw new ApiError(response.status, err?.code ?? 'CRM_NATIVE_READ_FAILED', err?.message ?? 'The native CRM read was rejected.');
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
export async function nativeCrmReadAll<T>(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
): Promise<SqlResult<T>> {
  const planned = await plan(kind, values);
  const results = await executeNativeBatch<T>(db, [planned]);
  return results[0] ?? { results: [], success: true, meta: { changes: 0, duration: 0 } };
}

/** Run a single-row owner read and return its first row (or null). */
export async function nativeCrmReadFirst<T>(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
): Promise<T | null> {
  const result = await nativeCrmReadAll<T>(kind, values, db);
  return result.results[0] ?? null;
}

/** Plan a fixed caller-unit lock in Rust and prepare it for the caller's open
 * unit. The caller batches the returned statement, preserving lock order. */
export async function nativeCrmLock(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
): Promise<SqlStatement[]> {
  if (!/^crm_lock_[a-z0-9_]{1,100}$/.test(kind) || values.length > 64) return unavailable();
  return [nativeStatement(db, await plan(kind, values, 'lock-plan'))];
}

/**
 * Plan one owner guard condition and hand it to the unchanged Workflow
 * assertion path on the caller's open unit. The condition is selected by the
 * Rust allow-list; this bridge accepts no SQL from a caller.
 */
export function nativeCrmGuard(
  kind: string,
  key: string,
  step: string,
  values: readonly unknown[],
  db: SqlDatabase,
  companyId: string,
): SqlStatement {
  const bound = [...values];
  const context: { companyId?: string; now?: number } = {};
  const run = async (): Promise<SqlResult<Record<string, unknown>>> => {
    const planned = await plan(kind, bound);
    const effect = assertionPlan(db, key, step, planned);
    return effect
      .withContext({ db, companyId: context.companyId ?? companyId, key, now: context.now ?? Date.now() })
      .run();
  };
  const descriptor = {
    __nativeWrite: true as const,
    withContext(next: { companyId?: string; now?: number }) {
      Object.assign(context, next);
      return descriptor;
    },
    bind(...extra: unknown[]) {
      bound.push(...extra);
      return descriptor;
    },
    async run() { return run(); },
    async first<T = Record<string, unknown>>(): Promise<T | null> { await run(); return null; },
    async all<T = Record<string, unknown>>(): Promise<SqlResult<T>> {
      const result = await run();
      return result as unknown as SqlResult<T>;
    },
    async raw<T = unknown[]>(): Promise<T[]> { return [] as T[]; },
  };
  return descriptor as unknown as SqlStatement;
}

/** Plan an owner read in Rust without executing it. The caller runs the
 * planned statement on its own open unit and may hand the planned SQL text
 * and values to a contract that re-derives a drilldown from the same text
 * (executive metric sources); no caller SQL is accepted. */
export async function nativeCrmReadPlan(
  kind: string,
  values: readonly unknown[],
): Promise<Readonly<{ sql: string; values: readonly unknown[] }>> {
  return plan(kind, values);
}

/** One owner-planned caller-unit write descriptor. Planning happens at
 * execution time (through the route's write branch) so a retained synchronous
 * attachment contract can still hand the descriptor to its native effect
 * runner on the caller's open unit; no SQL is composed here and row counts
 * stay unchecked exactly as the retired literal's batch semantics. */
export function nativeCrmWriteStatement(
  db: SqlDatabase,
  kind: string,
  values: readonly unknown[],
): SqlStatement {
  if (!/^crm_write_[a-z0-9_]{1,100}$/.test(kind)) return unavailable();
  let context: { db?: SqlDatabase; key?: string; companyId?: string; now?: number } | undefined;
  const bound = [...values];
  const execute = async (): Promise<SqlResult<Record<string, unknown>>> => {
    const planned = await plan(kind, bound);
    const results = await executeNativeBatch<Record<string, unknown>>(context?.db ?? db, [planned]);
    return results[0] ?? { results: [], success: true, meta: { changes: 0, duration: 0 } };
  };
  const descriptor = {
    __nativeWrite: true as const,
    kind,
    withContext(next: { db?: SqlDatabase; key?: string; companyId?: string; now?: number }) { context = { ...context, ...next }; return descriptor; },
    bind(...extra: unknown[]) { bound.push(...extra); return descriptor; },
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

/** Current-authority lock and guard descriptors in producer order: the
 * workflow context and assignment-version pair (only with a live authority),
 * then the IAM current-authority guard and the conditional HR appointment
 * guard. Step names and bind arrays are copied verbatim from the retired
 * workflow and IAM producers; the caller appends its assertion-clear write. */
export async function crmCurrentAuthorityGuards(
  db: SqlDatabase,
  actor: WorkContext,
  key: string,
  companyId: string,
): Promise<SqlStatement[]> {
  const guards: SqlStatement[] = [];
  if (actor.authority) {
    guards.push(...await nativeCrmLock('crm_lock_workflow_active_context', [actor.authority.sessionId, actor.companyId], db));
    guards.push(nativeCrmGuard('crm_guard_workflow_context', key, 'work-context', [actor.authority.sessionId, actor.companyId, actor.userId, actor.assignmentId, actor.authority.revision, actor.authority.assignmentVersion], db, companyId));
    guards.push(...await nativeCrmLock('crm_lock_assignment_share', [actor.assignmentId], db));
    guards.push(nativeCrmGuard('crm_guard_workflow_assignment_version', key, 'assignment-version', [actor.assignmentId, actor.authority.assignmentVersion, actor.userId, actor.role, actor.companyId, actor.branchId, actor.departmentId], db, companyId));
  }
  const iam = actor.iam;
  guards.push(nativeCrmGuard('crm_guard_iam_current_authority', key, 'iam-current-authority', [actor.authority?.sessionId ?? null, actor.companyId, actor.userId, iam?.queuedAssignmentVersion ?? null, actor.assignmentId, iam?.queuedAssignmentVersion ?? null, actor.assignmentId, actor.companyId, actor.userId, iam?.identityVersion ?? null, iam?.identityVersion ?? null, iam?.emergencyUntil ?? null, iam?.emergencyUntil ?? null, iam?.identityVersion ?? null, actor.companyId, actor.userId, iam?.identityVersion ?? null, actor.role, actor.companyId, iam?.roleRevision ?? null, iam?.roleRevision ?? null], db, companyId));
  if (iam?.hrAppointmentVersion !== undefined) guards.push(nativeCrmGuard('crm_guard_hr_appointment', key, 'hr-appointment-current', [actor.companyId, actor.companyId, iam.hrAppointmentVersion, actor.userId], db, companyId));
  return guards;
}
