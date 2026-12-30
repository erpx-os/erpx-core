import 'server-only';
import { createHash } from 'node:crypto';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { executeNativeBatch, nativeStatement } from '@erpx/platform-runtime-server/public/native-plan';
import type { SqlDatabase, SqlResult, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';

/**
 * Strict owner transport for the native Marketing `read-plan` route.
 *
 * The axum owner resolves a closed owner read kind and bounded caller scope
 * against its frozen read registry and returns one exact static statement. This
 * bridge emits no query text, accepts none from a caller, and runs the returned
 * statement on the caller's already-open unit so the read observes uncommitted
 * effects in the caller's serializable transaction. Missing configuration or
 * any configured failure fails closed with no TypeScript fallback.
 */
type Holding = Readonly<{ origin: string; holdingSlug: string; holdingId?: string }>;
type Settings = Readonly<{ base: string; timeoutMs: number; holdings: readonly Holding[] }>;

/** Wire order mirrors the owner `BindField` registry. */
export type NativeMarketingReadScope = Readonly<{
  assetId?: string;
  companyId?: string;
  version?: number;
  campaignId?: string;
  commandId?: string;
  operation?: string;
  recordId?: string;
  actorId?: string;
  submissionKey?: string;
  assignmentId?: string;
  userId?: string;
  role?: string;
  /** Nullable scope node; null binds a PG `NULL`. */
  branchId?: string | null;
  /** Nullable scope node; null binds a PG `NULL`. */
  departmentId?: string | null;
  /** Purchased-work candidate ids as a JSON text array; non-empty by caller guard. */
  workIds?: string;
  /** Executive engagement range lower bound, epoch milliseconds. */
  fromMs?: number;
  /** Executive engagement range upper bound (exclusive), epoch milliseconds. */
  toMs?: number;
  nowMs?: number;
  permissions?: readonly string[];
}>;

type NativeMarketingPlan = Readonly<{
  kind: string;
  caller: string;
  sql: string;
  values: readonly (string | null)[];
}>;

const KINDS = new Set<string>([
  'marketing-asset-point',
  'marketing-asset-list',
  'campaign-exists',
  'marketing-package-obligations',
  'command-receipt-prior',
  'marketing-candidate-point',
  'marketing-attachment-source-asset',
  'marketing-attachment-source-campaign',
  'marketing-source-exists',
  'marketing-public-submission-receipt-witness',
  'public-form-image-form',
  'public-form-image-content',
  'public-form-image-receipt',
  'marketing-attachment-image-asset',
  'marketing-attachment-image-campaign',
  'marketing-attachment-fact-asset',
  'marketing-attachment-fact-campaign',
  'marketing-module-member-allowed',
  'marketing-branches',
  'marketing-purchase-source-asset',
  'marketing-purchase-source-candidate',
  'marketing-purchase-source-campaign',
  'marketing-purchase-source-campaign-cost',
  'marketing-record-point',
  'marketing-attachment-reviewer',
  'marketing-metric-scope',
  'marketing-scope-records-read',
  'marketing-scope-records-write',
  'marketing-scope-finance-read',
  'marketing-scope-handoff-commerce-read',
  'marketing-scope-handoff-commerce-sales',
  'marketing-work-pending',
  'marketing-work-pending-purchased',
  'marketing-evidence-candidate',
  'marketing-evidence-event',
  'marketing-work-filter-true-true',
  'marketing-work-filter-true-false',
  'marketing-work-filter-false-true',
  'marketing-work-filter-false-false',
  'marketing-evidence-search-candidate-open-default',
  'marketing-evidence-search-candidate-open-cursor',
  'marketing-evidence-search-candidate-open-query',
  'marketing-evidence-search-candidate-open-query-cursor',
  'marketing-evidence-search-candidate-enforced-default',
  'marketing-evidence-search-candidate-enforced-cursor',
  'marketing-evidence-search-candidate-enforced-query',
  'marketing-evidence-search-candidate-enforced-query-cursor',
  'marketing-evidence-search-event-open-default',
  'marketing-evidence-search-event-open-cursor',
  'marketing-evidence-search-event-open-query',
  'marketing-evidence-search-event-open-query-cursor',
  'marketing-evidence-search-event-enforced-default',
  'marketing-evidence-search-event-enforced-cursor',
  'marketing-evidence-search-event-enforced-query',
  'marketing-evidence-search-event-enforced-query-cursor',
  'marketing-exec-metric-candidate-open-status',
  'marketing-exec-metric-candidate-open-month',
  'marketing-exec-metric-candidate-open-branch',
  'marketing-exec-metric-candidate-open-department',
  'marketing-exec-metric-candidate-enforced-status',
  'marketing-exec-metric-candidate-enforced-month',
  'marketing-exec-metric-candidate-enforced-branch',
  'marketing-exec-metric-candidate-enforced-department',
  'marketing-exec-metric-engagement-open-status',
  'marketing-exec-metric-engagement-open-month',
  'marketing-exec-metric-engagement-open-branch',
  'marketing-exec-metric-engagement-open-department',
  'marketing-exec-metric-engagement-enforced-status',
  'marketing-exec-metric-engagement-enforced-month',
  'marketing-exec-metric-engagement-enforced-branch',
  'marketing-exec-metric-engagement-enforced-department',
]);

const LOCK_KINDS = new Set<string>([
  'marketing-lock-attachment-read',
  'marketing-lock-package-obligation',
  'marketing-lock-public-form-read',
  'marketing-lock-purchase',
  'marketing-lock-form-content',
  'marketing-lock-crm-purchase-source-read',
]);

const unavailable = (): never => {
  throw new ApiError(503, 'MARKETING_NATIVE_READ_UNAVAILABLE', 'The native Marketing read service is unavailable.');
};
const invalid = (): never => {
  throw new ApiError(503, 'MARKETING_NATIVE_READ_CONFIG_INVALID', 'The native Marketing read transport is misconfigured.');
};
const record = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === 'object' && !Array.isArray(v);
const reservedPorts = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);

function configuration(): Settings {
  const raw = process.env.ERPX_NATIVE_MARKETING_READ_CONFIG ?? process.env.ERPX_NATIVE_MARKETING_CONFIG;
  if (raw === undefined) return unavailable();
  let value: unknown;
  try { value = JSON.parse(raw); } catch { return invalid(); }
  if (!record(value) || typeof value.privateBaseUrl !== 'string' || !Array.isArray(value.holdings)) return invalid();
  if (typeof value.timeoutMs !== 'number' || !Number.isSafeInteger(value.timeoutMs) || value.timeoutMs < 250 || value.timeoutMs > 30_000) return invalid();
  let base: URL;
  try { base = new URL(value.privateBaseUrl); } catch { return invalid(); }
  const port = Number(base.port);
  if (
    base.protocol !== 'http:' || !['127.0.0.1', '[::1]'].includes(base.hostname) || !base.port ||
    reservedPorts.has(port) || (port >= 3200 && port <= 3299) || base.username || base.password ||
    value.privateBaseUrl !== base.origin
  ) return invalid();
  const holdings = value.holdings.map((item: unknown): Holding => {
    if (!record(item) || typeof item.origin !== 'string' || typeof item.holdingSlug !== 'string') return invalid();
    if (item.holdingId !== undefined && typeof item.holdingId !== 'string') return invalid();
    let origin: URL;
    try { origin = new URL(item.origin); } catch { return invalid(); }
    if (origin.protocol !== 'https:' || item.origin !== origin.origin || origin.username || origin.password ||
        !/^[a-z0-9_-]{1,128}$/.test(item.holdingSlug)) return invalid();
    return { origin: item.origin, holdingSlug: item.holdingSlug, holdingId: item.holdingId as string | undefined };
  });
  if (holdings.length < 1 || holdings.length > 64) return invalid();
  return { base: base.origin, timeoutMs: value.timeoutMs, holdings };
}

/** Ask the owner to plan one exact registered read on the selected Holding. */
export async function nativeMarketingPlan(
  kind: string,
  scope: NativeMarketingReadScope = {},
): Promise<NativeMarketingPlan> {
  if (!KINDS.has(kind) && !LOCK_KINDS.has(kind)) {
    throw new ApiError(503, 'MARKETING_READ_PLAN_INVALID', 'Review the Marketing owner read plan.');
  }
  if (scope.version !== undefined && !Number.isSafeInteger(scope.version)) {
    throw new ApiError(503, 'MARKETING_READ_PLAN_INVALID', 'Review the Marketing owner read plan.');
  }
  if ((scope.fromMs !== undefined && !Number.isSafeInteger(scope.fromMs)) ||
      (scope.toMs !== undefined && !Number.isSafeInteger(scope.toMs))) {
    throw new ApiError(503, 'MARKETING_READ_PLAN_INVALID', 'Review the Marketing owner read plan.');
  }
  for (const value of [scope.assetId, scope.companyId, scope.campaignId, scope.commandId, scope.operation, scope.recordId, scope.actorId, scope.submissionKey, scope.assignmentId, scope.userId, scope.role]) {
    if (value !== undefined && (value.length === 0 || value.length > 200)) {
      throw new ApiError(503, 'MARKETING_READ_PLAN_INVALID', 'Review the Marketing owner read plan.');
    }
  }
  if (scope.workIds !== undefined && (scope.workIds.length === 0 || scope.workIds.length > 6000)) {
    throw new ApiError(503, 'MARKETING_READ_PLAN_INVALID', 'Review the Marketing owner read plan.');
  }
  for (const value of [scope.branchId, scope.departmentId]) {
    if (value !== undefined && value !== null && (value.length === 0 || value.length > 200)) {
      throw new ApiError(503, 'MARKETING_READ_PLAN_INVALID', 'Review the Marketing owner read plan.');
    }
  }
  for (const value of scope.permissions ?? []) {
    if (value.length === 0 || value.length > 200 || /[\s,]/.test(value)) {
      throw new ApiError(503, 'MARKETING_READ_PLAN_INVALID', 'Review the Marketing owner read plan.');
    }
  }
  const config = configuration();
  const holding = config.holdings[0]!;
  const key = 'mkt-read-' + createHash('sha256').update(kind).update('\u0000').update(JSON.stringify(scope)).digest('hex').slice(0, 32);
  const url = new URL(`/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/marketing/read-plan`, config.base);
  let response: Response;
  try {
    const headers = new Headers({
      host: new URL(holding.origin).host,
      origin: holding.origin,
      'content-type': 'application/json',
      accept: 'application/json',
      'cache-control': 'no-cache',
      'idempotency-key': key,
    });
    if (scope.companyId) headers.set('x-erpx-context-company', scope.companyId);
    if (kind === 'marketing-evidence-event') {
      if (scope.actorId) headers.set('x-erpx-context-user', scope.actorId);
    } else if (scope.userId) headers.set('x-erpx-context-user', scope.userId);
    if (scope.assignmentId) headers.set('x-erpx-context-assignment', scope.assignmentId);
    if (scope.role) headers.set('x-erpx-context-role', scope.role);
    if (scope.branchId) headers.set('x-erpx-workspace-branch', scope.branchId);
    if (scope.departmentId) headers.set('x-erpx-workspace-department', scope.departmentId);
    if (scope.permissions?.length) headers.set('x-erpx-context-permissions', scope.permissions.join(','));
    const wireScope = { ...scope };
    delete wireScope.permissions;
    response = await fetch(url, {
      method: 'POST',
      headers,
      body: JSON.stringify({ kind, scope: wireScope }),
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
        typeof err?.code === 'string' ? err.code : 'MARKETING_NATIVE_READ_FAILED',
        typeof err?.message === 'string' ? err.message : 'The native Marketing read was rejected.',
      );
    }
    return unavailable();
  }
  const payload: unknown = await response.json().catch((): unknown => null);
  const data = record(payload) && record(payload.data) ? payload.data : undefined;
  if (!data || typeof data.kind !== 'string' || typeof data.caller !== 'string') return unavailable();
  const statement = record(data.statement) ? data.statement : undefined;
  if (!statement || typeof statement.sql !== 'string') return unavailable();
  const sql = statement.sql;
  // Guard the response without embedding owner query text in this transport.
  const shape = LOCK_KINDS.has(kind)
    ? /^\s*(?:[Ss][Ee][Ll][Ee][Cc][Tt]|[Ll][Oo][Cc][Kk]\s+[Tt][Aa][Bb][Ll][Ee])\s/
    : /^\s*[Ss][Ee][Ll][Ee][Cc][Tt]\s/;
  if (!shape.test(sql) || sql.length > 64 * 1024) return unavailable();
  const values = statement.values;
  if (!Array.isArray(values) || values.length !== sql.split('?').length - 1) return unavailable();
  if (!values.every((v) => v === null || typeof v === 'string')) return unavailable();
  return {
    kind: data.kind,
    caller: data.caller,
    sql,
    values: values as readonly (string | null)[],
  };
}

type NativeMarketingGuardPlan = Readonly<{
  kind: string;
  caller: string;
  condition: string;
  binds: number;
}>;

const GUARD_KINDS = new Set<string>([
  'marketing_guard_attachment_asset_version',
  'marketing_guard_attachment_campaign_version',
  'marketing_guard_form_content_exists',
  'marketing_guard_module_member_exists',
  'marketing_guard_attachment_reviewer',
  'marketing_guard_file_authority',
]);

/** Ask the owner for one fixed guard condition and validate its shape. */
export async function nativeMarketingGuardPlan(kind: string, scope?: NativeMarketingReadScope): Promise<NativeMarketingGuardPlan> {
  if (!GUARD_KINDS.has(kind)) {
    throw new ApiError(503, 'MARKETING_GUARD_PLAN_INVALID', 'Review the Marketing owner guard plan.');
  }
  const config = configuration();
  const holding = config.holdings[0]!;
  const key = 'mkt-guard-' + createHash('sha256').update(kind).digest('hex').slice(0, 32);
  const url = new URL(`/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/marketing/read-plan`, config.base);
  let response: Response;
  try {
    const headers = new Headers({
      host: new URL(holding.origin).host,
      origin: holding.origin,
      'content-type': 'application/json',
      accept: 'application/json',
      'cache-control': 'no-cache',
      'idempotency-key': key,
    });
    if (scope?.companyId) headers.set('x-erpx-context-company', scope.companyId);
    if (scope?.userId) headers.set('x-erpx-context-user', scope.userId);
    if (scope?.assignmentId) headers.set('x-erpx-context-assignment', scope.assignmentId);
    if (scope?.role) headers.set('x-erpx-context-role', scope.role);
    response = await fetch(url, {
      method: 'POST',
      headers,
      body: JSON.stringify({ kind, scope }),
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
        typeof err?.code === 'string' ? err.code : 'MARKETING_NATIVE_GUARD_FAILED',
        typeof err?.message === 'string' ? err.message : 'The native Marketing guard was rejected.',
      );
    }
    return unavailable();
  }
  const payload: unknown = await response.json().catch((): unknown => null);
  const data = record(payload) && record(payload.data) ? payload.data : undefined;
  if (!data || typeof data.kind !== 'string' || typeof data.caller !== 'string') return unavailable();
  const condition = data.condition;
  if (
    typeof condition !== 'string' ||
    !/^\s*(?:NOT\s+)?(?:EXISTS\s*\(|\()/.test(condition) ||
    condition.length > 64 * 1024 ||
    typeof data.binds !== 'number' ||
    !Number.isSafeInteger(data.binds) ||
    data.binds !== condition.split('?').length - 1
  ) return unavailable();
  return { kind: data.kind, caller: data.caller, condition, binds: data.binds };
}

/** Plan one fixed owner lock and bind it to the caller's open unit. */
export async function nativeMarketingLock(
  kind: string,
  scope: NativeMarketingReadScope,
  db: SqlDatabase,
): Promise<SqlStatement> {
  if (!LOCK_KINDS.has(kind)) {
    throw new ApiError(503, 'MARKETING_READ_PLAN_INVALID', 'Review the Marketing owner read plan.');
  }
  const planned = await nativeMarketingPlan(kind, scope);
  return nativeStatement(db, planned);
}

/** Plan on the owner, then execute on the caller's open unit. */
export async function nativeMarketingReadAll<T>(
  kind: string,
  scope: NativeMarketingReadScope,
  db: SqlDatabase,
): Promise<SqlResult<T>> {
  const planned = await nativeMarketingPlan(kind, scope);
  const results = await executeNativeBatch<T>(db, [planned]);
  return results[0] ?? { results: [], success: true, meta: { changes: 0, duration: 0 } };
}

export async function nativeMarketingReadFirst<T>(
  kind: string,
  scope: NativeMarketingReadScope,
  db: SqlDatabase,
): Promise<T | null> {
  const result = await nativeMarketingReadAll<T>(kind, scope, db);
  return result.results[0] ?? null;
}

/** Fixed owner caller-unit write statement kinds; the owner returns the exact
 * statement and its bind count, and the caller runs it on its own open unit
 * only when its deferred batch boundary executes the returned descriptor. */
const STATEMENT_KINDS = new Set<string>([
  'marketing_attachment_asset_version_step',
  'marketing_attachment_campaign_version_step',
]);

type NativeMarketingStatementPlan = Readonly<{
  kind: string;
  caller: string;
  sql: string;
  binds: number;
}>;

/** Ask the owner for one fixed write statement and validate its shape. */
async function nativeMarketingStatementPlan(kind: string, scope?: NativeMarketingReadScope): Promise<NativeMarketingStatementPlan> {
  if (!STATEMENT_KINDS.has(kind)) {
    throw new ApiError(503, 'MARKETING_STATEMENT_PLAN_INVALID', 'Review the Marketing owner statement plan.');
  }
  const config = configuration();
  const holding = config.holdings[0]!;
  const key = 'mkt-stmt-' + createHash('sha256').update(kind).digest('hex').slice(0, 32);
  const url = new URL(`/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/marketing/read-plan`, config.base);
  let response: Response;
  try {
    const headers = new Headers({
      host: new URL(holding.origin).host,
      origin: holding.origin,
      'content-type': 'application/json',
      accept: 'application/json',
      'cache-control': 'no-cache',
      'idempotency-key': key,
    });
    if (scope?.companyId) headers.set('x-erpx-context-company', scope.companyId);
    if (scope?.userId) headers.set('x-erpx-context-user', scope.userId);
    if (scope?.assignmentId) headers.set('x-erpx-context-assignment', scope.assignmentId);
    if (scope?.role) headers.set('x-erpx-context-role', scope.role);
    response = await fetch(url, {
      method: 'POST',
      headers,
      body: JSON.stringify({ kind, scope }),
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
        typeof err?.code === 'string' ? err.code : 'MARKETING_NATIVE_STATEMENT_FAILED',
        typeof err?.message === 'string' ? err.message : 'The native Marketing statement was rejected.',
      );
    }
    return unavailable();
  }
  const payload: unknown = await response.json().catch((): unknown => null);
  const data = record(payload) && record(payload.data) ? payload.data : undefined;
  if (!data || data.kind !== kind || typeof data.caller !== 'string') return unavailable();
  const sql = data.sql;
  if (
    typeof sql !== 'string' ||
    !/^\s*[Uu][Pp][Dd][Aa][Tt][Ee]\s+\w+\s+[Ss][Ee][Tt]\s/.test(sql) ||
    sql.includes(';') ||
    sql.length > 64 * 1024 ||
    typeof data.binds !== 'number' ||
    !Number.isSafeInteger(data.binds) ||
    data.binds !== sql.split('?').length - 1
  ) return unavailable();
  return { kind: data.kind, caller: data.caller, sql, binds: data.binds };
}

type NativeMarketingStatementContext = Readonly<{
  holdingId?: string;
  db?: SqlDatabase;
  companyId?: string;
  userId?: string;
  assignmentId?: string;
  role?: string;
  key?: string;
  now?: number;
}>;

type NativeMarketingStatement = SqlStatement & {
  readonly __nativeWrite: true;
  withContext(context: NativeMarketingStatementContext): NativeMarketingStatement;
};

/**
 * One fixed owner-planned caller-unit write, returned synchronously like the
 * native guard descriptor: no plan fetch and no execution happen until the
 * caller's batch boundary runs the descriptor on its open unit.
 */
export function nativeMarketingStatement(
  db: SqlDatabase,
  kind: string,
  values: readonly unknown[],
): NativeMarketingStatement {
  const bound = [...values];
  let context: NativeMarketingStatementContext = {};
  const run = async (): Promise<SqlResult<Record<string, unknown>>> => {
    const plan = await nativeMarketingStatementPlan(kind, { companyId: context.companyId, userId: context.userId, assignmentId: context.assignmentId, role: context.role });
    if (plan.binds !== bound.length) {
      throw new ApiError(503, 'MARKETING_NATIVE_STATEMENT_INVALID', 'The native Marketing statement plan is invalid.');
    }
    return nativeStatement(context.db ?? db, { sql: plan.sql, values: bound }).run();
  };
  const statement: NativeMarketingStatement = {
    __nativeWrite: true,
    withContext(next) { context = { ...context, ...next }; return statement; },
    bind(...extra) { bound.push(...extra); return statement; },
    async first<T = Record<string, unknown>>() { await run(); return null as T | null; },
    async all<T = Record<string, unknown>>() {
      const result = await run();
      return { results: result.results as T[], success: true, meta: result.meta };
    },
    async run<T = Record<string, unknown>>() { return await run() as SqlResult<T>; },
    async raw<T = unknown[]>() { await run(); return [] as T[]; },
  };
  return statement;
}
