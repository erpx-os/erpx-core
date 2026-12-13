import 'server-only';
import { createHash } from 'node:crypto';
import { headers } from 'next/headers';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import {
  executeNativeAll,
  executeNativeFirst,
  executeNativeRun,
} from '@erpx/platform-runtime-server/public/native-plan';
import type {
  SqlDatabase,
  SqlResult,
  SqlStatement,
} from '@erpx/platform-runtime-server/public/runtime/types';
import { assertionPlan } from '@erpx/workflow-server/public/command-assertions';

/**
 * Strict transport for the mounted Maintenance `command-plan` route. The axum
 * owner resolves a closed kind to one fixed statement; this bridge sends only
 * the kind and its positional values, then executes the returned statement on
 * the caller's already-open unit. No SQL is composed in TypeScript and an
 * absent configuration fails closed with no TypeScript fallback.
 */

/** Wire kind literals shared with the Rust registry in `native_read_sql.rs`:
 * consumers pass the literal kind and `BIND_COUNTS` below keys each kind by
 * its literal. Cross-owner lock descriptors: the three getters in
 * `asset-settlement-refs.ts`, `finance-record-sources.ts` and
 * `purchase-sources.ts` are switched to the registered lock kinds
 * byte-identically (see native_read_sql.rs). A direct `database.batch`
 * consumer must route through an effects runner instead — the platform
 * batch path requires real Statement instances. Finance
 * `withFinanceSourceDocuments` routes both its read-locks list and its
 * fence() steps via executeWithNativeEffects at the same positions, so
 * no direct-batch consumer receives these descriptors. */

const BIND_COUNTS: Readonly<Record<string, number>> = {
  'maintenance_rd_attachment_image': 2,
  'maintenance_rd_work_items': 6,
  'maintenance_rd_work_assets': 5,
  'maintenance_rd_work_consumptions': 1,
  'maintenance_rd_work_history': 1,
  'maintenance_rd_work_downtime': 12,
  'maintenance_rd_package_facts': 2,
  'maintenance_gd_attachment_work': 3,
  'maintenance_wr_attachment_work_version': 3,
  'maintenance_lk_package_sources': 0,
  'maintenance_lk_settlement_refs': 0,
  'maintenance_lk_finance_sources': 0,
  'maintenance_rd_finance_journal_sources': 0,
  'maintenance_lk_purchase_sources': 0,
  'maintenance_rd_calendar_facts_true': 16,
  'maintenance_rd_calendar_facts_false': 16,
  'maintenance_rd_calendar_facts_shadow': 32,
  'maintenance_rd_calendar_facts_enforced': 32,
  'maintenance_rd_exec_metric_open_work_orders_open_branch': 5,
  'maintenance_rd_exec_metric_open_work_orders_open_department': 5,
  'maintenance_rd_exec_metric_open_work_orders_open_default': 5,
  'maintenance_rd_exec_metric_open_work_orders_enforced_branch': 8,
  'maintenance_rd_exec_metric_open_work_orders_enforced_department': 8,
  'maintenance_rd_exec_metric_open_work_orders_enforced_default': 8,
  'maintenance_rd_exec_metric_blocked_maintenance_open_branch': 5,
  'maintenance_rd_exec_metric_blocked_maintenance_open_department': 5,
  'maintenance_rd_exec_metric_blocked_maintenance_open_default': 5,
  'maintenance_rd_exec_metric_blocked_maintenance_enforced_branch': 8,
  'maintenance_rd_exec_metric_blocked_maintenance_enforced_department': 8,
  'maintenance_rd_exec_metric_blocked_maintenance_enforced_default': 8,
  'maintenance_rd_exec_metric_asset_downtime_open_asset': 9,
  'maintenance_rd_exec_metric_asset_downtime_open_branch': 9,
  'maintenance_rd_exec_metric_asset_downtime_open_department': 9,
  'maintenance_rd_exec_metric_asset_downtime_open_default': 9,
  'maintenance_rd_exec_metric_asset_downtime_enforced_asset': 12,
  'maintenance_rd_exec_metric_asset_downtime_enforced_branch': 12,
  'maintenance_rd_exec_metric_asset_downtime_enforced_department': 12,
  'maintenance_rd_exec_metric_asset_downtime_enforced_default': 12,
};

type Holding = Readonly<{
  origin: string;
  holdingSlug: string;
  holdingId: string;
  companyId?: string;
}>;
type Settings = Readonly<{
  privateBaseUrl: string;
  timeoutMs: number;
  holdings: readonly Holding[];
}>;
type MaintenancePlanRoute = Readonly<{
  holdingSlug?: string;
  holdingId?: string;
  companyId?: string;
}>;
type PlanStatement = Readonly<{
  sql: string;
  values: readonly unknown[];
  class: 'read' | 'guard' | 'write' | 'lock';
}>;

const ENV = 'ERPX_NATIVE_MAINTENANCE_CONFIG';
const RESERVED_PORTS = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);

const unavailable = (): never => {
  throw new ApiError(
    503,
    'NATIVE_MAINTENANCE_PLAN_UNAVAILABLE',
    'The native Maintenance plan service is unavailable.',
  );
};
const record = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === 'object' && !Array.isArray(value);
const text = (value: unknown, max = 4096): value is string =>
  typeof value === 'string' && new TextEncoder().encode(value).length <= max;
const identifier = (value: unknown): value is string => text(value, 200) && value.length > 0;
const slug = (value: unknown): value is string =>
  text(value, 128) && value.length > 0 && /^[a-z0-9_-]+$/.test(String(value));

function configuration(): Settings {
  const raw = process.env[ENV];
  if (raw === undefined) return unavailable();
  let value: unknown;
  try { value = JSON.parse(raw); } catch { return unavailable(); }
  if (
    !record(value) || !text(value.privateBaseUrl, 512) ||
    !Number.isSafeInteger(value.timeoutMs) ||
    (value.timeoutMs as number) < 250 || (value.timeoutMs as number) > 30_000 ||
    !Array.isArray(value.holdings) || value.holdings.length < 1 || value.holdings.length > 64
  ) return unavailable();
  let base: URL;
  try { base = new URL(value.privateBaseUrl as string); } catch { return unavailable(); }
  const port = Number(base.port);
  if (
    base.protocol !== 'http:' || !['127.0.0.1', '[::1]'].includes(base.hostname) || !base.port ||
    RESERVED_PORTS.has(port) || (port >= 3200 && port <= 3299) ||
    base.username || base.password || base.origin !== value.privateBaseUrl
  ) return unavailable();
  const holdings = value.holdings.map((item: unknown) => {
    if (
      !record(item) || !text(item.origin, 512) || !slug(item.holdingSlug) ||
      !identifier(item.holdingId) ||
      (item.companyId !== undefined && !identifier(item.companyId))
    ) return unavailable();
    let origin: URL;
    try { origin = new URL(String(item.origin)); } catch { return unavailable(); }
    if (
      origin.protocol !== 'https:' || origin.origin !== item.origin ||
      origin.username || origin.password
    ) return unavailable();
    return {
      origin: String(item.origin),
      holdingSlug: String(item.holdingSlug),
      holdingId: String(item.holdingId),
      ...(item.companyId === undefined ? {} : { companyId: String(item.companyId) }),
    };
  });
  return { privateBaseUrl: base.origin, timeoutMs: value.timeoutMs as number, holdings };
}

/** Next throws synchronously outside a request scope, so `.catch` alone
 * never runs; read inside try/catch and treat absence as no headers. */
async function incomingHeaders(): Promise<Awaited<ReturnType<typeof headers>> | null> {
  try { return await headers(); } catch { return null; }
}

async function target(config: Settings, route?: MaintenancePlanRoute): Promise<Holding> {
  const incoming = await incomingHeaders();
  const host = incoming?.get('host') ?? null;
  let holding: Holding | undefined;
  if (route?.holdingSlug !== undefined) {
    holding = config.holdings.find(item =>
      item.holdingSlug === route.holdingSlug &&
      (route.holdingId === undefined || item.holdingId === route.holdingId),
    );
    if (!holding) {
      throw new ApiError(409, 'WORK_CONTEXT_CHANGED', 'Your selected Maintenance holding is not configured.');
    }
  } else if (route?.companyId !== undefined) {
    const matching = config.holdings.filter(item =>
      item.companyId === route.companyId,
    );
    if (matching.length === 1) holding = matching[0];
  }
  if (!holding && host !== null) {
    holding = config.holdings.find(item => new URL(item.origin).host === host);
  }
  if (!holding && config.holdings.length === 1) holding = config.holdings[0];
  if (!holding) {
    throw new ApiError(409, 'WORK_CONTEXT_CHANGED', 'Your selected Maintenance holding is not configured.');
  }
  if (host !== null && new URL(holding.origin).host !== host) {
    throw new ApiError(409, 'WORK_CONTEXT_CHANGED', 'Your selected Maintenance holding changed.');
  }
  if (
    route?.companyId !== undefined &&
    holding.companyId !== undefined &&
    holding.companyId !== route.companyId
  ) {
    throw new ApiError(409, 'WORK_CONTEXT_CHANGED', 'Your selected Maintenance company changed.');
  }
  return holding;
}

function requestValues(values: readonly unknown[]): unknown[] {
  return values.map(value => value === undefined ? null : value);
}

async function plan(
  kind: string,
  values: readonly unknown[],
  expected: PlanStatement['class'],
  route?: MaintenancePlanRoute,
): Promise<PlanStatement> {
  const binds = BIND_COUNTS[kind];
  if (binds === undefined || values.length !== binds) {
    throw new ApiError(422, 'MAINTENANCE_PLAN_BINDS_INVALID', 'Use the registered Maintenance plan binds.');
  }
  const config = configuration();
  const holding = await target(config, route);
  const companyId = route?.companyId ?? holding.companyId ?? '';
  const key = 'maintenance-plan-' +
    createHash('sha256').update(kind).update('\u0000').update(JSON.stringify(values)).digest('hex').slice(0, 32);
  const url = new URL(
    `/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/maintenance/command-plan`,
    config.privateBaseUrl,
  );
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
        'x-erpx-context-company': companyId,
      },
      body: JSON.stringify({ kind, values: requestValues(values) }),
      cache: 'no-store',
      redirect: 'error',
      signal: AbortSignal.timeout(config.timeoutMs),
    });
  } catch { return unavailable(); }
  if (response.status !== 200) {
    void response.body?.cancel().catch(() => undefined);
    const payload = await response.json().catch((): unknown => null);
    const error = record(payload) && record(payload.error) ? payload.error : undefined;
    if (response.status >= 400 && response.status < 500) {
      throw new ApiError(
        response.status,
        text(error?.code) ? String(error.code) : 'MAINTENANCE_PLAN_FAILED',
        text(error?.message) ? String(error.message) : 'The native Maintenance plan was rejected.',
      );
    }
    return unavailable();
  }
  const payload = await response.json().catch((): unknown => null);
  const statements = record(payload) && record(payload.data) ? payload.data.statements : undefined;
  if (!Array.isArray(statements) || statements.length !== 1) return unavailable();
  const statement = statements[0];
  if (
    !record(statement) || !text(statement.sql) || !Array.isArray(statement.values) ||
    statement.class !== expected
  ) return unavailable();
  const bound = requestValues(values);
  if (JSON.stringify(statement.values) !== JSON.stringify(bound)) return unavailable();
  return { sql: statement.sql, values: statement.values, class: expected };
}

/** Execute one owner-planned read on the caller's open unit. */
export async function nativeMaintenanceReadAll<T = Record<string, unknown>>(
  kind: string,
  values: readonly unknown[],
  database: SqlDatabase,
  route?: MaintenancePlanRoute,
): Promise<SqlResult<T>> {
  return executeNativeAll<T>(database, await plan(kind, values, 'read', route));
}

/** Execute one owner-planned single-row read and return its first row. */
export async function nativeMaintenanceReadFirst<T = Record<string, unknown>>(
  kind: string,
  values: readonly unknown[],
  database: SqlDatabase,
  route?: MaintenancePlanRoute,
  column?: string,
): Promise<T | null> {
  return executeNativeFirst<T>(database, await plan(kind, values, 'read', route), column);
}

/** Execute one owner-planned caller-unit lock on the caller's open unit. */
export async function nativeMaintenanceLock(
  database: SqlDatabase,
  kind: string,
  values: readonly unknown[],
  route?: MaintenancePlanRoute,
): Promise<SqlResult<Record<string, unknown>>> {
  return executeNativeRun(database, await plan(kind, values, 'lock', route));
}

type GuardContext = Readonly<{ holdingId?: string; companyId?: string; db?: SqlDatabase; key?: string; now?: number }>;

/** Synchronous owner-planned guard descriptor. Planning is deferred so retained
 * synchronous guard lists keep their shape and the unchanged Workflow assertion
 * writer executes on the caller's unit. No guard SQL is composed in TypeScript.
 * Caller-unit flushes supply `{holdingId, companyId, db, key, now}` through
 * withContext; forward it merged with the creation defaults so the assertion
 * executes on that unit. Without a caller context the inner descriptor is
 * left untouched, preserving the prior fallback exactly. */
export function nativeMaintenanceGuard(
  database: SqlDatabase,
  key: string,
  step: string,
  kind: string,
  values: readonly unknown[],
  route?: MaintenancePlanRoute,
): SqlStatement {
  let context: GuardContext | undefined;
  const bound = [...values];
  const execute = async (): Promise<SqlResult<Record<string, unknown>>> => {
    const statement = await plan(kind, bound, 'guard', {
      ...route,
      ...(context?.companyId === undefined ? {} : { companyId: context.companyId }),
    });
    const guard = assertionPlan(
      context?.db ?? database,
      context?.key ?? key,
      step,
      { sql: statement.sql, values: statement.values },
    );
    if (!context) return guard.run();
    return guard.withContext({
      ...context,
      db: context.db ?? database,
      key: context.key ?? key,
      now: context.now ?? Date.now(),
    }).run();
  };
  const descriptor = {
    __nativeWrite: true as const,
    withContext(next: GuardContext) { context = { ...context, ...next }; return descriptor; },
    bind(...extra: unknown[]) { bound.push(...extra); return descriptor; },
    run() { return execute(); },
    async first<T = Record<string, unknown>>(): Promise<T | null> { await execute(); return null; },
    async all<T = Record<string, unknown>>(): Promise<SqlResult<T>> {
      return (await execute()) as unknown as SqlResult<T>;
    },
    async raw<T = unknown[]>(): Promise<T[]> { return [] as T[]; },
  };
  return descriptor as unknown as SqlStatement;
}

/** Synchronous owner-planned write descriptor for retained effect lists. The
 * fixed owner statement executes on the caller's unit when the effect runs;
 * caller-unit flushes supply their context through withContext
 * (spread-merged) and the write executes on `context.db` when supplied. */
export function nativeMaintenanceWrite(
  database: SqlDatabase,
  kind: string,
  values: readonly unknown[],
  route?: MaintenancePlanRoute,
): SqlStatement {
  let context: GuardContext | undefined;
  const bound = [...values];
  const execute = async (): Promise<SqlResult<Record<string, unknown>>> => {
    const statement = await plan(kind, bound, 'write', {
      ...route,
      ...(context?.companyId === undefined ? {} : { companyId: context.companyId }),
    });
    return executeNativeRun(context?.db ?? database, statement);
  };
  const descriptor = {
    __nativeWrite: true as const,
    withContext(next: GuardContext) { context = { ...context, ...next }; return descriptor; },
    bind(...extra: unknown[]) { bound.push(...extra); return descriptor; },
    run() { return execute(); },
    async first<T = Record<string, unknown>>(): Promise<T | null> { await execute(); return null; },
    async all<T = Record<string, unknown>>(): Promise<SqlResult<T>> {
      return (await execute()) as unknown as SqlResult<T>;
    },
    async raw<T = unknown[]>(): Promise<T[]> { return [] as T[]; },
  };
  return descriptor as unknown as SqlStatement;
}

/** Synchronous owner-planned lock descriptor for retained effect lists. The
 * fixed owner lock executes on the caller's unit when the effect runs, in
 * list position; direct `database.batch` callers must route through an
 * effects runner (the batch path requires real Statement instances).
 * Caller-unit flushes supply their context through withContext
 * (spread-merged) and the lock executes on `context.db` when supplied. */
export function nativeMaintenanceLockEffect(
  database: SqlDatabase,
  kind: string,
  values: readonly unknown[],
  route?: MaintenancePlanRoute,
): SqlStatement {
  let context: GuardContext | undefined;
  const bound = [...values];
  const execute = async (): Promise<SqlResult<Record<string, unknown>>> => {
    const statement = await plan(kind, bound, 'lock', {
      ...route,
      ...(context?.companyId === undefined ? {} : { companyId: context.companyId }),
    });
    return executeNativeRun(context?.db ?? database, statement);
  };
  const descriptor = {
    __nativeWrite: true as const,
    withContext(next: GuardContext) { context = { ...context, ...next }; return descriptor; },
    bind(...extra: unknown[]) { bound.push(...extra); return descriptor; },
    run() { return execute(); },
    async first<T = Record<string, unknown>>(): Promise<T | null> { await execute(); return null; },
    async all<T = Record<string, unknown>>(): Promise<SqlResult<T>> {
      return (await execute()) as unknown as SqlResult<T>;
    },
    async raw<T = unknown[]>(): Promise<T[]> { return [] as T[]; },
  };
  return descriptor as unknown as SqlStatement;
}

/** Plan one owner read statement without executing it, for callers that must
 * reuse the exact planned SQL and values after execution (the executive metric
 * source callback). Execution stays on the caller's open unit via
 * `executeNativeAll`; an unregistered kind or bind count fails closed in
 * `plan` with no TypeScript fallback. */
export async function nativeMaintenancePlan(
  kind: string,
  values: readonly unknown[],
  route?: MaintenancePlanRoute,
): Promise<PlanStatement> {
  return plan(kind, values, 'read', route);
}
