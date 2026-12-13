import 'server-only';
import { createHash } from 'node:crypto';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { executeNativeBatch, nativeStatement } from '@erpx/platform-runtime-server/public/native-plan';
import type { SqlDatabase, SqlResult, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';

/**
 * Strict owner transport for the native Assets `read-plan` route.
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

const ASSETS_RD_FS_ASSET_SOURCE_ROWS = 'field-service-asset-source-rows';
const ASSETS_RD_FS_ASSET_ATTACHMENT_IMAGE = 'field-service-asset-attachment-image';
const ASSETS_RD_PKG_ASSET_SOURCES = 'package-asset-sources';
const ASSETS_RD_PKG_LINKS = 'package-finance-links';
const ASSETS_RD_PACKAGE_CLOCK = 'package-clock-now-ms';

/** Wire order mirrors the owner `BindField` registry. */
export type NativeAssetsReadScope = Readonly<{
  assetId?: string;
  companyId?: string;
  /** `packageId === 'assets'`; bound as a PG boolean. */
  isBase?: boolean;
  targetId?: string;
  assignmentId?: string;
  userId?: string;
  role?: string;
  branchId?: string | null;
  departmentId?: string | null;
  financeAssetId?: string;
  witness?: string;
  /** Executive retirements range lower bound, epoch milliseconds. */
  fromMs?: number;
  /** Executive retirements range upper bound (exclusive), epoch milliseconds. */
  toMs?: number;
  /** Optional assignment version; absent binds SQL `NULL` behind its guard. */
  assignmentVersion?: number;
  /** Optional role revision; absent binds SQL `NULL` behind its guard. */
  roleRevision?: number;
  /** Optional work-context session id; absent binds SQL `NULL`. */
  sessionId?: string;
  /** Optional identity version; absent binds SQL `NULL` behind its guard. */
  identityVersion?: number;
  /** Optional emergency expiry, epoch milliseconds; absent binds SQL `NULL`. */
  emergencyUntil?: number;
  /** Current work-context revision; required on authority variants. */
  revision?: number;
  /** Optional HR appointment version; absent binds SQL `NULL`. */
  hrAppointmentVersion?: number;
}>;

type NativeAssetsPlan = Readonly<{
  kind: string;
  caller: string;
  sql: string;
  values: readonly (string | null)[];
}>;

const KINDS = new Set<string>([
  ASSETS_RD_FS_ASSET_SOURCE_ROWS,
  ASSETS_RD_FS_ASSET_ATTACHMENT_IMAGE,
  ASSETS_RD_PKG_ASSET_SOURCES,
  ASSETS_RD_PKG_LINKS,
  'package-obligations-base',
  'package-obligations-preventive',
  'package-obligations-parts',
  ASSETS_RD_PACKAGE_CLOCK,
  'asset-attachment-descriptor',
  'asset-financial-physical-source',
  'asset-financial-physical-links',
  'asset-metric-permission',
  'asset-metric-source-open-operational-assets',
  'asset-metric-source-open-maintenance-work',
  'asset-metric-source-enforced-operational-assets',
  'asset-metric-source-enforced-maintenance-work',
  'asset-purchase-permission-read',
  'asset-purchase-permission-write',
  'asset-source-exists',
  'maintenance-work-source-exists',
  'maintenance-plan-source-exists',
  'asset-record-source-read',
  'maintenance-work-record-source-read',
  'maintenance-plan-record-source-read',
  'asset-owner-source',
  'asset-owner-file-source',
  'maintenance-work-owner-source',
  'maintenance-work-owner-file-source',
  'maintenance-plan-owner-source',
  'maintenance-plan-owner-file-source',
  'asset-exec-metric-in-service-open-default',
  'asset-exec-metric-in-service-open-branch',
  'asset-exec-metric-in-service-open-department',
  'asset-exec-metric-in-service-enforced-default',
  'asset-exec-metric-in-service-enforced-branch',
  'asset-exec-metric-in-service-enforced-department',
  'asset-exec-metric-retirements-open-default',
  'asset-exec-metric-retirements-open-branch',
  'asset-exec-metric-retirements-open-retired',
  'asset-exec-metric-retirements-enforced-default',
  'asset-exec-metric-retirements-enforced-branch',
  'asset-exec-metric-retirements-enforced-retired',
  'asset-attachment-actor-current-base',
  'asset-attachment-actor-current-authority',
  'asset-attachment-actor-current-hr',
  'asset-attachment-actor-current-authority-hr',
]);
const GUARDS = new Set<string>([
  'asset-file-authority-guard',
  'asset-owner-source-guard',
  'asset-owner-file-source-guard',
  'maintenance-work-owner-source-guard',
  'maintenance-work-owner-file-source-guard',
  'maintenance-plan-owner-source-guard',
  'maintenance-plan-owner-file-source-guard',
]);
const LOCKS = new Set<string>([
  'asset-lock-assignment',
  'asset-lock-attachment-read',
  'asset-lock-package-obligation',
  'asset-lock-purchase',
  'asset-lock-finance-asset',
]);
/** Embedded predicate fragments for the record-source read scope. The caller
 * embeds the returned fragment in its own query; the closed alias/surface set
 * is fixed by the owner registry. */
const PREDICATES = new Set<string>([
  'asset-source-predicate-s-maintenance-work',
  'asset-source-predicate-s-maintenance-plan',
  'asset-source-predicate-native-asset',
  'asset-source-predicate-native-maintenance-work',
  'asset-source-predicate-native-maintenance-plan',
  'asset-source-predicate-record-open',
  'asset-source-predicate-s-open',
  'asset-source-predicate-native-asset-open',
  'asset-source-predicate-native-maintenance-work-open',
  'asset-source-predicate-native-maintenance-plan-open',
  'asset-source-visible-records-asset',
  'asset-source-visible-records-maintenance-work',
  'asset-source-visible-records-maintenance-plan',
  'asset-source-visible-staff-asset',
  'asset-source-visible-staff-maintenance-work',
  'asset-source-visible-staff-maintenance-plan',
  'asset-source-visible-inbox-asset',
  'asset-source-visible-inbox-maintenance-work',
  'asset-source-visible-inbox-maintenance-plan',
  'asset-source-denied-records-asset',
  'asset-source-denied-records-maintenance-work',
  'asset-source-denied-records-maintenance-plan',
  'asset-source-denied-staff-asset',
  'asset-source-denied-staff-maintenance-work',
  'asset-source-denied-staff-maintenance-plan',
  'asset-source-denied-inbox-asset',
  'asset-source-denied-inbox-maintenance-work',
  'asset-source-denied-inbox-maintenance-plan',
  'asset-source-actual-asset',
  'asset-source-actual-maintenance-work',
  'asset-source-actual-maintenance-plan',
]);
const SCOPE_FIELDS = [
  'assetId', 'companyId', 'targetId', 'assignmentId', 'userId', 'role',
  'branchId', 'departmentId', 'financeAssetId', 'witness', 'sessionId',
] as const;

const unavailable = (): never => {
  throw new ApiError(503, 'ASSETS_NATIVE_READ_UNAVAILABLE', 'The native Assets read service is unavailable.');
};
const invalid = (): never => {
  throw new ApiError(503, 'ASSETS_NATIVE_READ_CONFIG_INVALID', 'The native Assets read transport is misconfigured.');
};
const record = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === 'object' && !Array.isArray(v);
const reservedPorts = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);

function configuration(): Settings {
  const raw = process.env.ERPX_NATIVE_ASSETS_READ_CONFIG ?? process.env.ERPX_NATIVE_ASSETS_CONFIG;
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

type Route = 'read' | 'guard' | 'lock' | 'predicate';
const ROUTES: Record<Route, Readonly<{
  path: string;
  kinds: ReadonlySet<string>;
  sql: (sql: string) => boolean;
}>> = {
  read: { path: 'read-plan', kinds: KINDS, sql: sql => /^\s*(?:SELECT|WITH)\s/.test(sql) },
  guard: { path: 'guard-plan', kinds: GUARDS, sql: sql => /^\s*(?:\(|EXISTS\s*\()/.test(sql) },
  lock: { path: 'lock-plan', kinds: LOCKS, sql: sql => /^\s*(?:SELECT|LOCK\s+TABLE)\s/.test(sql) },
  predicate: {
    path: 'predicate-plan', kinds: PREDICATES,
    sql: sql => /^\s*(?:EXISTS\(SELECT 1 FROM |[A-Za-z_][A-Za-z0-9_]*\.company_id=\? AND)/.test(sql),
  },
};

function planScopeValid(scope: NativeAssetsReadScope): boolean {
  if (scope.isBase !== undefined && typeof scope.isBase !== 'boolean') return false;
  for (const value of [scope.fromMs, scope.toMs, scope.assignmentVersion, scope.roleRevision, scope.identityVersion, scope.emergencyUntil, scope.revision, scope.hrAppointmentVersion]) {
    if (value !== undefined && !Number.isSafeInteger(value)) return false;
  }
  for (const field of SCOPE_FIELDS) {
    const value = scope[field];
    if (value === undefined) continue;
    if (field === 'branchId' || field === 'departmentId') {
      if (value !== null && (typeof value !== 'string' || value.length === 0 || value.length > 200)) return false;
      continue;
    }
    if (typeof value !== 'string' || value.length === 0 || value.length > 200) return false;
  }
  return true;
}

async function planRoute(route: Route, kind: string, scope: NativeAssetsReadScope): Promise<NativeAssetsPlan> {
  const selected = ROUTES[route];
  if (!selected.kinds.has(kind) || !planScopeValid(scope)) {
    throw new ApiError(503, 'ASSETS_READ_PLAN_INVALID', 'Review the Assets owner read plan.');
  }
  const config = configuration();
  const holding = config.holdings[0]!;
  const key = `ast-${route}-` + createHash('sha256').update(kind).update('\u0000').update(JSON.stringify(scope)).digest('hex').slice(0, 32);
  const url = new URL(`/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/assets/${selected.path}`, config.base);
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
        typeof err?.code === 'string' ? err.code : 'ASSETS_NATIVE_READ_FAILED',
        typeof err?.message === 'string' ? err.message : 'The native Assets read was rejected.',
      );
    }
    return unavailable();
  }
  const payload: unknown = await response.json().catch((): unknown => null);
  const data = record(payload) && record(payload.data) ? payload.data : undefined;
  if (!data || data.kind !== kind || typeof data.caller !== 'string') return unavailable();
  const statement = record(data.statement) ? data.statement : undefined;
  if (!statement || typeof statement.sql !== 'string') return unavailable();
  const sql = statement.sql;
  // Guard the response by route shape without embedding owner query text.
  if (!selected.sql(sql) || sql.length > 64 * 1024) return unavailable();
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

/** Ask the owner to plan one exact registered read on the selected Holding. */
export async function nativeAssetsPlan(kind: string, scope: NativeAssetsReadScope = {}): Promise<NativeAssetsPlan> {
  return planRoute('read', kind, scope);
}

/** Ask the owner to plan one fixed guard predicate for the caller's unit. */
export async function nativeAssetsGuard(kind: string, scope: NativeAssetsReadScope = {}): Promise<NativeAssetsPlan> {
  return planRoute('guard', kind, scope);
}

/** Ask the owner to plan one embedded predicate fragment; the caller splices
 * the returned statement text and binds into its own query. */
export async function nativeAssetsPredicate(kind: string, scope: NativeAssetsReadScope = {}): Promise<NativeAssetsPlan> {
  return planRoute('predicate', kind, scope);
}

/** Ask the owner to plan one fixed caller-unit lock for the caller's unit. */
export async function nativeAssetsLock(
  kind: string,
  scope: NativeAssetsReadScope,
  db: SqlDatabase,
): Promise<SqlStatement> {
  const planned = await planRoute('lock', kind, scope);
  return nativeStatement(db, planned);
}

/**
 * Plan the cross-owner package clock scalar on the owner. The caller embeds the
 * returned statement as a materialized CTE body; no statement text is built or
 * retained in this package, and any owner/transport failure fails closed.
 */
export async function nativeAssetsClockScalar(): Promise<string> {
  const planned = await nativeAssetsPlan(ASSETS_RD_PACKAGE_CLOCK);
  if (planned.values.length !== 0) return unavailable();
  const sql = planned.sql;
  // Structural guard only: never embed owner query text in the transport.
  if (sql.length > 256 || sql.includes(';') || sql.includes('?') ||
      !sql.endsWith(' now_ms') || !sql.includes('clock_timestamp()') ||
      !/^[A-Za-z]+\s/.test(sql)) return unavailable();
  return sql;
}

/** Plan on the owner, then execute on the caller's open unit. */
export async function nativeAssetsReadAll<T>(
  kind: string,
  scope: NativeAssetsReadScope,
  db: SqlDatabase,
): Promise<SqlResult<T>> {
  const planned = await nativeAssetsPlan(kind, scope);
  const results = await executeNativeBatch<T>(db, [planned]);
  return results[0] ?? { results: [], success: true, meta: { changes: 0, duration: 0 } };
}

export async function nativeAssetsReadFirst<T>(
  kind: string,
  scope: NativeAssetsReadScope,
  db: SqlDatabase,
): Promise<T | null> {
  const result = await nativeAssetsReadAll<T>(kind, scope, db);
  return result.results[0] ?? null;
}
