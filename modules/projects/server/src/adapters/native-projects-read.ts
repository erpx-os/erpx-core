import 'server-only';
import { createHash } from 'node:crypto';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { nativeRequest } from '@erpx/platform-runtime-server/public/native-http';
import { executeNativeAll, executeNativeFirst, executeNativeRun, nativeStatement } from '@erpx/platform-runtime-server/public/native-plan';
import type { SqlDatabase, SqlResult, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import { assertion } from '@erpx/workflow-server/public/command-assertions';

/**
 * Strict owner transport for the native Projects `command-plan` read route.
 *
 * The axum owner plans the exact statement for a registered read, guard or
 * lock kind; this bridge emits no SQL, accepts no SQL from a caller, and
 * executes the returned statement on the caller's already-open unit so the
 * read observes uncommitted effects and the lock keeps the caller's order and
 * scope. Read kinds carry no receipt/audit/outbox ledger. Missing configuration
 * or any configured failure fails closed with no TypeScript fallback.
 */
type Holding = Readonly<{ host: string; origin: string; holdingSlug: string; holdingId: string }>;
type Settings = Readonly<{ privateBaseUrl: string; timeoutMs: number; holdings: readonly Holding[] }>;



const unavailable = (): never => {
  throw new ApiError(503, 'PROJECTS_NATIVE_READ_UNAVAILABLE', 'The native Projects read service is unavailable.');
};
const record = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === 'object' && !Array.isArray(value);
const text = (value: unknown, max = 4096): value is string =>
  typeof value === 'string' && new TextEncoder().encode(value).length <= max;
const reservedPorts = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);

function configuration(): Settings {
  const raw = process.env.ERPX_NATIVE_PROJECTS_CONFIG;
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
        typeof item.holdingId !== 'string') return unavailable();
    let origin: URL;
    try { origin = new URL(item.origin); } catch { return unavailable(); }
    if (origin.protocol !== 'https:' || item.origin !== origin.origin || origin.username || origin.password ||
        !/^[a-z0-9_-]+$/.test(item.holdingSlug) || !text(item.holdingId, 200)) return unavailable();
    const host = typeof item.host === 'string' && item.host.length > 0 ? item.host : origin.host;
    return { host, origin: item.origin, holdingSlug: item.holdingSlug, holdingId: item.holdingId };
  });
  if (holdings.length < 1 || holdings.length > 64) return unavailable();
  return { privateBaseUrl: base.origin, timeoutMs: value.timeoutMs, holdings };
}

type Planned = Readonly<{ sql: string; values: readonly unknown[] }>;

type Send = (url: URL, init: Parameters<typeof nativeRequest>[1], timeoutMs: number) => Promise<Response>;
let send: Send = nativeRequest;

/** Test seam mirroring the finance bridge: unit suites inject the planner
 * transport so fragment fetches resolve to their byte oracles by kind. */
export function setNativeProjectReadTransportForTest(next: Send): void {
  send = next;
}

export type NativeProjectActor = Readonly<{ companyId?: string; userId?: string; assignmentId?: string; role?: string }>;

/** Ask the owner to plan one statement; only the typed kind and positional
 * values cross the wire. The reply is validated to carry exactly one owner
 * statement. */
async function plan(kind: string, values: readonly unknown[], actor?: NativeProjectActor): Promise<Planned> {
  const config = configuration();
  const holding = config.holdings[0]!;
  const key = 'projects-read-' + createHash('sha256').update(kind).update('\u0000').update(JSON.stringify(values)).digest('hex').slice(0, 32);
  const url = new URL(`/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/projects/command-plan`, config.privateBaseUrl);
  let response: Response;
  try {
    response = await send(url, {
      method: 'POST',
      headers: {
        host: holding.host,
        origin: holding.origin,
        'content-type': 'application/json',
        accept: 'application/json',
        'cache-control': 'no-cache',
        'idempotency-key': key,
        ...(actor?.companyId ? { 'x-erpx-context-company': actor.companyId } : {}),
        ...(actor?.userId ? { 'x-erpx-context-user': actor.userId } : {}),
        ...(actor?.assignmentId ? { 'x-erpx-context-assignment': actor.assignmentId } : {}),
        ...(actor?.role ? { 'x-erpx-context-role': actor.role } : {}),
      },
      body: JSON.stringify({ kind, values, now: Date.now() }),
    }, config.timeoutMs);
  } catch { return unavailable(); }
  if (response.status !== 200) {
    void response.body?.cancel().catch(() => undefined);
    const payload = await response.json().catch((): unknown => null);
    const err = record(payload) ? (payload as { error?: { code?: string; message?: string } }).error : undefined;
    if (response.status >= 400 && response.status < 500) {
      throw new ApiError(response.status, err?.code ?? 'PROJECTS_NATIVE_READ_FAILED', err?.message ?? 'The native Projects read was rejected.');
    }
    return unavailable();
  }
  const payload = await response.json().catch((): unknown => null);
  const statements = record(payload) ? (payload as { data?: { statements?: unknown } }).data?.statements : undefined;
  if (!Array.isArray(statements) || statements.length !== 1) return unavailable();
  const statement = statements[0];
  if (!record(statement) || !text(statement.sql, 16384) || !Array.isArray(statement.values)) return unavailable();
  return { sql: statement.sql, values: statement.values };
}

/** Plan an owner read in Rust and run it on the caller's open unit. Pure read:
 * the kind selects the SQL; only routing-scoped values cross the wire. */
export async function nativeProjectReadAll<T>(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
  actor?: NativeProjectActor,
): Promise<SqlResult<T>> {
  return executeNativeAll<T>(db, await plan(kind, values, actor));
}

/** Run a single-row owner read and return its first row (or null). The retired
 * TypeScript `.first()` executed the same statement on the caller's unit and
 * took the first row; the native plan is executed the same way. */
export async function nativeProjectReadFirst<T>(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
  actor?: NativeProjectActor,
): Promise<T | null> {
  return executeNativeFirst<T>(db, await plan(kind, values, actor));
}

/** Plan a fixed caller-unit lock in Rust and prepare it on the caller's open
 * unit. The caller batches or runs the returned statement, preserving lock
 * order, transaction scope and result shape. */
export async function nativeProjectLock(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
  actor?: NativeProjectActor,
): Promise<SqlStatement> {
  if (!/^projects_lock_[a-z0-9_]{1,100}$/.test(kind)) return unavailable();
  return nativeStatement(db, await plan(kind, values, actor));
}

/**
 * Plan one owner guard condition and hand it to the unchanged Workflow
 * assertion path on the caller's open unit. The condition is selected by the
 * Rust allow-list; this bridge accepts no SQL from a caller.
 */
export function nativeProjectGuard(
  kind: string,
  key: string,
  step: string,
  values: readonly unknown[],
  db: SqlDatabase,
  companyId: string,
  actor?: NativeProjectActor,
): SqlStatement {
  const bound = [...values];
  const context: { companyId?: string; now?: number; actor?: NativeProjectActor; db?: SqlDatabase; userId?: string; assignmentId?: string } = {};
  const guardActor = (): NativeProjectActor | undefined =>
    context.actor ?? actor ?? (context.userId ? { companyId: context.companyId ?? companyId, userId: context.userId, assignmentId: context.assignmentId } : undefined);
  const run = async (): Promise<SqlResult<Record<string, unknown>>> => {
    const planned = await plan(kind, bound, guardActor());
    const condition = planned.sql;
    const effect = assertion(db, key, step, condition, planned.values as (string | number | null)[]);
    return effect
      .withContext({ db: context.db ?? db, companyId: context.companyId ?? companyId, userId: context.userId ?? context.actor?.userId, assignmentId: context.assignmentId ?? context.actor?.assignmentId, key, now: context.now ?? Date.now() })
      .run();
  };
  const descriptor = {
    __nativeWrite: true as const,
    withContext(next: { companyId?: string; now?: number; actor?: NativeProjectActor; db?: SqlDatabase; userId?: string; assignmentId?: string }) {
      Object.assign(context, next);
      return descriptor;
    },
    bind(...extra: unknown[]) {
      bound.push(...extra);
      return descriptor;
    },
    async planStatement() {
      const planned = await plan(kind, bound, guardActor());
      const effect = assertion(db, key, step, planned.sql, planned.values as (string | number | null)[]);
      return effect
        .withContext({ db: context.db ?? db, companyId: context.companyId ?? companyId, userId: context.userId ?? context.actor?.userId, assignmentId: context.assignmentId ?? context.actor?.assignmentId, key, now: context.now ?? Date.now() })
        .planStatement();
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

/** Plan one owner read and return its exact statement for callers that also
 * hand the statement to a derived-source reader (the executive metric
 * sources contract); the caller executes it on its own open unit. */
export async function nativeProjectReadPlan(kind: string, values: readonly unknown[], actor?: NativeProjectActor): Promise<Planned> {
  return plan(kind, values, actor);
}

const fragmentCache = new Map<string, Promise<string>>();

/** Fetch the exact text of one allow-listed zero-bind fragment kind for a
 * trusted caller to compose into its own statement. Unknown kinds fail
 * closed; no SQL is sent to the owner and no TypeScript fallback remains. */
export function nativeProjectFragment(kind: string, actor?: NativeProjectActor): Promise<string> {
  if (!/^projects_rd_[a-z0-9_]{1,120}$/.test(kind)) return Promise.reject(unavailableError());
  let text = fragmentCache.get(kind);
  if (!text) {
    text = plan(kind, [], actor).then((planned) => planned.sql);
    text.catch(() => fragmentCache.delete(kind));
    fragmentCache.set(kind, text);
  }
  return text;
}

function unavailableError(): InstanceType<typeof ApiError> {
  return new ApiError(503, 'PROJECTS_NATIVE_READ_UNAVAILABLE', 'The native Projects read service is unavailable.');
}


/** One owner-planned caller-unit write descriptor. Planning happens at
 * execution time (through the route's write branch) so a retained synchronous
 * repository contract can still hand the descriptor to its native effect
 * runner on the caller's open unit; no SQL is composed here and row counts
 * stay unchecked exactly as the retired literal's batch semantics. */
export function nativeProjectWriteStatement(
  db: SqlDatabase,
  kind: string,
  values: readonly unknown[],
  actor?: NativeProjectActor,
): SqlStatement {
  if (!/^projects_write_[a-z0-9_]{1,100}$/.test(kind)) return unavailable();
  let context: { db?: SqlDatabase; key?: string; companyId?: string; now?: number; actor?: NativeProjectActor } | undefined;
  const bound = [...values];
  const execute = async (): Promise<SqlResult<Record<string, unknown>>> => {
    const planned = await plan(kind, bound, context?.actor ?? actor);
    return executeNativeRun<Record<string, unknown>>(context?.db ?? db, planned);
  };
  const descriptor = {
    __nativeWrite: true as const,
    kind,
    withContext(next: { db?: SqlDatabase; key?: string; companyId?: string; now?: number; actor?: NativeProjectActor }) { context = { ...context, ...next }; return descriptor; },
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
