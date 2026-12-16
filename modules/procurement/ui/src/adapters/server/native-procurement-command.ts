import 'server-only';
import { createHash } from 'node:crypto';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import type { SqlResult, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';

/**
 * Strict server-side client for the native Procurement axum command route. This is
 * the only write transport for the migrated statement kinds: it carries no SQL
 * and offers no TypeScript fallback. The route executes the owner Postgres
 * statement inside the caller's unit with the receipt/audit/outbox ledger. A
 * missing transport or invalid reply fails closed.
 */
type Holding = Readonly<{ origin: string; holdingSlug: string; holdingId: string; companyId: string }>;
type Settings = Readonly<{ privateBaseUrl: string; timeoutMs: number; holdings: readonly Holding[] }>;
type Reply = Readonly<{ data?: { kind?: unknown; rows?: unknown }; error?: { code?: string; message?: string } }>;
export type NativeProcurementResult = Readonly<{ rows: Record<string, unknown>[]; rowCount: number; kind: string }>;

/** Workflow-compatible receipt envelope carried by one native write. The kind
 * still selects the owner SQL; these fields only supply replay identity. */
export type NativeProcurementReceiptEnvelope = Readonly<{
  operation: string;
  recordId: string;
  requestHash: string;
  result: unknown;
  authority: Record<string, unknown>;
}>;

/** One fixed follow-up statement in a bounded owner command family. */
export type NativeProcurementFollowup = Readonly<{ kind: string; values: readonly unknown[] }>;

const nativeWrite = Symbol('nativeProcurementWrite');
export type NativeProcurementWrite = Readonly<{ kind: string; values: unknown[] }>;

/** Identify the single owner-native write inside a prepared effect list. */
export function nativeProcurementWriteOf(value: unknown): NativeProcurementWrite | null {
  if (!value || typeof value !== 'object') return null;
  const marker = (value as Record<PropertyKey, unknown>)[nativeWrite];
  if (!marker || typeof marker !== 'object') return null;
  const kind = (marker as { kind?: unknown }).kind;
  const values = (marker as { values?: unknown }).values;
  return typeof kind === 'string' && Array.isArray(values)
    ? { kind, values: values.slice() }
    : null;
}

const unavailable = (): never => { throw new ApiError(503, 'PROCUREMENT_NATIVE_COMMAND_UNAVAILABLE', 'The native Procurement service is unavailable.'); };
const record = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === 'object' && !Array.isArray(v);
const identifier = (v: unknown): v is string => typeof v === 'string' && v.length > 0 && new TextEncoder().encode(v).length <= 200;
const reservedPorts = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);

function configuration(): Settings {
  const raw = process.env.ERPX_NATIVE_PROCUREMENT_CONFIG;
  if (!raw) return unavailable();
  let value: unknown;
  try { value = JSON.parse(raw); } catch { return unavailable(); }
  if (!record(value) || typeof value.privateBaseUrl !== 'string' || !Array.isArray(value.holdings)) return unavailable();
  const timeoutMs = value.timeoutMs;
  if (typeof timeoutMs !== 'number' || !Number.isSafeInteger(timeoutMs) || timeoutMs < 250 || timeoutMs > 30000) return unavailable();
  let base: URL;
  try { base = new URL(value.privateBaseUrl); } catch { return unavailable(); }
  const port = Number(base.port);
  if (base.protocol !== 'http:' || !['127.0.0.1', '[::1]'].includes(base.hostname) || !base.port || reservedPorts.has(port) || (port >= 3200 && port <= 3299) || base.username || base.password || value.privateBaseUrl !== base.origin) return unavailable();
  const holdings = value.holdings.map((item: unknown) => {
    if (!record(item) || typeof item.origin !== 'string' || typeof item.holdingSlug !== 'string' || typeof item.holdingId !== 'string' || typeof item.companyId !== 'string') return unavailable();
    let origin: URL;
    try { origin = new URL(item.origin); } catch { return unavailable(); }
    if (origin.protocol !== 'https:' || item.origin !== origin.origin || origin.username || origin.password || !identifier(item.companyId) || !/^[a-z0-9_-]+$/.test(item.holdingSlug)) return unavailable();
    return { origin: item.origin, holdingSlug: item.holdingSlug, holdingId: item.holdingId, companyId: item.companyId };
  });
  if (holdings.length < 1 || holdings.length > 64) return unavailable();
  return { privateBaseUrl: value.privateBaseUrl, holdings, timeoutMs };
}

function reply(value: unknown): NativeProcurementResult {
  if (!record(value)) return unavailable();
  const body = value as Reply;
  if (!record(body.data) || typeof body.data.kind !== 'string' || !Number.isSafeInteger(body.data.rows) || Number(body.data.rows) < 0) return unavailable();
  return { rows: [], rowCount: Number(body.data.rows), kind: body.data.kind };
}

function keyFor(kind: string, values: readonly unknown[]): string {
  return 'PROCUREMENT_NATIVE:native:' + createHash('sha256').update(kind).update('\u0000').update(JSON.stringify(values)).digest('hex');
}

/** Strict bounds mirroring the Rust owner-command envelope parser. */
function receiptFields(receipt: NativeProcurementReceiptEnvelope): Record<string, unknown> {
  if (
    !/^[A-Za-z0-9_.-]{1,180}$/.test(receipt.operation) ||
    typeof receipt.recordId !== 'string' || receipt.recordId.length < 1 || receipt.recordId.length > 200 ||
    /[\x00-\x1f]/.test(receipt.recordId) ||
    !/^[0-9a-f]{64}$/.test(receipt.requestHash) ||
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

function target(config: Settings, holding: Holding, companyId: string): Record<string, string> {
  return {
    host: new URL(holding.origin).host,
    origin: holding.origin,
    'content-type': 'application/json',
    accept: 'application/json',
    'cache-control': 'no-cache',
    'idempotency-key': '',
    'x-erpx-context-company': companyId,
    'x-erpx-context-holding': holding.holdingId,
  };
}

async function post(url: URL, headers: Record<string, string>, body: string, timeoutMs: number): Promise<NativeProcurementResult> {
  if (new TextEncoder().encode(body).length > 256 * 1024) return unavailable();
  let response: Response;
  try { response = await fetch(url, { method: 'POST', headers, body, cache: 'no-store', redirect: 'error', signal: AbortSignal.timeout(timeoutMs) }); }
  catch { return unavailable(); }
  if (response.status !== 200 || response.headers.get('content-type')?.split(';')[0]?.trim() !== 'application/json') {
    void response.body?.cancel().catch(() => undefined);
    if (response.status >= 400 && response.status < 500) {
      const payload = await response.json().catch((): unknown => null);
      const err = record(payload) ? (payload as Reply).error : undefined;
      throw new ApiError(response.status, err?.code ?? 'PROCUREMENT_NATIVE_COMMAND_FAILED', err?.message ?? 'The native Procurement command was rejected.');
    }
    return unavailable();
  }
  return reply(await response.json().catch((): unknown => null));
}

export function nativeProcurementStatementAvailable(): boolean { return process.env.ERPX_NATIVE_PROCUREMENT_CONFIG !== undefined; }

export async function PROCUREMENT_NATIVECommand(
  actor: WorkContext, kind: string, values: unknown[], key = keyFor(kind, values), now = Date.now(),
  receipt?: NativeProcurementReceiptEnvelope, followups: readonly NativeProcurementFollowup[] = [],
): Promise<NativeProcurementResult> {
  const config = configuration();
  const holding = config.holdings.find(h => h.holdingSlug === actor.holdingSlug && h.holdingId === actor.holdingId);
  if (!holding || !identifier(kind) || !/^[A-Za-z0-9:_.-]{8,180}$/.test(key) || followups.length > 64) return unavailable();
  for (const item of followups) {
    if (!identifier(item.kind) || item.values.length === 0 || item.values.length > 64) return unavailable();
  }
  const headers = target(config, holding, actor.companyId);
  headers['idempotency-key'] = key;
  headers['x-erpx-context-assignment'] = actor.assignmentId;
  if (actor.authority) {
    headers['x-erpx-context-user'] = actor.userId;
    headers['x-erpx-context-revision'] = String(actor.authority.revision);
    headers['x-erpx-context-assignment-version'] = String(actor.authority.assignmentVersion);
  }
  if (actor.branchId) headers['x-erpx-workspace-branch'] = actor.branchId;
  if (actor.departmentId) headers['x-erpx-workspace-department'] = actor.departmentId;
  const url = new URL(`/api/v1/holdings/${encodeURIComponent(actor.holdingSlug)}/procurement/native-command`, config.privateBaseUrl);
  const body = {
    kind,
    values,
    now,
    ...(receipt ? receiptFields(receipt) : {}),
    ...(followups.length ? { statements: followups.map(item => ({ kind: item.kind, values: item.values })) } : {}),
  };
  return post(url, headers, JSON.stringify(body), config.timeoutMs);
}

export async function PROCUREMENT_NATIVECommandSystem(
  companyId: string, kind: string, values: unknown[], key = keyFor(kind, values), now = Date.now(),
): Promise<NativeProcurementResult> {
  const config = configuration();
  if (!identifier(kind) || !/^[A-Za-z0-9:_.-]{8,180}$/.test(key)) return unavailable();
  const holding = config.holdings.find(h => h.companyId === companyId) ?? (config.holdings.length === 1 ? config.holdings[0] : undefined);
  if (!holding || (companyId && !identifier(companyId))) return unavailable();
  const headers = target(config, holding, companyId || holding.companyId);
  headers['idempotency-key'] = key;
  const url = new URL(`/api/v1/companies/${encodeURIComponent(companyId || holding.companyId)}/procurement/native-command`, config.privateBaseUrl);
  return post(url, headers, JSON.stringify({ kind, values, now }), config.timeoutMs);
}

type ShmContext = Readonly<{ companyId?: string; actor?: WorkContext; key?: string; now?: number }>;

/** D1-compatible statement shim whose terminal methods route to the axum
 * command route. It never prepares or executes SQL in TypeScript. */
export function nativeProcurementStatement(kind: string, context: ShmContext = {}): SqlStatement {
  const bound: unknown[] = [];
  const run = async (): Promise<SqlResult<Record<string, unknown>>> => {
    const values = bound.slice();
    const key = context.key ?? keyFor(kind, values);
    const result = context.actor
      ? await PROCUREMENT_NATIVECommand(context.actor, kind, values, key, context.now ?? Date.now())
      : await PROCUREMENT_NATIVECommandSystem(context.companyId ?? '', kind, values, key, context.now ?? Date.now());
    return { results: result.rows as Record<string, unknown>[], success: true, meta: { changes: result.rowCount, duration: 0 } };
  };
  const statement: SqlStatement = {
    bind(...values: unknown[]): SqlStatement { bound.push(...values); return statement; },
    async first<T = Record<string, unknown>>(column?: string): Promise<T | null> {
      const result = await run();
      const row = result.results[0] as Record<string, unknown> | undefined;
      if (!row) return null;
      if (column) return (row[column] ?? null) as T;
      return row as T;
    },
    async all<T = Record<string, unknown>>(): Promise<SqlResult<T>> {
      const result = await run();
      return { results: result.results as T[], success: true, meta: { changes: result.meta.changes, duration: result.meta.duration } };
    },
    async run<T = Record<string, unknown>>(): Promise<SqlResult<T>> {
      const result = await run();
      return { results: result.results as T[], success: true, meta: { changes: result.meta.changes, duration: result.meta.duration } };
    },
    async raw<T = unknown[]>(): Promise<T[]> { return [] as T[]; },
  };
  Object.defineProperty(statement, nativeWrite, { value: { kind, values: bound } });
  return statement;
}
