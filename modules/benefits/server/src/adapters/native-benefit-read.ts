import 'server-only';
import { Agent, request as httpRequest } from 'node:http';
import lockContract from './benefits-lock-plans.json' with { type: 'json' };
import { assertionPlan } from '@erpx/workflow-server/public/command-assertions';
import { executeNativeAll, executeNativeFirst, executeNativeRun, nativeStatement } from '@erpx/platform-runtime-server/public/native-plan';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import type { SqlDatabase, SqlResult, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';

/** Native owner read plans for Benefits attachments and desks. The mounted
 * `benefits/command-plan` route resolves the allow-listed kind; this bridge
 * emits no SQL, accepts no SQL from a caller and executes the returned
 * statement on the caller's already-open unit. Fixed caller-unit locks use the
 * same closed contract as the Rust `native_benefit_lock_sql` registry. */
const NATIVE_BENEFITS_OWNER_READ_CONFIG = 'ERPX_NATIVE_BENEFITS_OWNER_READ_CONFIG';

/** Closed caller-unit lock kinds shared with the owner registry in
 * `native_benefit_lock_sql.rs`. The exact `LOCK TABLE` text lives only in the
 * native contract; this bridge accepts no caller SQL and keeps every lock on
 * the caller's already-open unit so transaction scope and lock order are
 * unchanged. */
const LOCKS: Readonly<Record<string, string>> = lockContract;

/** Prepare one allow-listed fixed lock for the caller's batch or open unit. */
export function nativeBenefitLock(
  database: SqlDatabase,
  kind: string,
  values: readonly unknown[] = [],
): SqlStatement {
  if (!Object.hasOwn(LOCKS, kind)) throw new Error('BENEFIT_LOCK_PLAN_INVALID');
  const sql = LOCKS[kind]!;
  if ((sql.match(/\?/g) ?? []).length !== values.length) throw new Error('BENEFIT_LOCK_PLAN_INVALID');
  return nativeStatement(database, { sql, values });
}

const RESERVED_PORTS = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);

type BenefitOwnerReadConfig = Readonly<{
  base: string;
  host: string;
  holdingSlug: string;
  origin: string;
  timeoutMs: number;
}>;

type Transport = (
  url: URL,
  headers: Record<string, string>,
  body: string,
  timeoutMs: number,
) => Promise<{ status: number; value: unknown }>;

const unavailable = (code: string, message: string): never => {
  throw new ApiError(503, code, message);
};
const record = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === 'object' && !Array.isArray(value);
const text = (value: unknown, max: number): value is string =>
  typeof value === 'string' && new TextEncoder().encode(value).length <= max;

function benefitOwnerReadConfiguration(raw: string | undefined): BenefitOwnerReadConfig {
  if (!raw)
    return unavailable('BENEFIT_OWNER_READ_UNAVAILABLE', 'The native Benefits read service is not configured.');
  let value: Record<string, unknown>;
  try {
    const parsed: unknown = JSON.parse(raw);
    if (!record(parsed)) throw new Error('not an object');
    value = parsed;
  } catch {
    return unavailable('BENEFIT_OWNER_READ_CONFIG_INVALID', 'The native Benefits read transport is misconfigured.');
  }
  if (
    !text(value.privateBaseUrl, 512) ||
    !text(value.host, 512) ||
    !text(value.holdingSlug, 128) ||
    !/^[a-z0-9_-]{1,128}$/.test(value.holdingSlug) ||
    !text(value.origin, 512) ||
    typeof value.timeoutMs !== 'number' ||
    !Number.isSafeInteger(value.timeoutMs) ||
    value.timeoutMs < 250 ||
    value.timeoutMs > 30_000
  )
    return unavailable('BENEFIT_OWNER_READ_CONFIG_INVALID', 'The native Benefits read transport is misconfigured.');
  let base: URL;
  let origin: URL;
  try {
    base = new URL(value.privateBaseUrl);
    origin = new URL(value.origin);
  } catch {
    return unavailable('BENEFIT_OWNER_READ_CONFIG_INVALID', 'The native Benefits read transport is misconfigured.');
  }
  const port = Number(base.port);
  if (
    base.protocol !== 'http:' ||
    !['127.0.0.1', '[::1]'].includes(base.hostname) ||
    !base.port ||
    RESERVED_PORTS.has(port) ||
    (port >= 3200 && port <= 3299) ||
    base.username ||
    base.password ||
    base.origin !== value.privateBaseUrl ||
    origin.protocol !== 'https:' ||
    origin.origin !== value.origin ||
    origin.host !== value.host ||
    origin.username ||
    origin.password
  )
    return unavailable('BENEFIT_OWNER_READ_CONFIG_INVALID', 'The native Benefits read transport is misconfigured.');
  return {
    base: base.origin,
    host: origin.host,
    holdingSlug: value.holdingSlug,
    origin: origin.origin,
    timeoutMs: value.timeoutMs,
  };
}

function httpPost(
  url: URL,
  headers: Record<string, string>,
  body: string,
  timeoutMs: number,
): Promise<{ status: number; value: unknown }> {
  return new Promise((resolve, reject) => {
    const agent = new Agent({ keepAlive: false, maxSockets: 1, maxTotalSockets: 1, proxyEnv: {} as import('node:http').ProxyEnv });
    const outgoing = httpRequest(
      url,
      {
        method: 'POST',
        agent,
        headers: { ...headers, 'content-length': String(Buffer.byteLength(body)) },
        signal: AbortSignal.timeout(timeoutMs),
        maxHeaderSize: 8192,
      },
      incoming => {
        const chunks: Buffer[] = [];
        incoming.on('data', chunk => chunks.push(Buffer.from(chunk)));
        incoming.on('end', () => {
          agent.destroy();
          const payload = Buffer.concat(chunks).toString('utf8');
          let value: unknown = null;
          try { value = payload ? JSON.parse(payload) : null; } catch { value = null; }
          resolve({ status: incoming.statusCode ?? 502, value });
        });
        incoming.on('error', error => { agent.destroy(); reject(error); });
      },
    );
    outgoing.on('error', error => { agent.destroy(); reject(error); });
    outgoing.end(body);
  });
}

type Planned = Readonly<{ sql: string; values: unknown[] }>;

/** Only the typed kind and positional values cross the wire. The reply must
 * carry exactly one owner statement whose bind count matches the payload. */
function readBenefitReadReply(value: unknown, expected: number): Planned {
  if (!record(value) || !record(value.data) || !Array.isArray(value.data.statements) || value.data.statements.length !== 1)
    return unavailable('BENEFIT_OWNER_READ_RESPONSE_INVALID', 'The native Benefits read reply was invalid.');
  const entry = value.data.statements[0];
  if (
    !record(entry) ||
    typeof entry.sql !== 'string' ||
    entry.sql.length > 64_000 ||
    !Array.isArray(entry.values) ||
    entry.values.length !== expected ||
    !entry.values.every(item => item === null || typeof item === 'string' || typeof item === 'boolean' || Number.isSafeInteger(item))
  )
    return unavailable('BENEFIT_OWNER_READ_RESPONSE_INVALID', 'The native Benefits read reply was invalid.');
  return { sql: entry.sql, values: entry.values };
}

function createBenefitOwnerReadClient(cfg: BenefitOwnerReadConfig, transport: Transport) {
  return async function plan(kind: string, values: readonly unknown[]): Promise<Planned> {
    // Cap 72: widest benefits plan is the auth+hr drilldown (67 binds,
    // 69 with two ENG scheduled values); request bodies stay far under
    // the 64 KiB route limit.
    if (!/^[a-z0-9_]{1,120}$/.test(kind) || values.length > 72)
      return unavailable('BENEFIT_OWNER_READ_INVALID', 'Use one bounded Benefits owner read.');
    let response: { status: number; value: unknown };
    try {
      response = await transport(
        new URL(`/api/v1/holdings/${encodeURIComponent(cfg.holdingSlug)}/benefits/command-plan`, cfg.base),
        {
          host: cfg.host,
          origin: cfg.origin,
          accept: 'application/json',
          'content-type': 'application/json',
          'cache-control': 'no-cache',
        },
        JSON.stringify({ kind, values }),
        cfg.timeoutMs,
      );
    } catch {
      return unavailable('BENEFIT_OWNER_READ_UNAVAILABLE', 'The native Benefits read service is unavailable.');
    }
    if (response.status !== 200)
      return unavailable('BENEFIT_OWNER_READ_UNAVAILABLE', 'The native Benefits read service is unavailable.');
    return readBenefitReadReply(response.value, values.length);
  };
}

/** Planned owner read returning a single row (retired `.first()` parity). */
export async function nativeBenefitReadFirst<T>(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
): Promise<T | null> {
  const cfg = benefitOwnerReadConfiguration(process.env[NATIVE_BENEFITS_OWNER_READ_CONFIG]);
  const statement = await createBenefitOwnerReadClient(cfg, httpPost)(kind, values);
  return executeNativeFirst<T>(db, statement);
}

/** Planned owner read returning every row (retired `.all()` parity). */
export async function nativeBenefitReadAll<T>(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
): Promise<SqlResult<T>> {
  const cfg = benefitOwnerReadConfiguration(process.env[NATIVE_BENEFITS_OWNER_READ_CONFIG]);
  const statement = await createBenefitOwnerReadClient(cfg, httpPost)(kind, values);
  return executeNativeAll<T>(db, statement);
}

type GuardContext = Readonly<{ holdingId?: string; db?: SqlDatabase; key?: string; companyId?: string; now?: number }>;

/** One owner-planned caller-unit guard. Planning and the unchanged Workflow
 * assertion run at batch time on the caller's own unit, so no guard SQL is
 * composed in TypeScript and caller locks stay in place. Caller-unit flushes
 * supply `{holdingId, companyId, db, key, now}` through withContext; forward
 * it merged with the creation defaults to the Workflow assertion so it
 * executes on that unit. Without a caller context the inner descriptor is
 * left untouched, preserving the prior fallback exactly. */
export function nativeBenefitGuard(
  db: SqlDatabase,
  kind: string,
  key: string,
  step: string,
  values: readonly unknown[],
): SqlStatement {
  let context: GuardContext | undefined;
  const bound = [...values];
  const execute = async (): Promise<SqlResult<Record<string, unknown>>> => {
    const cfg = benefitOwnerReadConfiguration(process.env[NATIVE_BENEFITS_OWNER_READ_CONFIG]);
    const planned = await createBenefitOwnerReadClient(cfg, httpPost)(kind, bound);
    const guard = assertionPlan(context?.db ?? db, context?.key ?? key, step, planned);
    if (!context) return guard.run();
    return guard.withContext({
      ...context,
      db: context.db ?? db,
      key: context.key ?? key,
      now: context.now ?? Date.now(),
    }).run();
  };
  const descriptor = {
    __nativeWrite: true as const,
    __nativeGuard: true as const,
    withContext(next: GuardContext) { context = { ...context, ...next }; return descriptor; },
    bind(...extra: unknown[]) { bound.push(...extra); return descriptor; },
    run() { return execute(); },
    async first<T = Record<string, unknown>>(): Promise<T | null> { await execute(); return null; },
    async all<T = Record<string, unknown>>(): Promise<SqlResult<T>> { return (await execute()) as unknown as SqlResult<T>; },
    async raw<T = unknown[]>(): Promise<T[]> { return [] as T[]; },
  };
  return descriptor as unknown as SqlStatement;
}

/** Plan one allow-listed owner read without executing it, so the caller can
 * run the returned statement on its own unit and reuse its exact text and
 * binds for the executive source drilldown. Same wire contract as the
 * `nativeBenefitRead*` helpers above. */
export async function nativeBenefitReadPlan(
  kind: string,
  values: readonly unknown[],
): Promise<Planned> {
  const cfg = benefitOwnerReadConfiguration(process.env[NATIVE_BENEFITS_OWNER_READ_CONFIG]);
  return createBenefitOwnerReadClient(cfg, httpPost)(kind, values);
}

/** One owner-planned caller-unit write descriptor, mirroring
 * `nativeBenefitGuard`: planning happens at execution time through the
 * same command-plan route, and the returned SQL executes on the caller's
 * open unit (context db when the batch resolver supplies it), so the
 * write stays inside the caller's transaction exactly as the retired
 * prepared literal did. No SQL is composed here. */
export function nativeBenefitWriteStatement(
  db: SqlDatabase,
  kind: string,
  values: readonly unknown[],
): SqlStatement {
  if (!/^benefits_write_[a-z0-9_]{1,100}$/.test(kind)) return unavailable('BENEFIT_OWNER_READ_INVALID', 'Use one bounded Benefits owner write.');
  let context: GuardContext | undefined;
  const bound = [...values];
  const execute = async (): Promise<SqlResult<Record<string, unknown>>> => {
    const cfg = benefitOwnerReadConfiguration(process.env[NATIVE_BENEFITS_OWNER_READ_CONFIG]);
    const planned = await createBenefitOwnerReadClient(cfg, httpPost)(kind, bound);
    return executeNativeRun<Record<string, unknown>>(context?.db ?? db, planned);
  };
  const descriptor = {
    __nativeWrite: true as const,
    kind,
    withContext(next: GuardContext) { context = { ...context, ...next }; return descriptor; },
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

/** Planned engineering-template read returning a single row. The scheduled
 * string is appended as one trailing value; the Rust planner validates it
 * strictly and splices it into the template before execution on the
 * caller's open unit. */
export async function nativeBenefitEngReadFirst<T>(
  kind: string,
  values: readonly unknown[],
  scheduled: string,
  db: SqlDatabase,
  _companyExpr = 'benefit_source.company_id',
): Promise<T | null> {
  void _companyExpr;
  const cfg = benefitOwnerReadConfiguration(process.env[NATIVE_BENEFITS_OWNER_READ_CONFIG]);
  const statement = await createBenefitOwnerReadClient(cfg, httpPost)(kind, [...values, scheduled]);
  return executeNativeFirst<T>(db, statement);
}

/** Plan one engineering-template owner fragment without executing it, so the
 * caller can splice the assembled statement text (scheduled segment already
 * spliced by the Rust planner) and its binds into its own query. Same wire
 * contract and strict validation as `nativeBenefitEngReadFirst`. */
export async function nativeBenefitEngReadPlan(
  kind: string,
  values: readonly unknown[],
  scheduled: string,
  _companyExpr = 'benefit_source.company_id',
): Promise<Planned> {
  void _companyExpr;
  const cfg = benefitOwnerReadConfiguration(process.env[NATIVE_BENEFITS_OWNER_READ_CONFIG]);
  return createBenefitOwnerReadClient(cfg, httpPost)(kind, [...values, scheduled]);
}

/** Flattened actor facts for the structured source-scope fragment plan.
 * The Rust owner recomputes the current-assignment binds and renders the
 * registered fragment; this bridge accepts no SQL from a caller. Integer
 * pins travel as numbers or null; the owner renders decimal text. */
export type BenefitSourceScopeFacts = Readonly<{
  companyId: string;
  branchId: string | null;
  departmentId: string | null;
  assignmentId: string;
  userId: string;
  role: string;
  permissions: readonly string[];
  modules: readonly string[];
  authority: Readonly<{ sessionId: string; revision: number; assignmentVersion: number }> | null;
  queuedAssignmentVersion: number | null;
  roleRevision: number | null;
  identityVersion: number | null;
  emergencyUntil: number | null;
  hrAppointmentVersion: number | null;
  scheduled: string;
}>;

/** Plan one enforced Benefits source-scope fragment (staff/inbox/records
 * surface) without executing it, through the structured `sourceScope`
 * branch of the same command-plan route. Mode gating and the shadow-mode
 * purchased-access telemetry read stay with the caller, exactly as the
 * retired TS scope-endpoint caller contract required. */
export async function nativeBenefitSourceScopeFragment(
  surface: 'records' | 'staff' | 'inbox',
  facts: BenefitSourceScopeFacts,
): Promise<Readonly<{ where: string; args: (string | number | null)[] }>> {
  const cfg = benefitOwnerReadConfiguration(process.env[NATIVE_BENEFITS_OWNER_READ_CONFIG]);
  let response: { status: number; value: unknown };
  try {
    response = await httpPost(
      new URL(`/api/v1/holdings/${encodeURIComponent(cfg.holdingSlug)}/benefits/command-plan`, cfg.base),
      {
        host: cfg.host,
        origin: cfg.origin,
        accept: 'application/json',
        'content-type': 'application/json',
        'cache-control': 'no-cache',
      },
      JSON.stringify({ sourceScope: { surface, actor: facts, scheduled: facts.scheduled } }),
      cfg.timeoutMs,
    );
  } catch {
    return unavailable('BENEFIT_OWNER_READ_UNAVAILABLE', 'The native Benefits read service is unavailable.');
  }
  if (response.status !== 200)
    return unavailable('BENEFIT_OWNER_READ_UNAVAILABLE', 'The native Benefits read service is unavailable.');
  const value = response.value;
  if (!record(value) || !record(value.data) || !Array.isArray(value.data.statements) || value.data.statements.length !== 1)
    return unavailable('BENEFIT_OWNER_READ_RESPONSE_INVALID', 'The native Benefits read reply was invalid.');
  const entry = value.data.statements[0];
  if (
    !record(entry) || typeof entry.sql !== 'string' || entry.sql.length > 64_000 ||
    !Array.isArray(entry.values) || entry.values.length > 72 ||
    !entry.values.every(item => item === null || typeof item === 'string')
  )
    return unavailable('BENEFIT_OWNER_READ_RESPONSE_INVALID', 'The native Benefits read reply was invalid.');
  return { where: entry.sql, args: entry.values as (string | number | null)[] };
}
