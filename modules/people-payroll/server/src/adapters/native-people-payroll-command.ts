import 'server-only';
import { AsyncLocalStorage } from 'node:async_hooks';
import { createHash } from 'node:crypto';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { nativeRequest } from '@erpx/platform-runtime-server/public/native-http';
import { nativeStatement } from '@erpx/platform-runtime-server/public/native-plan';
import { currentHoldingId } from '@erpx/platform-runtime-server/public/runtime/holding-scope';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import type { SqlDatabase, SqlResult, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import { executeNativePlan } from './native-people-payroll-read';

/**
 * Strict server-side client for the native people-payroll axum command route.
 * This is the only write transport for the migrated statement kinds: it carries
 * no SQL and offers no TypeScript fallback. The composition-owned route runs
 * the owner Postgres adapter inside the caller's unit with the receipt/audit/
 * outbox ledger. A missing transport or invalid reply fails closed.
 */
type Holding = Readonly<{
  origin: string;
  holdingSlug: string;
  holdingId: string;
  companyId: string;
}>;
type Settings = Readonly<{
  privateBaseUrl: string;
  timeoutMs: number;
  holdings: readonly Holding[];
}>;
type Reply = Readonly<{
  data?: { kind?: unknown; rows?: unknown };
  error?: { code?: string; message?: string };
}>;
type NativePeoplePayrollResult = Readonly<{
  rows: Record<string, unknown>[];
  rowCount: number;
  kind: string;
}>;

/** Workflow-compatible receipt envelope carried by one native write. The kind
 * still selects the owner SQL; these fields only supply replay identity. */
type NativePpReceiptEnvelope = Readonly<{
  operation: string;
  recordId: string;
  requestHash: string;
  result: unknown;
  authority: Record<string, unknown>;
}>;

/** One fixed follow-up statement in a bounded owner command family. */
type NativePpFollowup = Readonly<{ kind: string; values: readonly unknown[] }>;

/** The caller's already-open unit. Native writes are planned by the owner and
 * executed here so the caller transaction keeps the write, guards and source
 * witnesses atomic without a second connection. */
const callerUnit = new AsyncLocalStorage<Readonly<{ database: SqlDatabase; ledger: boolean }>>();

export function withPpCallerUnit<Result>(database: SqlDatabase, ledger: boolean, run: () => Promise<Result>): Promise<Result> {
  return callerUnit.run({ database, ledger }, run);
}

const nativeWrite = Symbol("nativePpWrite");
type NativePpWrite = Readonly<{ kind: string; values: unknown[] }>;

/** Identify the single owner-native write inside a prepared effect list. */
export function nativePpWriteOf(value: unknown): NativePpWrite | null {
  if (!value || typeof value !== "object") return null;
  const marker = (value as Record<PropertyKey, unknown>)[nativeWrite];
  if (!marker || typeof marker !== "object") return null;
  const kind = (marker as { kind?: unknown }).kind;
  const values = (marker as { values?: unknown }).values;
  return typeof kind === "string" && Array.isArray(values)
    ? { kind, values: values.slice() }
    : null;
}

const unavailable = (): never => {
  throw new ApiError(503, 'NATIVE_PEOPLE_PAYROLL_UNAVAILABLE', 'The native people-payroll service is unavailable.');
};
const record = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === 'object' && !Array.isArray(value);
const identifier = (value: unknown): value is string =>
  typeof value === 'string' && value.length > 0 && new TextEncoder().encode(value).length <= 200;
const reservedPorts = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);

function configuration(): Settings {
  const raw = process.env.ERPX_NATIVE_PEOPLE_PAYROLL_CONFIG;
  if (!raw) return unavailable();
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    return unavailable();
  }
  if (!record(value) || typeof value.privateBaseUrl !== 'string' || !Array.isArray(value.holdings)) return unavailable();
  const timeoutMs = value.timeoutMs;
  if (typeof timeoutMs !== 'number' || !Number.isSafeInteger(timeoutMs) || timeoutMs < 250 || timeoutMs > 30000) return unavailable();
  let base: URL;
  try {
    base = new URL(value.privateBaseUrl);
  } catch {
    return unavailable();
  }
  const port = Number(base.port);
  if (
    base.protocol !== 'http:' ||
    !['127.0.0.1', '[::1]'].includes(base.hostname) ||
    !base.port ||
    reservedPorts.has(port) ||
    (port >= 3200 && port <= 3299) ||
    base.username ||
    base.password ||
    value.privateBaseUrl !== base.origin
  )
    return unavailable();
  const holdings = value.holdings.map((item: unknown) => {
    if (!record(item) || typeof item.origin !== 'string' || typeof item.holdingSlug !== 'string' || typeof item.holdingId !== 'string' || typeof item.companyId !== 'string') return unavailable();
    let origin: URL;
    try {
      origin = new URL(item.origin);
    } catch {
      return unavailable();
    }
    if (origin.protocol !== 'https:' || item.origin !== origin.origin || origin.username || origin.password || !identifier(item.companyId) || !/^[a-z0-9_-]+$/.test(item.holdingSlug)) return unavailable();
    return { origin: item.origin, holdingSlug: item.holdingSlug, holdingId: item.holdingId, companyId: item.companyId };
  });
  if (holdings.length < 1 || holdings.length > 64) return unavailable();
  return { privateBaseUrl: value.privateBaseUrl, holdings, timeoutMs };
}

function reply(value: unknown): NativePeoplePayrollResult {
  if (!record(value)) return unavailable();
  const body = value as Reply;
  if (!record(body.data) || typeof body.data.kind !== 'string' || !Number.isSafeInteger(body.data.rows) || Number(body.data.rows) < 0) return unavailable();
  return { rows: [], rowCount: Number(body.data.rows), kind: body.data.kind };
}

function keyFor(kind: string, values: readonly unknown[]): string {
  const digest = createHash('sha256').update(kind).update('\u0000').update(JSON.stringify(values)).digest('hex');
  return `pp-native:${digest}`;
}

function target(config: Settings, holding: Holding): Record<string, string> {
  return {
    host: new URL(holding.origin).host,
    origin: holding.origin,
    'content-type': 'application/json',
    accept: 'application/json',
    'cache-control': 'no-cache',
    'idempotency-key': '',
    'x-erpx-context-company': holding.companyId,
    'x-erpx-context-holding': holding.holdingId,
  };
}

async function post(url: URL, headers: Record<string, string>, body: string, timeoutMs: number): Promise<NativePeoplePayrollResult> {
  if (new TextEncoder().encode(body).length > 64 * 1024) return unavailable();
  let response: Response;
  try {
    response = await nativeRequest(url, { method: 'POST', headers, body }, timeoutMs);
  } catch {
    return unavailable();
  }
  if (response.status !== 200 || response.headers.get('content-type')?.split(';')[0]?.trim() !== 'application/json') {
    if (response.status >= 400 && response.status < 500) {
      const payload = await response.json().catch((): unknown => null);
      const error = record(payload) ? (payload as Reply).error : undefined;
      throw new ApiError(response.status, error?.code ?? 'NATIVE_PEOPLE_PAYROLL_FAILED', error?.message ?? 'The native people-payroll command was rejected.');
    }
    return unavailable();
  }
  return reply(await response.json().catch((): unknown => null));
}

function receiptFields(receipt: NativePpReceiptEnvelope): Record<string, unknown> {
  if (
    !/^[A-Za-z0-9_.-]{1,180}$/.test(receipt.operation) ||
    typeof receipt.recordId !== 'string' || receipt.recordId.length < 1 || receipt.recordId.length > 200 ||
    /\x00|[\x00-\x1f]/.test(receipt.recordId) ||
    !/^(pp-native:)?[0-9a-f]{64}$/.test(receipt.requestHash) ||
    !record(receipt.authority) ||
    new TextEncoder().encode(JSON.stringify(receipt.result)).length > 64 * 1024 ||
    new TextEncoder().encode(JSON.stringify(receipt.authority)).length > 16 * 1024
  )
    return unavailable();
  return {
    operation: receipt.operation,
    recordId: receipt.recordId,
    requestHash: receipt.requestHash,
    result: receipt.result,
    authority: receipt.authority,
  };
}

type Planned = Readonly<{ kind: string; sql: string; values: unknown[] }>;

function planned(value: unknown): Planned[] {
  const data = record(value) && record(value.data) ? value.data : null;
  const rows = data?.statements;
  if (!Array.isArray(rows) || rows.length < 1 || rows.length > 64) return unavailable();
  return rows.map((row) => {
    if (!record(row) || !identifier(row.kind) || typeof row.sql !== 'string' || !Array.isArray(row.values) || row.values.length > 64)
      return unavailable();
    const sql = row.sql.replace(/\$(\d+)/g, '?').trim();
    if (!/^(insert|update|delete|with)\b/i.test(sql) || sql.includes(';')) return unavailable();
    return { kind: row.kind, sql, values: row.values };
  });
}

/** Plan one owner write family in Rust; execute it on the caller's open unit. */
async function nativePpPlan(
  actor: WorkContext,
  kind: string,
  values: readonly unknown[],
  followups: readonly NativePpFollowup[] = [],
): Promise<Planned[]> {
  const config = configuration();
  const holding =
    config.holdings.find(item => item.holdingSlug === actor.holdingSlug && item.holdingId === actor.holdingId && item.companyId === actor.companyId) ??
    config.holdings.find(item => item.holdingSlug === actor.holdingSlug && item.holdingId === actor.holdingId);
  if (!holding || !identifier(kind) || followups.length > 64) return unavailable();
  const headers = target(config, holding);
  headers['x-erpx-context-user'] = actor.userId;
  headers['x-erpx-context-assignment'] = actor.assignmentId;
  headers['x-erpx-context-revision'] = String(actor.authority?.revision ?? 0);
  headers['x-erpx-context-assignment-version'] = String(actor.authority?.assignmentVersion ?? 0);
  const url = new URL(`/api/v1/holdings/${encodeURIComponent(actor.holdingSlug)}/people-payroll/write-plan`, config.privateBaseUrl);
  const body = { kind, values, now: Date.now(), ...(followups.length ? { statements: followups.map(item => ({ kind: item.kind, values: item.values })) } : {}) };
  return planned(await planRequest(url, headers, JSON.stringify(body), config.timeoutMs));
}

/** System variant for workers holding only a Company id. */
async function nativePpPlanSystem(
  companyId: string,
  kind: string,
  values: readonly unknown[],
  followups: readonly NativePpFollowup[] = [],
): Promise<Planned[]> {
  const config = configuration();
  if (!identifier(kind) || followups.length > 64) return unavailable();
  const scoped = currentHoldingId();
  const resolved =
    identifier(companyId)
      ? companyId
      : config.holdings.find((item) => values.some((value) => value === item.companyId))?.companyId ??
        config.holdings.find((item) => item.holdingId === scoped)?.companyId ??
        (config.holdings.length === 1 ? config.holdings[0]!.companyId : undefined);
  if (!resolved) return unavailable();
  const holding = config.holdings.find(item => item.companyId === resolved) ?? config.holdings.find(item => item.holdingId === scoped) ?? config.holdings[0];
  if (!holding) return unavailable();
  const headers = target(config, holding);
  headers['x-erpx-context-company'] = resolved;
  const url = new URL(`/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/people-payroll/write-plan`, config.privateBaseUrl);
  const body = { kind, values, now: Date.now(), ...(followups.length ? { statements: followups.map(item => ({ kind: item.kind, values: item.values })) } : {}) };
  return planned(await planRequest(url, headers, JSON.stringify(body), config.timeoutMs));
}

async function planRequest(url: URL, headers: Record<string, string>, body: string, timeoutMs: number): Promise<unknown> {
  if (new TextEncoder().encode(body).length > 64 * 1024) return unavailable();
  let response: Response;
  try {
    response = await nativeRequest(url, { method: 'POST', headers, body }, timeoutMs);
  } catch {
    return unavailable();
  }
  if (response.status !== 200) {
    if (response.status >= 400 && response.status < 500) {
      const payload = await response.json().catch((): unknown => null);
      const error = record(payload) ? (payload as Reply).error : undefined;
      throw new ApiError(response.status, error?.code ?? 'NATIVE_PEOPLE_PAYROLL_PLAN_FAILED', error?.message ?? 'The native people-payroll plan was rejected.');
    }
    return unavailable();
  }
  return response.json().catch((): unknown => null);
}

/** Execute one command through the private axum route in a browser WorkContext.
 * An optional workflow receipt envelope preserves replay identity and result. */
export async function nativePpCommand(
  actor: WorkContext,
  kind: string,
  values: unknown[],
  key = keyFor(kind, values),
  now = Date.now(),
  receipt?: NativePpReceiptEnvelope,
  followups: readonly NativePpFollowup[] = [],
): Promise<NativePeoplePayrollResult> {
  const config = configuration();
  const holding =
    config.holdings.find(item => item.holdingSlug === actor.holdingSlug && item.holdingId === actor.holdingId && item.companyId === actor.companyId) ??
    config.holdings.find(item => item.holdingSlug === actor.holdingSlug && item.holdingId === actor.holdingId);
  if (!holding || !identifier(kind) || !/^[A-Za-z0-9:_.-]{8,180}$/.test(key) || followups.length > 64) return unavailable();
  for (const item of followups) {
    if (!identifier(item.kind) || item.values.length === 0 || item.values.length > 64) return unavailable();
  }
  const headers = target(config, holding);
  headers['idempotency-key'] = key;
  headers['x-erpx-context-user'] = actor.userId;
  headers['x-erpx-context-assignment'] = actor.assignmentId;
  headers['x-erpx-context-revision'] = String(actor.authority?.revision ?? 0);
  headers['x-erpx-context-assignment-version'] = String(actor.authority?.assignmentVersion ?? 0);
  const url = new URL(`/api/v1/holdings/${encodeURIComponent(actor.holdingSlug)}/people-payroll/native-command`, config.privateBaseUrl);
  const body = {
    kind,
    values,
    now,
    ...(receipt ? receiptFields(receipt) : {}),
    ...(followups.length ? { statements: followups.map(item => ({ kind: item.kind, values: item.values })) } : {}),
  };
  return post(url, headers, JSON.stringify(body), config.timeoutMs);
}

/** Company-keyed system variant for workers holding no browser WorkContext. */
async function nativePpCommandSystem(
  companyId: string,
  kind: string,
  values: unknown[],
  key = keyFor(kind, values),
  now = Date.now(),
  receipt?: NativePpReceiptEnvelope,
): Promise<NativePeoplePayrollResult> {
  const config = configuration();
  if (!identifier(kind) || !/^[A-Za-z0-9:_.-]{8,180}$/.test(key)) return unavailable();
  // System/worker call sites that lack an explicit Company still bind the same
  // Company id positionally; recover it from the command values. A command with
  // no recoverable Company stays fail-closed instead of guessing a Holding.
  const scoped = currentHoldingId();
  const resolved =
    identifier(companyId)
      ? companyId
      : config.holdings.find((item) => values.some((value) => value === item.companyId))?.companyId ??
        config.holdings.find((item) => item.holdingId === scoped)?.companyId ??
        (config.holdings.length === 1 ? config.holdings[0]!.companyId : undefined);
  if (!resolved) return unavailable();
  const holding = config.holdings.find(item => item.companyId === resolved) ?? config.holdings.find(item => item.holdingId === scoped) ?? config.holdings[0];
  if (!holding) return unavailable();
  const headers = target(config, holding);
  headers['idempotency-key'] = key;
  headers['x-erpx-context-company'] = resolved;
  const url = new URL(`/api/v1/companies/${encodeURIComponent(resolved)}/people-payroll/native-command`, config.privateBaseUrl);
  return post(url, headers, JSON.stringify({ kind, values, now, ...(receipt ? receiptFields(receipt) : {}) }), config.timeoutMs);
}

/** Ledger-only acknowledgement. The owner has already executed the business
 * SQL on the caller's unit; this writes the correlated receipt/audit/outbox
 * and returns the business result rather than a command row shape. */
export async function nativePpLedger(
  actor: WorkContext | undefined,
  companyId: string,
  values: readonly unknown[],
  key: string,
  now: number,
  receipt: NativePpReceiptEnvelope,
): Promise<void> {
  const config = configuration();
  const scoped = currentHoldingId();
  const resolved = identifier(companyId)
    ? companyId
    : config.holdings.find(item => values.some(value => value === item.companyId))?.companyId ??
      config.holdings.find(item => item.holdingId === scoped)?.companyId ??
      (config.holdings.length === 1 ? config.holdings[0]!.companyId : undefined);
  const holding = actor
    ? config.holdings.find(item => item.holdingSlug === actor.holdingSlug && item.holdingId === actor.holdingId && item.companyId === actor.companyId) ??
      config.holdings.find(item => item.holdingSlug === actor.holdingSlug && item.holdingId === actor.holdingId)
    : config.holdings.find(item => item.companyId === resolved) ?? config.holdings.find(item => item.holdingId === scoped) ?? config.holdings[0];
  if (!holding || !identifier(key)) return unavailable();
  const headers = target(config, holding);
  headers['idempotency-key'] = key;
  headers['x-erpx-context-company'] = holding.companyId;
  if (actor) {
    headers['x-erpx-context-user'] = actor.userId;
    headers['x-erpx-context-assignment'] = actor.assignmentId;
    headers['x-erpx-context-revision'] = String(actor.authority?.revision ?? 0);
    headers['x-erpx-context-assignment-version'] = String(actor.authority?.assignmentVersion ?? 0);
  } else {
    headers['x-erpx-context-company'] = holding.companyId;
  }
  const unit = callerUnit.getStore();
  const route = unit ? 'ledger-plan' : 'native-command';
  const url = actor
    ? new URL(`/api/v1/holdings/${encodeURIComponent(actor.holdingSlug)}/people-payroll/${route}`, config.privateBaseUrl)
    : new URL(`/api/v1/companies/${encodeURIComponent(holding.companyId)}/people-payroll/${route}`, config.privateBaseUrl);
  const body = JSON.stringify({ kind: 'pp_command_receipt', values, now, ...receiptFields(receipt) });
  let response: Response;
  try {
    response = await nativeRequest(url, { method: 'POST', headers, body }, config.timeoutMs);
  } catch {
    return unavailable();
  }
  if (response.status !== 200) {
    const payload = await response.json().catch((): unknown => null);
    const error = record(payload) ? (payload as Reply).error : undefined;
    throw new ApiError(response.status, error?.code ?? 'NATIVE_PEOPLE_PAYROLL_LEDGER_FAILED', error?.message ?? 'The native people-payroll ledger was rejected.');
  }
  if (unit) {
    const payload = await response.json().catch((): unknown => null);
    const data = record(payload) && record(payload.data) ? payload.data : null;
    const statements = data && Array.isArray(data.statements) ? data.statements : null;
    const planned = statements?.map(statement => record(statement) && typeof statement.sql === 'string' && Array.isArray(statement.values)
      ? { sql: statement.sql, values: statement.values } : null);
    if (!planned || planned.some(item => item === null))
      throw new ApiError(503, 'NATIVE_PEOPLE_PAYROLL_LEDGER_PLAN_INVALID', 'The native people-payroll ledger plan was invalid.');
    await executeNativePlan(unit.database, planned as Readonly<{ sql: string; values: readonly unknown[] }>[]);
  }
}

/** Owner-planned transaction-local assertion. The Rust guard route returns the
 * fixed `command_assertions` row write for the caller's key and step; this
 * descriptor executes it on the caller's already-open unit. */
export function nativePpGuard(kind: string, key: string, step: string, values: readonly unknown[]): SqlStatement {
  const bound = [...values];
  const context: { companyId?: string; now?: number; db?: SqlDatabase; key?: string; holdingId?: string } = {};
  const plan = async (): Promise<{ sql: string; values: unknown[] }> => {
    const config = configuration();
    const companyId = context.companyId || config.holdings[0]?.companyId || '';
    if (!identifier(kind) || !/^[A-Za-z0-9:_.-]{8,180}$/.test(key) || !identifier(step)) return unavailable();
    const holding = config.holdings.find(item => item.companyId === companyId) ?? config.holdings.find(item => item.holdingId === currentHoldingId()) ?? config.holdings[0];
    if (!holding) return unavailable();
    const headers = target(config, holding);
    headers['idempotency-key'] = key;
    headers['x-erpx-context-company'] = companyId;
    const url = new URL(`/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/people-payroll/guard-plan`, config.privateBaseUrl);
    const body = JSON.stringify({ kind, values: bound, now: context.now ?? Date.now(), operation: step });
    if (new TextEncoder().encode(body).length > 64 * 1024) return unavailable();
    let response: Response;
    try {
      response = await nativeRequest(url, { method: 'POST', headers, body }, config.timeoutMs);
    } catch {
      return unavailable();
    }
    const payload = await response.json().catch((): unknown => null);
    const data = record(payload) && record(payload.data) ? payload.data : null;
    if (response.status !== 200 || !data || typeof data.sql !== 'string' || !Array.isArray(data.values)) {
      if (response.status >= 400 && response.status < 500) {
        const error = record(payload) && record(payload.error) ? payload.error : undefined;
        throw new ApiError(response.status, typeof error?.code === 'string' ? error.code : 'NATIVE_PEOPLE_PAYROLL_GUARD_FAILED', typeof error?.message === 'string' ? error.message : 'The native people-payroll guard was rejected.');
      }
      return unavailable();
    }
    return { sql: data.sql, values: data.values };
  };
  const planStatement = async (): Promise<SqlStatement> => {
    const database = callerUnit.getStore()?.database ?? context.db;
    if (!database) return unavailable();
    return nativeStatement(database, await plan());
  };
  const run = async (): Promise<SqlResult<Record<string, unknown>>> => {
    const statement = await planStatement().then(statement => statement.run());
    return { results: [], success: true, meta: { changes: Number(statement.meta?.changes ?? 1), duration: 0 } };
  };
  const statement: SqlStatement & {
    __nativeWrite: true;
    planStatement: typeof planStatement;
    withContext(next: { companyId?: string; now?: number; db?: SqlDatabase; key?: string; holdingId?: string }): SqlStatement;
  } = {
    __nativeWrite: true,
    planStatement,
    withContext(next) { Object.assign(context, next); return statement; },
    bind(...extra: unknown[]): SqlStatement { bound.push(...extra); return statement; },
    async first<T = Record<string, unknown>>(): Promise<T | null> { await run(); return null; },
    async all<T = Record<string, unknown>>(): Promise<SqlResult<T>> { await run(); return { results: [], success: true, meta: { changes: 1, duration: 0 } }; },
    async run<T = Record<string, unknown>>(): Promise<SqlResult<T>> { const result = await run(); return result as SqlResult<T>; },
    async raw<T = unknown[]>(): Promise<T[]> { await run(); return [] as T[]; },
  };
  return statement;
}

/** Owner-planned caller-unit lock or transaction wrapper. The Rust lock route
 * returns the fixed statement; this descriptor executes it on the caller's
 * already-open unit. */
export function nativePpLock(
  kind: string,
  values: readonly unknown[],
): SqlStatement & { withContext(next: { companyId?: string; now?: number; db?: SqlDatabase }): SqlStatement } {
  const bound = [...values];
  const context: { companyId?: string; now?: number; db?: SqlDatabase } = {};
  const load = async (): Promise<SqlResult<Record<string, unknown>>> => {
    const config = configuration();
    const companyId = context.companyId ?? '';
    if (!identifier(kind)) return unavailable();
    // System workers without a Company still need global locks; use the same
    // configured holding fallback as the read transport.
    const holding = config.holdings.find(item => item.companyId === companyId) ?? config.holdings[0];
    if (!holding) return unavailable();
    const headers = target(config, holding);
    const key = `pp-lock-${createHash('sha256').update(kind).update('\0').update(JSON.stringify(bound)).digest('hex').slice(0, 32)}`;
    headers['idempotency-key'] = key;
    headers['x-erpx-context-company'] = companyId || holding.companyId;
    const url = new URL(`/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/people-payroll/lock-plan`, config.privateBaseUrl);
    const body = JSON.stringify({ kind, values: bound, now: context.now ?? Date.now() });
    let response: Response;
    try {
      response = await nativeRequest(url, { method: 'POST', headers, body }, config.timeoutMs);
    } catch {
      return unavailable();
    }
    const payload = await response.json().catch((): unknown => null);
    const data = record(payload) && record(payload.data) ? payload.data : null;
    if (response.status !== 200 || !data || typeof data.sql !== 'string' || !Array.isArray(data.values)) {
      if (response.status >= 400 && response.status < 500) {
        const error = record(payload) && record(payload.error) ? payload.error : undefined;
        throw new ApiError(response.status, typeof error?.code === 'string' ? error.code : 'NATIVE_PEOPLE_PAYROLL_LOCK_FAILED', typeof error?.message === 'string' ? error.message : 'The native people-payroll lock was rejected.');
      }
      return unavailable();
    }
    const database = callerUnit.getStore()?.database ?? context.db;
    if (!database) return unavailable();
    const statements = [{ sql: data.sql, values: data.values.map(value => value !== null && typeof value === 'object' ? JSON.stringify(value) : value) }];
    const results = await executeNativePlan(database, statements);
    return results[0] ?? { results: [], success: true, meta: { changes: 0, duration: 0 } };
  };
  const statement: SqlStatement & {
    __nativeWrite: true;
    withContext(next: { companyId?: string; now?: number; db?: SqlDatabase }): SqlStatement;
  } = {
    __nativeWrite: true,
    withContext(next) { Object.assign(context, next); return statement; },
    bind(...extra: unknown[]): SqlStatement { bound.push(...extra); return statement; },
    async first<T = Record<string, unknown>>(column?: string): Promise<T | null> {
      const result = await load();
      const row = result.results[0] as Record<string, unknown> | undefined;
      if (!row) return null;
      return (column ? row[column] : row) as T;
    },
    async all<T = Record<string, unknown>>(): Promise<SqlResult<T>> {
      const result = await load();
      return { results: result.results as T[], success: true, meta: result.meta };
    },
    async run<T = Record<string, unknown>>(): Promise<SqlResult<T>> {
      const result = await load();
      return { results: result.results as T[], success: true, meta: result.meta };
    },
    async raw<T = unknown[]>(): Promise<T[]> {
      const result = await load();
      return result.results as T[];
    },
  };
  return statement;
}

/** QueryResult-compatible view for Postgres-style call sites. The command
 * carries no SQL; only the kind and positional values cross the wire. */
export async function nativePpQuery<T = Record<string, unknown>>(
  kind: string,
  values: unknown[],
  key?: string,
  now?: number,
): Promise<{ rows: T[]; rowCount: number; command: string }> {
  const config = configuration();
  if (config.holdings.length !== 1) return unavailable();
  const unit = callerUnit.getStore();
  if (unit) {
    // Inside the caller's open unit the PDA-held connection would wait
    // on the caller's own row locks (and commit outside the caller's
    // rollback). Plan the owner SQL and execute it here instead; the
    // PDA execute path writes no receipt, so none is written here.
    const plan = await nativePpPlanSystem('', kind, values);
    const results = await executeNativePlan(unit.database, plan);
    return { rows: [] as T[], rowCount: results.reduce((sum, result) => sum + result.meta.changes, 0), command: '' };
  }
  const result = await nativePpCommandSystem(config.holdings[0]!.companyId, kind, values, key, now);
  return { rows: result.rows as T[], rowCount: result.rowCount, command: '' };
}

async function nativePpReceipt(
  context: ShmContext,
  kind: string,
  values: readonly unknown[],
  key: string,
  rows: number,
): Promise<void> {
  const actor = context.actor;
  const operation = kind;
  const recordId = kind;
  // The receipt fingerprint is always 64 hex; the idempotency key may carry a
  // deterministic prefix for worker-generated effects.
  const requestHash = /^[0-9a-f]{64}$/.test(key)
    ? key
    : createHash('sha256').update(key).digest('hex');
  const result = { kind, rows };
  const companyId = context.companyId ||
    configuration().holdings.find(item => values.some(value => value === item.companyId))?.companyId ||
    '';
  const authority = actor
    ? {
        companyId: actor.companyId,
        assignmentId: actor.assignmentId,
        revision: actor.authority?.revision ?? 0,
        assignmentVersion: actor.authority?.assignmentVersion ?? 0,
      }
    : { companyId, assignmentId: '', revision: 0, assignmentVersion: 0 };
  const receipt = { operation, recordId, requestHash, result, authority };
  const receiptValues = [operation, recordId, requestHash, JSON.stringify(result), JSON.stringify(authority), '1', actor?.userId ?? 'system', key];
  await nativePpLedger(actor, companyId, receiptValues, key, context.now ?? Date.now(), receipt);
}

type ShmContext = Readonly<{ companyId?: string; actor?: WorkContext; key?: string; now?: number; db?: SqlDatabase }>;

/** D1-compatible statement shim whose terminal methods route to the axum
 * command route. It never prepares or executes SQL in TypeScript. */
export function nativePpStatement(kind: string, context: ShmContext = {}): SqlStatement {
  const bound: unknown[] = [];
  const run = async (): Promise<SqlResult<Record<string, unknown>>> => {
    const values = bound.slice();
    const key = context.key ?? keyFor(kind, values);
    const unit = callerUnit.getStore();
    // A native effect driven by another owner carries the caller unit as
    // explicit context instead of the People Payroll AsyncLocalStorage store.
    const database = unit?.database ?? context.db;
    if (database) {
      const plan = context.actor
        ? await nativePpPlan(context.actor, kind, values)
        : await nativePpPlanSystem(context.companyId ?? '', kind, values);
      const results = await executeNativePlan(database, plan);
      const rows = results.reduce((sum, result) => sum + result.meta.changes, 0);
      if (unit?.ledger) await nativePpReceipt(context, kind, values, key, rows);
      return { results: [], success: true, meta: { changes: rows, duration: 0 } };
    }
    const result = context.actor
      ? await nativePpCommand(context.actor, kind, values, key, context.now ?? Date.now())
      : await nativePpCommandSystem(context.companyId ?? '', kind, values, key, context.now ?? Date.now());
    return { results: result.rows as Record<string, unknown>[], success: true, meta: { changes: result.rowCount, duration: 0 } };
  };
  const statement: SqlStatement & {
    __nativeWrite: true;
    withContext(next: { companyId?: string; now?: number; db?: SqlDatabase }): SqlStatement;
  } = {
    __nativeWrite: true,
    withContext(next) { Object.assign(context, next); return statement; },
    bind(...values: unknown[]): SqlStatement {
      bound.push(...values);
      return statement;
    },
    async first<T = Record<string, unknown>>(column?: string): Promise<T | null> {
      const result = await run();
      const row = result.results[0] as Record<string, unknown> | undefined;
      if (!row) return null;
      if (column) return (row[column] ?? null) as T;
      return row as T;
    },
    async all<T = Record<string, unknown>>(): Promise<SqlResult<T>> {
      const result = await run();
      return { results: result.results as T[], success: true, meta: result.meta };
    },
    async run<T = Record<string, unknown>>(): Promise<SqlResult<T>> {
      const result = await run();
      return { results: result.results as T[], success: true, meta: result.meta };
    },
    async raw<T = unknown[]>(): Promise<T[]> {
      const result = await run();
      return result.results as T[];
    },
  };
  Object.defineProperty(statement, nativeWrite, { value: { kind, values: bound } });
  return statement;
}
