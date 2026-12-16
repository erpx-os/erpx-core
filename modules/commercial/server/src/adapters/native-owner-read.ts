import 'server-only';

/**
 * Fail-closed transport for the native Commercial owner-read registry.
 *
 * The axum owner plans one exact static read for a closed read kind: the usage
 * projections, the Company purchase-facts snapshot, the retired package-grant
 * and projection read tail, and the caller-unit package-grant lock statements.
 * This bridge emits no SQL and accepts none from a caller: it only returns the
 * registered owner query so the caller can run it on its own already-open unit,
 * keeping its own filters and `FOR UPDATE`/`FOR SHARE` inside the caller's
 * transaction. Missing configuration or any configured failure fails closed
 * with no TypeScript fallback.
 *
 * The transport reuses an existing registered Commercial/Billing owner target
 * on the private listener; `ERPX_NATIVE_COMMERCIAL_OWNER_READ_CONFIG` may supply
 * a dedicated value. Both the single-target and holdings-array config shapes
 * are accepted. Missing or malformed configuration fails closed.
 */
type Target = Readonly<{ host: string; holdingSlug: string; origin: string }>;
type Config = Readonly<{ base: string; timeoutMs: number; targets: readonly Target[] }>;

const isRecord = (v: unknown): v is Record<string, unknown> =>
  v !== null && typeof v === 'object' && !Array.isArray(v);

class NativeCommercialOwnerReadError extends Error {
  readonly code: string;
  readonly status: number;
  constructor(code: string, status: number, message: string) {
    super(message);
    this.name = 'NativeCommercialOwnerReadError';
    this.code = code;
    this.status = status;
  }
}

const unavailable = (): never => {
  throw new NativeCommercialOwnerReadError('COMMERCIAL_OWNER_READ_UNAVAILABLE', 503, 'The native Commercial read service is unavailable.');
};

const invalidConfig = (): never => {
  throw new NativeCommercialOwnerReadError('COMMERCIAL_OWNER_READ_CONFIG_INVALID', 503, 'The native Commercial read transport is misconfigured.');
};

const reservedPorts = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);

function config(): Config {
  const raw = process.env.ERPX_NATIVE_COMMERCIAL_OWNER_READ_CONFIG ??
    process.env.ERPX_NATIVE_COMMERCIAL_CONFIG ??
    process.env.ERPX_NATIVE_BILLING_CONFIG ??
    process.env.ERPX_NATIVE_COMMERCIAL_OWNER_WRITE_CONFIG;
  if (raw === undefined) throw unavailable();
  let value: Record<string, unknown>;
  try { value = JSON.parse(raw) as Record<string, unknown>; } catch { return invalidConfig(); }
  if (!isRecord(value) || typeof value.privateBaseUrl !== 'string') return invalidConfig();
  if (typeof value.timeoutMs !== 'number' || !Number.isSafeInteger(value.timeoutMs) || value.timeoutMs < 250 || value.timeoutMs > 30000)
    return invalidConfig();
  let base: URL;
  try { base = new URL(value.privateBaseUrl); } catch { return invalidConfig(); }
  const port = Number(base.port);
  if (base.protocol !== 'http:' || !['127.0.0.1', '[::1]'].includes(base.hostname) || !base.port ||
      reservedPorts.has(port) || base.username || base.password || value.privateBaseUrl !== base.origin)
    return invalidConfig();

  const asTarget = (item: unknown): Target => {
    if (!isRecord(item) || typeof item.origin !== 'string' || typeof item.holdingSlug !== 'string') return invalidConfig();
    let origin: URL;
    try { origin = new URL(item.origin); } catch { return invalidConfig(); }
    if (origin.protocol !== 'https:' || item.origin !== origin.origin || origin.username || origin.password ||
        !/^[a-z0-9_-]{1,128}$/.test(item.holdingSlug))
      return invalidConfig();
    return { origin: item.origin, holdingSlug: item.holdingSlug, host: origin.host };
  };

  let targets: readonly Target[];
  if (Array.isArray(value.holdings)) {
    targets = value.holdings.map(asTarget);
  } else {
    if (typeof value.host !== 'string' || typeof value.holdingSlug !== 'string' || typeof value.origin !== 'string')
      return invalidConfig();
    const target = asTarget({ origin: value.origin, holdingSlug: value.holdingSlug });
    if (target.host !== value.host) return invalidConfig();
    targets = [target];
  }
  if (targets.length < 1 || targets.length > 64) return invalidConfig();
  return { base: base.origin, timeoutMs: value.timeoutMs, targets };
}

type CommercialOwnerReadKind =
  | 'usage.snapshot' | 'usage.meter' | 'usage.seat' | 'principal.events' | 'purchase.facts'
  | 'package-grants.package-key' | 'package-grants.revision-anchor'
  | 'package-grants.history-rights' | 'package-grants.current-grant'
  | 'package-grants.grant-receipt' | 'package-grants.change-set-exists'
  | 'package-grants.change-set-receipt' | 'package-grants.company-grants'
  | 'package-grants.company-grants-for-share'
  | 'projection.principal-coverage' | 'projection.snapshot-header-lock'
  | 'projection.history-months';

const COMMERCIAL_RD_USAGE_SNAPSHOT: CommercialOwnerReadKind = 'usage.snapshot';
const COMMERCIAL_RD_USAGE_METER: CommercialOwnerReadKind = 'usage.meter';
const COMMERCIAL_RD_USAGE_SEAT: CommercialOwnerReadKind = 'usage.seat';
const COMMERCIAL_RD_PRINCIPAL_EVENTS: CommercialOwnerReadKind = 'principal.events';
/** Grants/history snapshot consumed by the purchase-command read family. */
const COMMERCIAL_RD_PURCHASE_FACTS: CommercialOwnerReadKind = 'purchase.facts';
/** Caller-unit advisory fence acquired on the caller's own transaction. */
const COMMERCIAL_RD_PACKAGE_KEY: CommercialOwnerReadKind = 'package-grants.package-key';
/** Caller-unit revision-anchor row lock before a locking grant read. */
const COMMERCIAL_RD_REVISION_ANCHOR: CommercialOwnerReadKind = 'package-grants.revision-anchor';

/** Retired package-grant read tail. */
const COMMERCIAL_RD_GRANT_HISTORY: CommercialOwnerReadKind = 'package-grants.history-rights';
const COMMERCIAL_RD_GRANT_CURRENT: CommercialOwnerReadKind = 'package-grants.current-grant';
const COMMERCIAL_RD_GRANT_RECEIPT: CommercialOwnerReadKind = 'package-grants.grant-receipt';
const COMMERCIAL_RD_CHANGE_SET_EXISTS: CommercialOwnerReadKind = 'package-grants.change-set-exists';
const COMMERCIAL_RD_CHANGE_SET_RECEIPT: CommercialOwnerReadKind = 'package-grants.change-set-receipt';
const COMMERCIAL_RD_COMPANY_GRANTS: CommercialOwnerReadKind = 'package-grants.company-grants';
const COMMERCIAL_RD_COMPANY_GRANTS_SHARE: CommercialOwnerReadKind = 'package-grants.company-grants-for-share';
/** Retired projection and seat reads. */
const COMMERCIAL_RD_PRINCIPAL_COVERAGE: CommercialOwnerReadKind = 'projection.principal-coverage';
const COMMERCIAL_RD_SNAPSHOT_HEADER_LOCK: CommercialOwnerReadKind = 'projection.snapshot-header-lock';
const COMMERCIAL_RD_HISTORY_MONTHS: CommercialOwnerReadKind = 'projection.history-months';
// The seat snapshot/summary pair has no owner-read kind: lane 37 executes
// both reads natively (read-tail r2 read-execute, no caller-unit semantics).
/** Dynamic purchase-boundary kinds planned from compact values. */
const COMMERCIAL_RD_PURCHASE_ASSERTION_EVAL = 'purchase.assertion-eval';
const COMMERCIAL_RD_PURCHASE_OBSERVATION_EVAL = 'purchase.observation-eval';
const COMMERCIAL_RD_PROJECTION_PRINCIPAL_EVENTS_EVAL = 'projection.principal-events-eval';
type CommercialOwnerDynamicKind =
  | typeof COMMERCIAL_RD_PURCHASE_ASSERTION_EVAL
  | typeof COMMERCIAL_RD_PURCHASE_OBSERVATION_EVAL
  | typeof COMMERCIAL_RD_PROJECTION_PRINCIPAL_EVENTS_EVAL;
/** Dynamic kind planning the generic purchased-capability predicate fragment
 * from `[companyExpr, capability, purpose, nowExpr]` compact values. */
const COMMERCIAL_RD_PURCHASE_CAPABILITY_PREDICATE_EVAL = 'purchase.capability-predicate-eval';
export type CommercialCapabilityPurpose = 'new-work' | 'settle-existing' | 'history';

const KINDS = new Set<string>([
  COMMERCIAL_RD_USAGE_SNAPSHOT,
  COMMERCIAL_RD_USAGE_METER,
  COMMERCIAL_RD_USAGE_SEAT,
  COMMERCIAL_RD_PRINCIPAL_EVENTS,
  COMMERCIAL_RD_PURCHASE_FACTS,
  COMMERCIAL_RD_PACKAGE_KEY,
  COMMERCIAL_RD_REVISION_ANCHOR,
  COMMERCIAL_RD_GRANT_HISTORY,
  COMMERCIAL_RD_GRANT_CURRENT,
  COMMERCIAL_RD_GRANT_RECEIPT,
  COMMERCIAL_RD_CHANGE_SET_EXISTS,
  COMMERCIAL_RD_CHANGE_SET_RECEIPT,
  COMMERCIAL_RD_COMPANY_GRANTS,
  COMMERCIAL_RD_COMPANY_GRANTS_SHARE,
  COMMERCIAL_RD_PRINCIPAL_COVERAGE,
  COMMERCIAL_RD_SNAPSHOT_HEADER_LOCK,
  COMMERCIAL_RD_HISTORY_MONTHS,
]);

/** Return the exact owner-owned query registered for `kind`. */
export async function nativeCommercialOwnerRead(kind: CommercialOwnerReadKind): Promise<string> {
  if (!KINDS.has(kind))
    throw new NativeCommercialOwnerReadError('COMMERCIAL_OWNER_READ_INVALID', 503, 'Review the Commercial owner read.');
  const cfg = config();
  const target = cfg.targets[0]!;
  let response: Response;
  try {
    response = await fetch(
      `${cfg.base}/api/v1/holdings/${encodeURIComponent(target.holdingSlug)}/commercial/owner-read`,
      {
        method: 'POST',
        headers: new Headers({
          host: target.host,
          origin: target.origin,
          accept: 'application/json',
          'content-type': 'application/json',
          'cache-control': 'no-cache',
        }),
        body: JSON.stringify({ kind }),
        cache: 'no-store',
        redirect: 'error',
        signal: AbortSignal.timeout(cfg.timeoutMs),
      },
    );
  } catch { return unavailable(); }
  const value: unknown = await response.json().catch(() => null);
  if (!response.ok) {
    const error = isRecord(value) && isRecord(value.error) ? value.error : {};
    throw new NativeCommercialOwnerReadError(
      typeof error.code === 'string' ? error.code : 'COMMERCIAL_OWNER_READ_FAILED',
      response.status,
      typeof error.message === 'string' ? error.message : 'The Commercial owner read could not be completed.',
    );
  }
  const sql = isRecord(value) && isRecord(value.data) ? value.data.sql : undefined;
  if (typeof sql !== 'string' || !sql.trimStart().toUpperCase().startsWith('SELECT'))
    throw new NativeCommercialOwnerReadError('COMMERCIAL_OWNER_READ_RESPONSE_INVALID', 503, 'The native Commercial read plan was invalid.');
  return sql;
}

/** Plan one dynamic purchase-boundary statement from compact values. The
 * planner owns the exact SQL (capability predicate included); only the
 * planned statement and positional binds cross back. */
export async function nativeCommercialOwnerDynamic(
  kind: CommercialOwnerDynamicKind,
  values: readonly unknown[],
): Promise<{ sql: string; values: unknown[] }> {
  const cfg = config();
  const target = cfg.targets[0]!;
  let response: Response;
  try {
    response = await fetch(
      `${cfg.base}/api/v1/holdings/${encodeURIComponent(target.holdingSlug)}/commercial/owner-read`,
      {
        method: 'POST',
        headers: new Headers({
          host: target.host,
          origin: target.origin,
          accept: 'application/json',
          'content-type': 'application/json',
          'cache-control': 'no-cache',
        }),
        body: JSON.stringify({ kind, values }),
        cache: 'no-store',
        redirect: 'error',
        signal: AbortSignal.timeout(cfg.timeoutMs),
      },
    );
  } catch { return unavailable(); }
  const value: unknown = await response.json().catch(() => null);
  if (!response.ok) {
    const error = isRecord(value) && isRecord(value.error) ? value.error : {};
    throw new NativeCommercialOwnerReadError(
      typeof error.code === 'string' ? error.code : 'COMMERCIAL_OWNER_READ_FAILED',
      response.status,
      typeof error.message === 'string' ? error.message : 'The Commercial owner read could not be completed.',
    );
  }
  const data = isRecord(value) && isRecord(value.data) ? value.data : undefined;
  const sql = data?.sql;
  const plannedValues = data?.values;
  const head = typeof sql === 'string' ? sql.trimStart().toUpperCase() : '';
  if (typeof sql !== 'string' || (!head.startsWith('SELECT') && !head.startsWith('WITH')) ||
      !Array.isArray(plannedValues) || plannedValues.length > 64 ||
      !plannedValues.every(v => v === null || ['string', 'number', 'boolean'].includes(typeof v)))
    throw new NativeCommercialOwnerReadError('COMMERCIAL_OWNER_READ_RESPONSE_INVALID', 503, 'The native Commercial read plan was invalid.');
  return { sql, values: plannedValues };
}

/** Plan the generic purchased-capability predicate fragment natively.
 * `company`/`now` are code-owned identifier expressions (never request SQL);
 * the planner validates them and owns catalogue rendering, returning the
 * byte-exact fragment with no binds for the caller to interpolate. Unknown
 * capabilities plan `FALSE`, exactly as the retained builder renders them.
 * Fail-closed: any other reply shape is rejected, with no local fallback. */
export async function nativeCommercialCapabilityPredicate(
  company: string,
  capability: string,
  purpose: CommercialCapabilityPurpose,
  now: string,
): Promise<string> {
  const cfg = config();
  const target = cfg.targets[0]!;
  let response: Response;
  try {
    response = await fetch(
      `${cfg.base}/api/v1/holdings/${encodeURIComponent(target.holdingSlug)}/commercial/owner-read`,
      {
        method: 'POST',
        headers: new Headers({
          host: target.host,
          origin: target.origin,
          accept: 'application/json',
          'content-type': 'application/json',
          'cache-control': 'no-cache',
        }),
        body: JSON.stringify({ kind: COMMERCIAL_RD_PURCHASE_CAPABILITY_PREDICATE_EVAL, values: [company, capability, purpose, now] }),
        cache: 'no-store',
        redirect: 'error',
        signal: AbortSignal.timeout(cfg.timeoutMs),
      },
    );
  } catch { return unavailable(); }
  const value: unknown = await response.json().catch(() => null);
  if (!response.ok) {
    const error = isRecord(value) && isRecord(value.error) ? value.error : {};
    throw new NativeCommercialOwnerReadError(
      typeof error.code === 'string' ? error.code : 'COMMERCIAL_OWNER_READ_FAILED',
      response.status,
      typeof error.message === 'string' ? error.message : 'The Commercial owner read could not be completed.',
    );
  }
  const data = isRecord(value) && isRecord(value.data) ? value.data : undefined;
  const sql = data?.sql;
  const plannedValues = data?.values;
  if (typeof sql !== 'string' || !(sql === 'FALSE' || (sql.startsWith('(') && sql.endsWith(')'))) ||
      sql.includes(';') || sql.includes('?') ||
      !Array.isArray(plannedValues) || plannedValues.length !== 0)
    throw new NativeCommercialOwnerReadError('COMMERCIAL_OWNER_READ_RESPONSE_INVALID', 503, 'The native Commercial read plan was invalid.');
  return sql;
}
