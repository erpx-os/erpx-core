import 'server-only';
import { createHash } from 'node:crypto';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { executeNativeBatch, nativeStatement } from '@erpx/platform-runtime-server/public/native-plan';
import { assertionPlan } from '@erpx/workflow-server/public/command-assertions';
import type { SqlDatabase, SqlResult, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import lockContract from './manufacturing-lock-plan-sources.json' with { type: 'json' };

/**
 * Strict owner transport for the native Manufacturing `read-plan` route.
 *
 * The axum owner resolves a closed RD_* kind and bounded caller scope against
 * its frozen read registry and returns one exact static statement. This bridge
 * emits no query text, accepts none from a caller, and runs the returned
 * statement on the caller's already-open unit so the read observes uncommitted
 * effects in the caller's serializable transaction. Missing configuration or
 * any configured failure fails closed with no TypeScript fallback.
 */
type Holding = Readonly<{ origin: string; holdingSlug: string; holdingId?: string }>;
type Settings = Readonly<{ base: string; timeoutMs: number; holdings: readonly Holding[] }>;

const LOCK_SQL: Readonly<Record<string, string>> = lockContract;
const LOCK_KINDS = new Set(Object.keys(LOCK_SQL));

/** Wire order mirrors the Rust `BindField` registry. */
export type NativeManufacturingReadScope = Readonly<{
  id?: string;
  companyId?: string;
  /** Omitted binds SQL NULL and keeps the unscoped branch predicate. */
  branchId?: string;
  specificationId?: string;
  orderId?: string;
  version?: number;
  productId?: string;
  status?: string;
  userId?: string;
  now?: number;
  ordinal?: number;
  assignmentId?: string;
  module?: string;
  commandId?: string;
  operation?: string;
  recordId?: string;
  actorId?: string;
  currency?: string;
  fromMs?: number;
  toMs?: number;
  query?: string;
  cursorPostedAt?: number;
  cursorId?: string;
  /** Omitted binds SQL NULL and keeps the unscoped department predicate. */
  departmentId?: string;
  role?: string;
  limit?: number;
  kind?: string;
  witness?: string;
  modulesJson?: string;
  /** Typed boolean package-scope fact for the `?::boolean full` bind. */
  full?: boolean;
  /** Omitted binds SQL NULL behind the assignment-version guard. */
  assignmentVersion?: number;
  /** Omitted binds SQL NULL behind the role-revision guard. */
  roleRevision?: number;
  /** Omitted binds SQL NULL in the revoked-session probe. */
  sessionId?: string;
  /** Omitted binds SQL NULL behind the identity-version guard. */
  identityVersion?: number;
  /** Omitted binds SQL NULL behind the emergency-expiry guard. */
  emergencyUntil?: number;
  revision?: number;
  /** Omitted binds SQL NULL in the HR-seat probe. */
  hrAppointmentVersion?: number;
  /** Validated engineering scheduled segment for the eng template slot. */
  engScheduled?: string;
}>;

type NativeManufacturingPlan = Readonly<{
  kind: string;
  caller: string;
  sql: string;
  values: readonly (string | null)[];
}>;

const KINDS = new Set<string>([
  'specification',
  'specification-version',
  'specification-lines',
  'order-specification-lines',
  'orders',
  'order-detail',
  'material-reservations',
  'order-events',
  'order-postings',
  'order-operations',
  'lot-genealogy',
  'product-genealogy',
  'accounting-profiles',
  'specifications',
  'open-orders',
  'specification-operation',
  'cost-snapshot',
  'accounting-profile-approved',
  'accounting-profiles-source',
  'report-actor-version',
  'posting-source-state',
  'attachment-order-descriptor',
  'attachment-specification-descriptor',
  'attachment-order-descriptor-aliased',
  'production-module-current',
  'command-receipt',
  'native-production-probe',
  'scoped-order',
  'attachment-specification-image',
  'attachment-scenario-image',
  'attachment-order-image',
  'executive-cost-search',
  'executive-cost-search-query',
  'executive-cost-search-cursor',
  'executive-cost-search-query-cursor',
  'executive-cost-search-enforced',
  'executive-cost-search-query-enforced',
  'executive-cost-search-cursor-enforced',
  'executive-cost-search-query-cursor-enforced',
  'executive-cost-read',
  'executive-cost-read-enforced',
  'purchase-assignment-read',
  'purchase-assignment-write',
  'purchase-assignment-review',
  'purchase-source-specification',
  'purchase-source-scenario',
  'purchase-source-recommendation',
  'purchase-source-order',
  'purchase-source-resource',
  'purchase-source-accounting',
  'purchase-approved-scenario',
  'purchase-approved-recommendation',
  'purchase-workspace-records',
  'attachment-purchase-record',
  'attachment-purchase-allowed-read',
  'attachment-purchase-allowed-write',
  'purchase-workspace-record',
  'posting-setup-entry',
  'posting-setup-entry-scheduled',
  'posting-setup-entry-eng',
  'metric-orders-month',
  'metric-orders-month-enforced',
  'metric-orders-month-scrap',
  'metric-orders-month-scrap-enforced',
  'metric-orders-branch',
  'metric-orders-branch-enforced',
  'metric-orders-branch-scrap',
  'metric-orders-branch-scrap-enforced',
  'metric-production-cost-month',
  'metric-production-cost-month-enforced',
  'metric-production-cost-branch',
  'metric-production-cost-branch-enforced',
  'metric-production-cost-product',
  'metric-production-cost-product-enforced',
  'metric-production-cost-warehouse',
  'metric-production-cost-warehouse-enforced',
  'metric-production-cost-total',
  'metric-production-cost-total-enforced',
  'package-obligations-facts',
  'attachment-actor-current-base',
  'attachment-actor-current-authority',
  'attachment-actor-current-hr',
  'attachment-actor-current-authority-hr',
  'finance-journal-sources',
]);

const GUARDS = new Set<string>([
  'guard-approved-specification',
  'guard-independent-qc',
  'guard-order-version',
  'guard-approved-accounting-profile',
  'guard-completed-routing',
  'guard-routing-sequence',
  'guard-attachment-order-version',
  'guard-attachment-specification-version',
  'guard-attachment-purchase-source',
]);

const unavailable = (): never => {
  throw new ApiError(503, 'MANUFACTURING_NATIVE_READ_UNAVAILABLE', 'The native Manufacturing read service is unavailable.');
};
const invalid = (): never => {
  throw new ApiError(503, 'MANUFACTURING_NATIVE_READ_CONFIG_INVALID', 'The native Manufacturing read transport is misconfigured.');
};
const record = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === 'object' && !Array.isArray(v);
const reservedPorts = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);

function configuration(): Settings {
  const raw = process.env.ERPX_NATIVE_MANUFACTURING_READ_CONFIG ?? process.env.ERPX_NATIVE_MANUFACTURING_CONFIG;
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

const invalidGuard = (): never => {
  throw new ApiError(503, 'MANUFACTURING_GUARD_PLAN_INVALID', 'Review the Manufacturing owner guard plan.');
};

const ENG_FENCE_MARKER = '/*erpx-native-engineering-fence*/';

function engLiteral(s: string, marker: string): string | null {
  const start = s.indexOf(marker);
  if (start < 0) return null;
  const rest = s.slice(start + marker.length);
  const stop = rest.indexOf("'");
  return stop < 0 ? null : rest.slice(0, stop);
}

/** Depth-aware split of the three module fragments at `) AND (SELECT (` joins. */
function splitEngFragments(segment: string): string[] | null {
  const starts = [0];
  let depth = 0;
  let quoted = false;
  for (let i = 0; i < segment.length; i++) {
    const ch = segment[i];
    if (quoted) {
      if (ch === "'") {
        if (segment[i + 1] === "'") { i++; continue; }
        quoted = false;
      }
      continue;
    }
    if (ch === "'") quoted = true;
    else if (ch === '(') depth++;
    else if (ch === ')') {
      depth--;
      if (depth === 0 && segment.startsWith(') AND (SELECT (', i)) starts.push(i + ') AND '.length);
    }
  }
  if (starts.length !== 3) return null;
  const frags: string[] = [];
  for (let k = 0; k < 2; k++) frags.push(segment.slice(starts[k], starts[k + 1] - 5));
  frags.push(segment.slice(starts[2]));
  return frags;
}

/**
 * TS mirror of the owner eng-segment validator (length/`?`/marker bans,
 * fragment structure, accepted prefixes, literal hex/equality, db-identity
 * exactness, roster entry shape, per-fragment reconstruction). The Rust
 * planner re-validates authoritatively, including the full roster parse and
 * the compiled-artifact version equality that this mirror does not perform.
 */
function validateEngScheduled(scheduled: string): boolean {
  if (!scheduled || scheduled.length > 32768 || scheduled.includes('?')) return false;
  const fenceCount = scheduled.split(ENG_FENCE_MARKER).length - 1;
  if (fenceCount !== 0 && fenceCount !== 3) return false;
  const banChecked = scheduled.split(ENG_FENCE_MARKER).join('');
  if (banChecked.includes(';') || banChecked.includes('--') || banChecked.includes('/*') || banChecked.includes('*/')) return false;
  const frags = splitEngFragments(scheduled);
  if (!frags) return false;
  const modules = ['manufacturing', 'inventory', 'finance'];
  const suffix = ' FROM (SELECT manufacturing_setup_scope.company_id::text company_id) engineering_subject)';
  const engMarker = ' AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE ';
  let identitySeen: string | null = null;
  let constants: string[] | null = null;
  let rosterForm: boolean | null = null;
  for (let idx = 0; idx < 3; idx++) {
    const frag = frags[idx];
    if (!frag.startsWith('(SELECT (') || !frag.endsWith(suffix)) return false;
    const body = frag.slice('(SELECT ('.length, frag.length - suffix.length);
    const engIdx = body.indexOf(engMarker);
    if (engIdx < 0) return false;
    const dbIdx = body.indexOf(' OR (current_database() IN (');
    const fenceIdx = body.indexOf(' OR (/*erpx-native-engineering-fence*/ (');
    let identity: string, orIdx: number, isRoster: boolean;
    if (dbIdx >= 0 && fenceIdx < 0 && dbIdx < engIdx) { identity = body.slice(dbIdx + ' OR ('.length, engIdx); orIdx = dbIdx; isRoster = false; }
    else if (fenceIdx >= 0 && dbIdx < 0 && fenceIdx < engIdx) { identity = body.slice(fenceIdx + ' OR ('.length, engIdx); orIdx = fenceIdx; isRoster = true; }
    else return false;
    if (rosterForm === null) rosterForm = isRoster;
    else if (rosterForm !== isRoster) return false;
    if (identitySeen === null) identitySeen = identity;
    else if (identitySeen !== identity) return false;
    const accepted = body.slice(0, orIdx);
    if (idx === 0) {
      if (accepted !== 'FALSE') return false;
    } else {
      const prefix = `EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='${modules[idx]}' AND `;
      if (!accepted.startsWith(prefix) || !accepted.endsWith('END))') || accepted.includes('engineering_verification_contexts')) return false;
    }
    const run = engLiteral(body, "engineering.run_id='");
    const fingerprint = engLiteral(body, "engineering.source_fingerprint='");
    const version = engLiteral(body, "engineering.software_version='");
    const manifest = engLiteral(body, "engineering.release_manifest_sha256='");
    if (!run || !/^[0-9a-f]{12}$/.test(run) || !fingerprint || !/^[0-9a-f]{64}$/.test(fingerprint) || !manifest || !/^[0-9a-f]{64}$/.test(manifest) || version !== `release-${fingerprint}`) return false;
    const tuple = [run, fingerprint, version, manifest];
    if (constants === null) constants = tuple;
    else if (constants.some((v, i) => v !== tuple[i])) return false;
    if (isRoster) {
      if (!identity.startsWith("/*erpx-native-engineering-fence*/ (current_user='erpx_test_admin'")) return false;
      const entries = [...identity.matchAll(/\(d\.datname='erpx_dev_rust_([0-9a-f]{32})' AND d\.oid=(\d+)::oid AND shobj_description\(d\.oid,'pg_database'\)='erpx-rust-test:\1'\)/g)];
      if (entries.length < 1 || entries.length > 3) return false;
      if (new Set(entries.map(e => e[1])).size !== entries.length || new Set(entries.map(e => e[2])).size !== entries.length) return false;
    } else if (identity !== `current_database() IN ('erpx_browser_${run}_h001_db','erpx_browser_${run}_h002_db','erpx_browser_${run}_h003_db')`) return false;
    const expected = `(SELECT (${accepted} OR (${identity} AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='${run}' AND engineering.source_fingerprint='${fingerprint}' AND engineering.software_version='${version}' AND engineering.release_manifest_sha256='${manifest}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT manufacturing_setup_scope.company_id::text company_id) engineering_subject)`;
    if (expected !== frag) return false;
  }
  return rosterForm === true ? fenceCount === 3 : fenceCount === 0;
}

function validateScope(scope: NativeManufacturingReadScope, invalidScope: () => never): void {
  for (const value of [scope.version, scope.now, scope.ordinal, scope.fromMs, scope.toMs, scope.cursorPostedAt, scope.limit, scope.assignmentVersion, scope.roleRevision, scope.identityVersion, scope.emergencyUntil, scope.revision, scope.hrAppointmentVersion]) {
    if (value !== undefined && !Number.isSafeInteger(value)) invalidScope();
  }
  if (scope.full !== undefined && typeof scope.full !== 'boolean') invalidScope();
  // Byte bounds mirror the Rust owner exactly (`String::len`), not JS
  // code-unit length: every string field below is checked in UTF-8 bytes
  // (≤200 scope fields, engScheduled ≤32768, witness ≤16384, modules ≤512 —
  // the closed 33-module registry serializes to at most 407 bytes), so the
  // 64 KiB plan-body cap holds the worst-case JSON-escaped witness (≤2×16384).
  const bytes = (s: string) => new TextEncoder().encode(s).length;
  if (scope.engScheduled !== undefined && (typeof scope.engScheduled !== 'string' || scope.engScheduled.length === 0 || bytes(scope.engScheduled) > 32768 || scope.engScheduled.includes('?') || !validateEngScheduled(scope.engScheduled))) invalidScope();
  for (const value of [scope.id, scope.companyId, scope.branchId, scope.specificationId, scope.orderId, scope.productId, scope.status, scope.userId, scope.assignmentId, scope.module, scope.commandId, scope.operation, scope.recordId, scope.actorId, scope.currency, scope.query, scope.cursorId, scope.departmentId, scope.role, scope.kind, scope.sessionId]) {
    if (value !== undefined && (value.length === 0 || bytes(value) > 200)) invalidScope();
  }
  if (scope.witness !== undefined && (scope.witness.length === 0 || bytes(scope.witness) > 16384)) invalidScope();
  if (scope.modulesJson !== undefined && (scope.modulesJson.length === 0 || bytes(scope.modulesJson) > 512)) invalidScope();
}

/** Plan one statement through the owner route without accepting caller SQL.
 * Guard conditions may freeze the two-predicate attachment purchase witness
 * (22578 chars); reads keep the tighter bound. */
async function transportPlan(
  kind: string,
  scope: NativeManufacturingReadScope,
  maxSql: number = 16 * 1024,
): Promise<NativeManufacturingPlan> {
  const config = configuration();
  const holding = config.holdings[0]!;
  const key = 'mfg-read-' + createHash('sha256').update(kind).update('\u0000').update(JSON.stringify(scope)).digest('hex').slice(0, 32);
  const url = new URL(`/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/manufacturing/read-plan`, config.base);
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
        typeof err?.code === 'string' ? err.code : 'MANUFACTURING_NATIVE_READ_FAILED',
        typeof err?.message === 'string' ? err.message : 'The native Manufacturing read was rejected.',
      );
    }
    return unavailable();
  }
  const payload: unknown = await response.json().catch((): unknown => null);
  const data = record(payload) && record(payload.data) ? payload.data : undefined;
  if (!data || typeof data.kind !== 'string' || typeof data.caller !== 'string') return unavailable();
  const statement = record(data.statement) ? data.statement : undefined;
  if (!statement || typeof statement.sql !== 'string' || statement.sql.length > maxSql) return unavailable();
  const values = statement.values;
  if (!Array.isArray(values) || values.length !== statement.sql.split('?').length - 1) return unavailable();
  if (!values.every((v) => v === null || typeof v === 'string')) return unavailable();
  return {
    kind: data.kind,
    caller: data.caller,
    sql: statement.sql,
    values: values as readonly (string | null)[],
  };
}

/** Ask the owner to plan one exact registered read on the selected Holding. */
export async function nativeManufacturingPlan(
  kind: string,
  scope: NativeManufacturingReadScope = {},
): Promise<NativeManufacturingPlan> {
  if (!KINDS.has(kind)) {
    throw new ApiError(503, 'MANUFACTURING_READ_PLAN_INVALID', 'Review the Manufacturing owner read plan.');
  }
  validateScope(scope, () => {
    throw new ApiError(503, 'MANUFACTURING_READ_PLAN_INVALID', 'Review the Manufacturing owner read plan.');
  });
  const planned = await transportPlan(kind, scope);
  // Guard the response without embedding owner query text in this transport.
  // WITH admits the posting-setup CTE-headed registered read (the Rust
  // select-only registry test allows both heads likewise).
  if (!/^\s*(?:[Ss][Ee][Ll][Ee][Cc][Tt]|[Ww][Ii][Tt][Hh])\s/.test(planned.sql)) return unavailable();
  return planned;
}

/** Ask the owner to plan one exact caller-unit guard condition. */
async function nativeManufacturingGuardPlan(
  kind: string,
  scope: NativeManufacturingReadScope = {},
): Promise<NativeManufacturingPlan> {
  if (!GUARDS.has(kind)) invalidGuard();
  validateScope(scope, invalidGuard);
  const planned = await transportPlan(kind, scope, 24576);
  // Guards are read-only assertion conditions; anything else fails closed.
  if (!/^\s*(?:NOT\s+)?EXISTS\s*\(/i.test(planned.sql)) return unavailable();
  return planned;
}

function lockSql(kind: string, values: readonly (string | number | null)[]): string {
  if (!LOCK_KINDS.has(kind)) return unavailable();
  const sql = LOCK_SQL[kind]!;
  if (sql.length > 16 * 1024 || values.length !== (sql.match(/\?/g) ?? []).length) return unavailable();
  return sql;
}

/** Synchronous owner lock contract for retained callers whose effect lists are
 * built synchronously. The fixed statements are pinned to the Rust lock-plan
 * registry by the manufacturing unit suite; async owners use
 * `nativeManufacturingLock` below. */
export function manufacturingLockStatement(
  kind: string,
  values: readonly (string | number | null)[],
  db: SqlDatabase,
): SqlStatement {
  return nativeStatement(db, { sql: lockSql(kind, values), values });
}

/** Plan one fixed caller-unit lock through the owner route and prepare it for
 * the caller's open unit. The caller batches the returned statement, preserving
 * lock order and transaction scope. */
export async function nativeManufacturingLock(
  kind: string,
  values: readonly (string | number | null)[],
  db: SqlDatabase,
): Promise<SqlStatement[]> {
  const sql = lockSql(kind, values);
  const config = configuration();
  const holding = config.holdings[0]!;
  const key = 'mfg-lock-' + createHash('sha256').update(kind).update('\u0000').update(JSON.stringify(values)).digest('hex').slice(0, 32);
  const url = new URL(`/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/manufacturing/lock-plan`, config.base);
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
      },
      body: JSON.stringify({ kind, values }),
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
        typeof err?.code === 'string' ? err.code : 'MANUFACTURING_NATIVE_LOCK_FAILED',
        typeof err?.message === 'string' ? err.message : 'The native Manufacturing lock was rejected.',
      );
    }
    return unavailable();
  }
  const payload: unknown = await response.json().catch((): unknown => null);
  const data = record(payload) && record(payload.data) ? payload.data : undefined;
  const statements = data?.statements;
  if (!Array.isArray(statements) || statements.length !== 1) return unavailable();
  const statement = record(statements[0]) ? statements[0] : undefined;
  if (!statement || statement.sql !== sql || !Array.isArray(statement.values)) return unavailable();
  if (statement.values.length !== values.length) return unavailable();
  return [nativeStatement(db, { sql, values: statement.values })];
}

/** Synchronous lock descriptor for effects that must be planned lazily on the
 * caller's open unit. It carries no SQL; `run()` plans through the owner route.
 * Caller-unit flushes supply their context through withContext (spread-merged);
 * the lock plans and batches on `context.db` when supplied, else the creation db. */
export function nativeManufacturingLockEffect(
  kind: string,
  values: readonly (string | number | null)[],
  db: SqlDatabase,
): SqlStatement {
  let context: GuardContext | undefined;
  const execute = async (): Promise<SqlResult<Record<string, unknown>>> => {
    const database = context?.db ?? db;
    const [result] = await database.batch<Record<string, unknown>>(
      await nativeManufacturingLock(kind, values, database),
    );
    return result ?? { results: [], success: true, meta: { changes: 0, duration: 0 } };
  };
  const descriptor = {
    __nativeWrite: true,
    kind,
    values,
    withContext(next: GuardContext) { context = { ...context, ...next }; return descriptor; },
    bind() { return descriptor; },
    run() { return execute(); },
    async first<T>() { await execute(); return null as T | null; },
    async all<T>() { await execute(); return { results: [] as T[], success: true, meta: { changes: 0, duration: 0 } } as SqlResult<T>; },
    async raw<T>() { return [] as T[]; },
  };
  return descriptor as unknown as SqlStatement;
}

/** Plan on the owner, then execute on the caller's open unit. */
export async function nativeManufacturingReadAll<T>(
  kind: string,
  scope: NativeManufacturingReadScope,
  db: SqlDatabase,
): Promise<SqlResult<T>> {
  const planned = await nativeManufacturingPlan(kind, scope);
  const results = await executeNativeBatch<T>(db, [planned]);
  return results[0] ?? { results: [], success: true, meta: { changes: 0, duration: 0 } };
}

export async function nativeManufacturingReadFirst<T>(
  kind: string,
  scope: NativeManufacturingReadScope,
  db: SqlDatabase,
): Promise<T | null> {
  const result = await nativeManufacturingReadAll<T>(kind, scope, db);
  return result.results[0] ?? null;
}

type GuardContext = Readonly<{ holdingId?: string; companyId?: string; db?: SqlDatabase; key?: string; now?: number }>;

/** Plan one allow-listed owner guard and hand it to the Workflow assertion
 * writer on the caller's open unit. Planning stays deferred until the returned
 * descriptor runs, so retained synchronous guard lists keep their shape and no
 * guard SQL is composed in TypeScript. Caller-unit flushes supply
 * `{holdingId, companyId, db, key, now}` through withContext; forward it
 * merged with the creation defaults to the Workflow assertion so it executes
 * on that unit. Without a caller context the inner descriptor is left
 * untouched, preserving the prior fallback exactly. */
export function nativeManufacturingGuard(
  db: SqlDatabase,
  key: string,
  step: string,
  kind: string,
  scope: NativeManufacturingReadScope = {},
): SqlStatement {
  let context: GuardContext | undefined;
  const execute = async (): Promise<SqlResult<Record<string, unknown>>> => {
    const planned = await nativeManufacturingGuardPlan(kind, scope);
    const guard = assertionPlan(context?.db ?? db, context?.key ?? key, step, { sql: planned.sql, values: planned.values });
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
    values: scope,
    withContext(next: GuardContext) { context = { ...context, ...next }; return descriptor; },
    bind() { return descriptor; },
    run() { return execute(); },
    async first<T>() { await execute(); return null as T | null; },
    async all<T>() {
      await execute();
      return { results: [] as T[], success: true, meta: { changes: 0, duration: 0 } } as SqlResult<T>;
    },
    async raw<T>() { return [] as T[]; },
  };
  return descriptor as unknown as SqlStatement;
}
