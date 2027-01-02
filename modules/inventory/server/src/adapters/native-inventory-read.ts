import 'server-only';
import { createHash } from 'node:crypto';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { nativeStatement } from '@erpx/platform-runtime-server/public/native-plan';
import type { SqlDatabase, SqlResult, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';

/**
 * Strict owner transport for the native Inventory `command-plan` read route.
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
  throw new ApiError(503, 'INVENTORY_NATIVE_READ_UNAVAILABLE', 'The native Inventory read service is unavailable.');
};
const record = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === 'object' && !Array.isArray(v);
const reservedPorts = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);
const transitGuardKinds = new Set(['inventory_guard_attachment_owner_transit', 'inventory_guard_transit_file_owner', 'inventory_guard_transit_authority']);
const transitParentGuardKind = 'inventory_guard_attachment_owner_transfers_transit_parent';

export type InventoryActor = Readonly<{
  userId: string;
  assignmentId: string;
  companyId: string;
  branchId?: string | null;
  authority?: Readonly<{ revision: number; assignmentVersion: number }>;
  iam?: Readonly<{ permissions: readonly string[] }>;
  permissions?: readonly string[];
  modules?: readonly string[];
}>;

const actorId = (value: unknown): value is string =>
  typeof value === 'string' && value !== 'system' && /^[A-Za-z0-9\-_.:+]{1,200}$/.test(value);
const headerList = (value: readonly string[] | undefined, required: string): string[] | undefined => {
  if (!value || value.length < 1 || !value.includes(required)) return undefined;
  if (value.some((item) => !actorId(item))) return undefined;
  return value.join(',').length <= 8192 ? [...value] : undefined;
};
function trustedActor(actor: InventoryActor | undefined, companyId: string, required: readonly string[]): Readonly<{ userId: string; assignmentId: string; branchId?: string; revision: number; assignmentVersion: number; permissions: readonly string[]; modules: readonly string[] }> | undefined {
  if (!actor || actor.companyId !== companyId || !actorId(actor.userId) || !actorId(actor.assignmentId)) return undefined;
  const authority = actor.authority;
  if (!authority || !Number.isSafeInteger(authority.revision) || authority.revision < 1 || !Number.isSafeInteger(authority.assignmentVersion) || authority.assignmentVersion < 1) return undefined;
  let branchId: string | undefined;
  if (actor.branchId !== null && actor.branchId !== undefined) {
    if (!actorId(actor.branchId)) return undefined;
    branchId = actor.branchId;
  }
  const source = actor.iam?.permissions ?? actor.permissions;
  if (!source || required.some((permission) => !source.includes(permission))) return undefined;
  const permissions = headerList(source, required[0]!);
  const modules = headerList(actor.modules, 'inventory');
  if (!permissions || !modules) return undefined;
  return { userId: actor.userId, assignmentId: actor.assignmentId, branchId, revision: authority.revision, assignmentVersion: authority.assignmentVersion, permissions, modules };
}
function selectHolding(config: Settings, actor: InventoryActor): Holding {
  if (!actorId(actor?.companyId)) return unavailable();
  const matches = config.holdings.filter((item) => item.companyId === actor.companyId);
  if (matches.length === 0) throw new ApiError(503, 'INVENTORY_ACTOR_COMPANY_UNRESOLVED', 'The native Inventory read service is unavailable.');
  if (matches.length !== 1) return unavailable();
  const holding = matches[0]!;
  if (!actorId(holding.holdingId)) return unavailable();
  return holding;
}

function configuration(): Settings {
  const raw = process.env.ERPX_NATIVE_INVENTORY_CONFIG;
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

/** Plan one owner statement route in Rust and prepare it for the caller's open
 * unit. The kind selects the SQL; only routing-scoped values cross the wire.
 * Reads, guards and locks share this single prepare site. */
async function nativeInventoryStatements(
  route: 'command-plan' | 'guard-plan' | 'lock-plan',
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
  context?: Readonly<{ operation?: string; key?: string }>,
  actor?: InventoryActor,
  linkedTransitId?: string,
  linkedTransitVersion?: number,
): Promise<SqlStatement[]> {
  const config = configuration();
  const holding = actor === undefined ? config.holdings[0]! : selectHolding(config, actor);
  const transitGuard = route === 'guard-plan' && transitGuardKinds.has(kind);
  const parentGuard = route === 'guard-plan' && kind === transitParentGuardKind && linkedTransitId !== undefined && actorId(linkedTransitId) && linkedTransitVersion !== undefined && Number.isSafeInteger(linkedTransitVersion) && linkedTransitVersion >= 1;
  const boundValues = parentGuard ? [...values, linkedTransitId, linkedTransitVersion, actor?.branchId ?? null, actor?.branchId ?? null, actor?.assignmentId, actor?.userId, actor?.authority?.assignmentVersion] : values;
  if (route === 'guard-plan' && kind === transitParentGuardKind && !parentGuard) return unavailable();
  const required = transitGuard || parentGuard ? ['inventory.read', 'inventory.prepare'] : [route === 'guard-plan' || kind.startsWith('inventory_write_') ? 'inventory.write' : 'inventory.read'];
  const trusted = actor === undefined ? undefined : trustedActor(actor, holding.companyId, required);
  if (actor !== undefined && !trusted) return unavailable();
  if (transitGuard && !trusted) return unavailable();
  if (parentGuard && !trusted) return unavailable();
  const key = context?.key ?? 'inv-read-' + createHash('sha256').update(kind).update('\u0000').update(JSON.stringify(boundValues)).digest('hex').slice(0, 32);
  const url = actor === undefined
    ? new URL(`/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/inventory/${route}`, config.privateBaseUrl)
    : new URL(`/api/v1/companies/${encodeURIComponent(holding.companyId)}/inventory/${route}`, config.privateBaseUrl);
  const headers: Record<string, string> = {
    host: new URL(holding.origin).host,
    origin: holding.origin,
    'content-type': 'application/json',
    accept: 'application/json',
    'cache-control': 'no-cache',
    'idempotency-key': key,
    'x-erpx-context-company': holding.companyId,
  };
  if (trusted) {
    headers['x-erpx-context-user'] = trusted.userId;
    headers['x-erpx-context-assignment'] = trusted.assignmentId;
    headers['x-erpx-context-revision'] = String(trusted.revision);
    headers['x-erpx-context-assignment-version'] = String(trusted.assignmentVersion);
    if (trusted.branchId) headers['x-erpx-context-branch'] = trusted.branchId;
    headers['x-erpx-context-permissions'] = trusted.permissions.join(',');
    headers['x-erpx-context-modules'] = trusted.modules.join(',');
  }
  let response: Response;
  try {
    response = await fetch(url, {
      method: 'POST',
      headers,
      body: JSON.stringify({ kind, values: boundValues, now: Date.now(), ...(context?.operation ? { operation: context.operation } : {}) }),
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
      throw new ApiError(response.status, err?.code ?? 'INVENTORY_NATIVE_READ_FAILED', err?.message ?? 'The native Inventory read was rejected.');
    }
    return unavailable();
  }
  const payload = await response.json().catch((): unknown => null);
  const statements = record(payload) ? (payload as { data?: { statements?: unknown } }).data?.statements : undefined;
  if (!Array.isArray(statements) || statements.length !== 1) return unavailable();
  return statements.map((statement: unknown) => {
    if (!record(statement) || typeof statement.sql !== 'string' || !Array.isArray(statement.values)) return unavailable();
    return nativeStatement(db, { sql: statement.sql, values: statement.values });
  });
}

/** Plan an owner read in Rust and run it on the caller's open unit. Pure read:
 * the kind selects the SQL; only routing-scoped values cross the wire. */
export async function nativeInventoryReadAll<T>(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
  actor?: InventoryActor,
): Promise<SqlResult<T>> {
  const results = await db.batch<T>(await nativeInventoryStatements('command-plan', kind, values, db, undefined, actor));
  return results[0] ?? { results: [], success: true, meta: { changes: 0, duration: 0 } };
}

/** Plan a fixed caller-unit lock in Rust and prepare it for the caller's open
 * unit. The caller batches the returned statement, preserving lock order. */
export async function nativeInventoryLock(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
  actor?: InventoryActor,
): Promise<SqlStatement[]> {
  if (!/^inventory_lock_[a-z0-9_]{1,100}$/.test(kind)) return unavailable();
  return nativeInventoryStatements('lock-plan', kind, values, db, undefined, actor);
}

/** Plan and run a fixed caller-unit command assertion on the caller's unit. */
async function nativeInventoryGuardEffect<T>(
  kind: string,
  key: string,
  step: string,
  values: readonly unknown[],
  db: SqlDatabase,
  actor?: InventoryActor,
  linkedTransitId?: string,
  linkedTransitVersion?: number,
): Promise<SqlResult<T>> {
  const parentLinked = kind === transitParentGuardKind && linkedTransitId !== undefined && actorId(linkedTransitId) && linkedTransitVersion !== undefined && Number.isSafeInteger(linkedTransitVersion) && linkedTransitVersion >= 1 ? linkedTransitId : undefined;
  const results = await db.batch<T>(await nativeInventoryStatements('guard-plan', kind, values, db, { operation: step, key }, transitGuardKinds.has(kind) || parentLinked !== undefined ? actor : undefined, parentLinked, parentLinked !== undefined ? linkedTransitVersion : undefined));
  return results[0] ?? { results: [], success: true, meta: { changes: 0, duration: 0 } };
}

/** Owner-planned transaction-local assertion descriptor. The Rust guard route
 * returns the fixed `command_assertions` INSERT for the caller's key and step;
 * this descriptor executes it on the caller's already-open unit. */
export function nativeInventoryGuard(
  kind: string,
  key: string,
  step: string,
  values: readonly unknown[],
  actor?: InventoryActor,
  linkedTransitId?: string,
  linkedTransitVersion?: number,
): SqlStatement & { __nativeWrite: true; withContext(next: { companyId?: string; now?: number; db?: SqlDatabase }): SqlStatement } {
  const bound = [...values];
  const context: { companyId?: string; now?: number; db?: SqlDatabase } = {};
  const run = async (): Promise<SqlResult<Record<string, unknown>>> => {
    const database = context.db;
    if (!database || !/^inventory_guard_[a-z0-9_]{1,100}$/.test(kind) || !/^[A-Za-z0-9:_.-]{8,180}$/.test(key) || !/^[A-Za-z0-9:_.-]{1,180}$/.test(step)) return unavailable();
    return nativeInventoryGuardEffect<Record<string, unknown>>(kind, key, step, bound, database, actor, linkedTransitId, linkedTransitVersion);
  };
  const statement: SqlStatement & { __nativeWrite: true; withContext(next: { companyId?: string; now?: number; db?: SqlDatabase }): SqlStatement } = {
    __nativeWrite: true,
    withContext(next) { Object.assign(context, next); return statement; },
    bind(...extra: unknown[]) { bound.push(...extra); return statement; },
    async first<T = Record<string, unknown>>(): Promise<T | null> { await run(); return null; },
    async all<T = Record<string, unknown>>(): Promise<SqlResult<T>> { return await run() as SqlResult<T>; },
    async run<T = Record<string, unknown>>(): Promise<SqlResult<T>> { return await run() as SqlResult<T>; },
    async raw<T = unknown[]>(): Promise<T[]> { await run(); return [] as T[]; },
  };
  return statement;
}

/** Planned owner read returning a single row. The retired TypeScript
 * `.first()` ran the same statement on the caller's unit and took `rows[0]`;
 * the native plan is executed the same way and the first row is returned (or
 * null), so the shape and fail-closed behavior are unchanged. */
export async function nativeInventoryReadFirst<T>(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
  actor?: InventoryActor,
): Promise<T | null> {
  const result = await nativeInventoryReadAll<T>(kind, values, db, actor);
  return result.results[0] ?? null;
}

/** Plan one owner read and return its exact SQL text and values without
 * executing it, for callers (executive metric source drilldowns) that must
 * hand the planned statement to a downstream reader. The plan is fetched
 * from the same owner route as `nativeInventoryReadAll`; capturing the
 * prepared text through a recording prepare keeps this append-only: the
 * caller's execution still goes through `executeNativeAll` on its own unit. */
export async function nativeInventoryReadPlan(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
): Promise<Readonly<{ sql: string; values: readonly unknown[] }>> {
  void db;
  let capturedSql: string | undefined;
  let capturedValues: readonly unknown[] | undefined;
  const capture = {
    prepare(sql: string) {
      capturedSql = sql;
      const statement = {
        bind(...bound: unknown[]) { capturedValues = bound; return statement; },
      };
      return statement;
    },
  };
  await nativeInventoryStatements('command-plan', kind, values, capture as unknown as SqlDatabase);
  if (capturedSql === undefined) return unavailable();
  return { sql: capturedSql, values: capturedValues ?? [...values] };
}

/** One owner-planned caller-unit write descriptor. Planning happens at
 * execution time (through the route's write branch) so a retained synchronous
 * attachment contract can still hand the descriptor to its native effect
 * runner on the caller's open unit; no SQL is composed here and row counts
 * stay unchecked exactly as the retired literal's batch semantics. */
export function nativeInventoryWriteStatement(
  db: SqlDatabase,
  kind: string,
  values: readonly unknown[],
): SqlStatement {
  if (!/^inventory_write_[a-z0-9_]{1,100}$/.test(kind)) return unavailable();
  let context: { db?: SqlDatabase; key?: string; companyId?: string; now?: number } | undefined;
  const bound = [...values];
  const execute = async (): Promise<SqlResult<Record<string, unknown>>> => {
    const [statement] = await nativeInventoryStatements('command-plan', kind, bound, context?.db ?? db);
    return statement!.run<Record<string, unknown>>();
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
