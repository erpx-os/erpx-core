import 'server-only';
import { createHash } from 'node:crypto';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { nativeRequest } from '@erpx/platform-runtime-server/public/native-http';
import { executeNativeBatch, executeNativeRun, nativeStatement } from '@erpx/platform-runtime-server/public/native-plan';
import lockContract from './lock-plan-sources.json' with { type: 'json' };
import contract from './read-tail-fragments.json' with { type: 'json' };
import type { SqlDatabase, SqlResult, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';

/**
 * Strict owner transport for the mounted PMS `command-plan` read route.
 *
 * The axum owner plans the exact statement for a registered read kind; this
 * bridge emits no SQL, accepts no SQL from a caller, and executes the returned
 * statement on the caller's already-open unit so the read observes uncommitted
 * effects in the caller's serializable transaction. Read kinds carry no
 * receipt/audit/outbox ledger. Missing configuration or any configured failure
 * fails closed with no TypeScript fallback.
 */
type Holding = Readonly<{ origin: string; holdingSlug: string; holdingId: string }>;
type Settings = Readonly<{ privateBaseUrl: string; timeoutMs: number; holdings: readonly Holding[] }>;

/** Read-kind ids shared with the Rust read registry in `native_read_sql.rs`.
 * The retired zero-bind select
 * write-context kind and the guard kinds are literalized at their sole
 * call sites; the dynamic rollout kinds stay exported because they select
 * closed SQL branches from typed flags and module lists. */
/** Dynamic owner reads whose closed SQL branches are planned from typed flags,
 * a runtime module list or the compiled release artifact. */
export const PMS_RD_ROLLOUT_ENABLED = 'pms_rd_rollout_enabled';
export const PMS_RD_ROLLOUT_ENABLED_MODULES = 'pms_rd_rollout_enabled_modules';
export const PMS_RD_ROLLOUT_ACTIVE = 'pms_rd_rollout_active';

/** Sync bundled scheduled-feature fragment contract shared with the Rust
 * registry (`PMS_SCHEDULED_FEATURE_*` in `native_read_sql.rs`). The
 * synchronous `scheduledFeaturePredicate` consumers embed the rendered
 * fragment directly into their own SQL text, so no async plan call is
 * possible there; instead the PMS-owned fragment heads live here as data
 * with `{placeholder}` slots and callers validate their company expression,
 * module id and alias against the allow-list in `feature-availability.ts`
 * before filling. The Platform Administration-owned fragments (accepted
 * release predicate, engineering attestation predicate) are supplied as
 * typed fill values, never rebuilt here. */
export const PMS_SCHEDULED_FEATURE_CONTRACT = Object.freeze({
  exists: contract.pmsScheduledFeatureExists,
  engineeringWrap: contract.pmsScheduledFeatureEngWrap,
  activeRollout: contract.pmsScheduledActiveRollout,
});

/** Fill a bundled scheduled-feature fragment in a single pass so a fill
 * value containing placeholder-like text is never re-substituted. Every
 * slot in the template must be supplied; a leftover slot is a contract
 * breach and fails closed with the native-read unavailable error. */
export function fillScheduledFeatureFragment(template: string, fills: Readonly<Record<string, string>>): string {
  return template.replace(/\{([a-z]+)\}/g, (_slot, name: string) => {
    const value = fills[name];
    if (value === undefined) throw new ApiError(503, 'PMS_NATIVE_READ_UNAVAILABLE', 'The native PMS read service is unavailable.');
    return value;
  });
}

const unavailable = (): never => {
  throw new ApiError(503, 'PMS_NATIVE_READ_UNAVAILABLE', 'The native PMS read service is unavailable.');
};
const record = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === 'object' && !Array.isArray(v);
const identifier = (v: unknown): v is string =>
  typeof v === 'string' && v.length > 0 && v.length <= 200 &&
  // eslint-disable-next-line no-control-regex
  !/[\u0000-\u001f/?#\\]/.test(v);
const reservedPorts = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);

function configuration(): Settings {
  const raw = process.env.ERPX_NATIVE_PMS_CONFIG;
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
        typeof item.holdingId !== 'string' || !identifier(item.holdingId) ||
        !/^[a-z0-9_-]+$/.test(item.holdingSlug)) return unavailable();
    let origin: URL;
    try { origin = new URL(item.origin); } catch { return unavailable(); }
    if (origin.protocol !== 'https:' || item.origin !== origin.origin || origin.username || origin.password) return unavailable();
    return { origin: item.origin, holdingSlug: item.holdingSlug, holdingId: item.holdingId };
  });
  if (holdings.length < 1 || holdings.length > 64) return unavailable();
  return { privateBaseUrl: base.origin, timeoutMs: value.timeoutMs, holdings };
}

type Planned = Readonly<{ sql: string; values: unknown[] }>;
/** Caller-unit context for the PMS guard descriptors. Execution runs directly
 * on `context.db` (required — there is no creation db and no inner Workflow
 * descriptor); `key` overrides the plan idempotency key. `companyId`, `now`
 * and `holdingId` are accepted for flush-contract uniformity but unused: the
 * plan route is Holding-scoped by configuration. */
type GuardContext = { holdingId?: string; db?: SqlDatabase; companyId?: string; key?: string; now?: number };
type PmsGuard = SqlStatement & {
  readonly __nativeWrite: true;
  withContext(next: GuardContext): PmsGuard;
};

/** Plan an owner read or guard in Rust. Only the allow-listed kind and
 * routing-scoped values cross the wire; no SQL is accepted from a caller. */
async function plan(
  kind: string,
  values: readonly unknown[],
  operation?: string,
  suppliedKey?: string,
  route: 'command-plan' | 'lock-plan' = 'command-plan',
): Promise<Planned> {
  const config = configuration();
  const holding = config.holdings[0]!;
  const key = suppliedKey ?? 'pms-read-' + createHash('sha256').update(kind).update('\u0000').update(JSON.stringify(values)).digest('hex').slice(0, 32);
  const url = new URL(`/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/pms/${route}`, config.privateBaseUrl);
  let response: Response;
  try {
    response = await nativeRequest(
      url,
      {
        method: 'POST',
        headers: {
          host: new URL(holding.origin).host,
          origin: holding.origin,
          'content-type': 'application/json',
          accept: 'application/json',
          'cache-control': 'no-cache',
          'idempotency-key': key,
        },
        body: JSON.stringify({ kind, values, ...(operation ? { operation } : {}) }),
      },
      config.timeoutMs,
    );
  } catch { return unavailable(); }
  if (response.status !== 200) {
    void response.body?.cancel().catch(() => undefined);
    const payload = await response.json().catch((): unknown => null);
    const err = record(payload) ? (payload as { error?: { code?: string; message?: string } }).error : undefined;
    if (response.status >= 400 && response.status < 500) {
      throw new ApiError(response.status, err?.code ?? 'PMS_NATIVE_READ_FAILED', err?.message ?? 'The native PMS read was rejected.');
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
export async function nativePmsReadAll<T>(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
): Promise<SqlResult<T>> {
  const planned = await plan(kind, values);
  const results = await executeNativeBatch<T>(db, [planned]);
  return results[0] ?? { results: [], success: true, meta: { changes: 0, duration: 0 } };
}

/** Run a single-row owner read and return its first row (or null). */
export async function nativePmsReadFirst<T>(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
): Promise<T | null> {
  const result = await nativePmsReadAll<T>(kind, values, db);
  return result.results[0] ?? null;
}

/** Plan a fixed owner lock in Rust and prepare it for the caller's open unit.
 * The caller batches or runs the returned statements in order; the lock still
 * covers the caller's transaction. */
async function nativePmsLock(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
): Promise<SqlStatement[]> {
  if (!/^pms_lock_[a-z0-9_]{1,100}$/.test(kind)) return unavailable();
  return [nativeStatement(db, await plan(kind, values, undefined, undefined, 'lock-plan'))];
}

/** Plan and run a fixed owner lock with `.first()` semantics on the caller unit. */
export async function nativePmsLockFirst<T>(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
): Promise<T | null> {
  const [statement] = await nativePmsLock(kind, values, db);
  return statement!.first<T>();
}

/** Plan and run a fixed owner lock with `.run()` semantics on the caller unit. */
export async function nativePmsLockRun<T = Record<string, unknown>>(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
): Promise<SqlResult<T>> {
  const [statement] = await nativePmsLock(kind, values, db);
  return statement!.run<T>();
}

/** Prepare one allow-listed lock from the owner JSON contract synchronously.
 * Cross-owner callers batch these statements with their own; Rust binds the same
 * bytes through `PMS_LOCK_PLAN_SOURCES_JSON`, and no caller SQL is accepted. */
export function nativePmsLockStatement(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
): SqlStatement {
  const sql = (lockContract as Readonly<Record<string, string>>)[kind];
  if (!sql || (sql.match(/\?/g) ?? []).length !== values.length) return unavailable();
  return nativeStatement(db, { sql, values });
}

/** Plan one owner guard condition and run its assertion insert on the caller's
 * open unit. The condition is selected by the Rust allow-list; this bridge
 * accepts no SQL from a caller and has no TypeScript fallback. */
export function nativePmsGuard(
  kind: string,
  key: string,
  step: string,
  values: readonly unknown[],
): PmsGuard {
  const context: GuardContext = {};
  let bound = [...values];
  const run = async (): Promise<SqlResult> => {
    if (!context.db) return unavailable();
    return executeNativeRun(context.db, await plan(kind, bound, step, context.key ?? key));
  };
  const descriptor: PmsGuard = {
    __nativeWrite: true,
    withContext(next: GuardContext) { Object.assign(context, next); return descriptor; },
    bind(...extra: unknown[]) { bound = [...bound, ...extra]; return descriptor; },
    async run<T = Record<string, unknown>>() { return await run() as SqlResult<T>; },
    async first<T = Record<string, unknown>>(): Promise<T | null> { await run(); return null; },
    async all<T = Record<string, unknown>>() { const result = await run(); return { ...result, results: [] as T[] }; },
    async raw<T = unknown[]>() { await run(); return [] as T[]; },
  };
  return descriptor;
}

const FEATURE_GUARD_KINDS = new Set(['pms_guard_feature_rollout_built', 'pms_guard_feature_rollout_eng', 'pms_guard_feature_isolated_eng']);

/** Plan one dynamic feature guard in Rust and run its assertion insert on
 * the caller's open unit. The command id and step travel as the first two
 * planned values (the dynamic planner returns the plain insert); an
 * engineering fragment, when present, is the trailing value and is
 * re-validated/reconstructed by the Rust planner. This bridge accepts no
 * SQL from a caller and has no TypeScript fallback. */
export function nativePmsFeatureGuard(
  kind: string,
  key: string,
  step: string,
  values: readonly unknown[],
): PmsGuard {
  if (!FEATURE_GUARD_KINDS.has(kind)) return unavailable();
  const context: GuardContext = {};
  let bound = [...values];
  const run = async (): Promise<SqlResult> => {
    if (!context.db) return unavailable();
    const effectiveKey = context.key ?? key;
    return executeNativeRun(context.db, await plan(kind, [effectiveKey, step, ...bound], step, effectiveKey));
  };
  const descriptor: PmsGuard = {
    __nativeWrite: true,
    withContext(next: GuardContext) { Object.assign(context, next); return descriptor; },
    bind(...extra: unknown[]) { bound = [...bound, ...extra]; return descriptor; },
    async run<T = Record<string, unknown>>() { return await run() as SqlResult<T>; },
    async first<T = Record<string, unknown>>(): Promise<T | null> { await run(); return null; },
    async all<T = Record<string, unknown>>() { const result = await run(); return { ...result, results: [] as T[] }; },
    async raw<T = unknown[]>() { await run(); return [] as T[]; },
  };
  return descriptor;
}
