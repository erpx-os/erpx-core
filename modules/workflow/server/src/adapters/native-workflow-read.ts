import 'server-only';
import { randomUUID } from 'node:crypto';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { executeNativeAll, executeNativeFirst, executeNativeRun, nativeStatement } from '@erpx/platform-runtime-server/public/native-plan';
import type { SqlDatabase, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';

/**
 * Strict owner transport for the mounted native Workflow `wave3-command`
 * planner. The owner Rust registry resolves a fixed read `kind` to one exact
 * read statement; this bridge emits no SQL, accepts no SQL from a caller and executes
 * the returned statement on the caller's already-open unit so the read observes
 * uncommitted effects in the caller's serializable transaction. Read kinds
 * carry no receipt/audit/outbox ledger. Missing configuration or any failed
 * configured request fails closed with no TypeScript fallback.
 */
type Settings = Readonly<{
  privateBaseUrl: string;
  timeoutMs: number;
  systemHoldingId?: string;
  holdings?: readonly Readonly<{ holdingId: string; origin: string }>[];
}>;
type Planned = { sql: string; values: unknown[] };

const unavailable = (): never => {
  throw new ApiError(503, 'NATIVE_WORKFLOW_READ_UNAVAILABLE', 'The native Workflow reader is unavailable.');
};
const record = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === 'object' && !Array.isArray(v);
const reservedPorts = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);

function configuration(): Settings {
  const raw = process.env.ERPX_NATIVE_WORKFLOW_WAVE3_CONFIG;
  if (!raw) return unavailable();
  let value: unknown;
  try { value = JSON.parse(raw); } catch { return unavailable(); }
  if (!record(value) || typeof value.privateBaseUrl !== 'string') return unavailable();
  if (typeof value.timeoutMs !== 'number' || !Number.isSafeInteger(value.timeoutMs) || value.timeoutMs < 250 || value.timeoutMs > 30_000) return unavailable();
  let base: URL;
  try { base = new URL(value.privateBaseUrl); } catch { return unavailable(); }
  const port = Number(base.port);
  if (
    base.protocol !== 'http:' || !['127.0.0.1', '[::1]'].includes(base.hostname) || !base.port ||
    reservedPorts.has(port) || (port >= 3200 && port <= 3299) || base.username || base.password ||
    value.privateBaseUrl !== base.origin
  ) return unavailable();
  const holdings = Array.isArray(value.holdings)
    ? value.holdings.filter((item): item is Readonly<{ holdingId: string; origin: string }> =>
        record(item) && typeof item.holdingId === 'string' && typeof item.origin === 'string')
    : undefined;
  return {
    privateBaseUrl: base.origin,
    timeoutMs: value.timeoutMs,
    systemHoldingId: typeof value.systemHoldingId === 'string' ? value.systemHoldingId : undefined,
    holdings,
  };
}

/** Ask the owner to plan one read; only the typed kind, its positional values
 * and the Company scope cross the wire. The reply is validated to carry one
 * owner-authored statement with an exact bind list. */
async function plan(kind: string, values: readonly unknown[], companyId: string): Promise<Planned> {
  if (!/^[a-z0-9_]{3,80}$/.test(kind) || values.length < 1 || values.length > 64 ||
      !companyId || companyId.length > 200) return unavailable();
  const config = configuration();
  const url = new URL(`/api/v1/companies/${encodeURIComponent(companyId)}/workflow/wave3-command`, config.privateBaseUrl);
  let response: Response;
  try {
    response = await fetch(url, {
      method: 'POST',
      headers: {
        'content-type': 'application/json',
        accept: 'application/json',
        'cache-control': 'no-cache',
        'idempotency-key': randomUUID(),
        'x-erpx-context-company': companyId,
      },
      body: JSON.stringify({ kind, values, now: Date.now() }),
      cache: 'no-store',
      redirect: 'error',
      signal: AbortSignal.timeout(config.timeoutMs),
    });
  } catch { return unavailable(); }
  if (response.status !== 200) {
    void response.body?.cancel().catch(() => undefined);
    return unavailable();
  }
  const payload = await response.json().catch((): unknown => null);
  const data = record(payload) && record(payload.data) ? payload.data : null;
  if (!data || typeof data.sql !== 'string' || !Array.isArray(data.values) || data.values.length > 64) return unavailable();
  const planned = data.sql as string;
  if (!/^\s*select\b/i.test(planned) || /;\s*\S/.test(planned)) return unavailable();
  if (planned.split('?').length - 1 !== data.values.length) return unavailable();
  return { sql: planned, values: data.values };
}

/** Planned owner read returning all rows, executed on the caller's unit. */
export async function nativeWorkflowReadAll<T>(
  kind: string,
  values: readonly unknown[],
  companyId: string,
  db: SqlDatabase,
): Promise<T[]> {
  const statement = await plan(kind, values, companyId);
  return (await executeNativeAll<T>(db, statement)).results;
}

/** Planned owner read returning a single row (retired `.first()` parity). */
export async function nativeWorkflowReadFirst<T>(
  kind: string,
  values: readonly unknown[],
  companyId: string,
  db: SqlDatabase,
): Promise<T | null> {
  const statement = await plan(kind, values, companyId);
  return executeNativeFirst<T>(db, statement);
}

/**
 * Plan one fixed owner statement through the system-scope wave3 route for
 * config-free caller-unit ports (point reads, the assertion clear and the
 * held source statements). No company id crosses the wire; the reply is
 * validated to carry one owner-authored statement whose head matches the
 * caller's expected verb family and whose placeholders exactly bind.
 */
async function planSystem(kind: string, values: readonly unknown[], head: RegExp): Promise<Planned> {
  if (!/^[a-z0-9_]{3,80}$/.test(kind) || values.length > 64) return unavailable();
  const config = configuration();
  const holdingId = config.systemHoldingId;
  const holding = holdingId ? config.holdings?.find(item => item.holdingId === holdingId) : undefined;
  if (!holdingId || holdingId.length > 200 || !holding) return unavailable();
  const url = `${config.privateBaseUrl}/api/v1/holdings/${encodeURIComponent(holdingId)}/workflow/wave3-command-by-holding`;
  let response: Response;
  try {
    response = await fetch(url, {
      method: 'POST',
      headers: {
        'content-type': 'application/json',
        'cache-control': 'no-cache',
        'idempotency-key': randomUUID(),
        'x-erpx-context-holding': holdingId,
      },
      body: JSON.stringify({ kind, values, now: Date.now() }),
      cache: 'no-store',
      redirect: 'error',
      signal: AbortSignal.timeout(config.timeoutMs),
    });
  } catch { return unavailable(); }
  if (response.status !== 200) {
    void response.body?.cancel().catch(() => undefined);
    return unavailable();
  }
  const payload = await response.json().catch((): unknown => null);
  const data = record(payload) && record(payload.data) ? payload.data : null;
  if (!data || typeof data.sql !== 'string' || !Array.isArray(data.values) || data.values.length > 64) return unavailable();
  const planned = data.sql as string;
  if (!head.test(planned) || /;\s*\S/.test(planned)) return unavailable();
  if (planned.split('?').length - 1 !== data.values.length) return unavailable();
  return { sql: planned, values: data.values };
}

/**
 * Plan one owner-owned read fragment through the system-scope wave3 route
 * and return its exact SQL text for splicing into the caller's statement.
 * Fragment kinds carry no binds: zero-input kinds ride the wire with their
 * self-selector, input kinds carry only closed selector values and trusted
 * owner spans. Literal placeholders inside a fragment stay for the caller's
 * own binds. Zero-input fragments are planned once and cached; a rejected
 * plan evicts so the next call retries.
 */
async function planFragment(kind: string, values: readonly unknown[]): Promise<string> {
  if (!/^wf_native_frag_[a-z0-9_]{3,64}$/.test(kind) || values.length > 64) return unavailable();
  const config = configuration();
  const holdingId = config.systemHoldingId;
  const holding = holdingId ? config.holdings?.find(item => item.holdingId === holdingId) : undefined;
  if (!holdingId || holdingId.length > 200 || !holding) return unavailable();
  const wireValues = values.length ? values : [kind];
  const url = `${config.privateBaseUrl}/api/v1/holdings/${encodeURIComponent(holdingId)}/workflow/wave3-command-by-holding`;
  let response: Response;
  try {
    response = await fetch(url, {
      method: 'POST',
      headers: {
        'content-type': 'application/json',
        'cache-control': 'no-cache',
        'idempotency-key': randomUUID(),
        'x-erpx-context-holding': holdingId,
      },
      body: JSON.stringify({ kind, values: wireValues, now: Date.now() }),
      cache: 'no-store',
      redirect: 'error',
      signal: AbortSignal.timeout(config.timeoutMs),
    });
  } catch { return unavailable(); }
  if (response.status !== 200) {
    void response.body?.cancel().catch(() => undefined);
    return unavailable();
  }
  const payload = await response.json().catch((): unknown => null);
  const data = record(payload) && record(payload.data) ? payload.data : null;
  if (!data || typeof data.sql !== 'string' || !Array.isArray(data.values) || data.values.length !== 0) return unavailable();
  const planned = data.sql as string;
  if (!planned || planned.length > 65536 || /;\s*\S/.test(planned)) return unavailable();
  return planned;
}

const fragmentCache = new Map<string, Promise<string>>();

/** Planned fragment SQL for one `wf_native_frag_*` kind; zero-input and
 * single-selector kinds are cached per kind plus selector. */
export function nativeWorkflowFragmentSql(kind: string, values: readonly unknown[] = []): Promise<string> {
  const cacheable = values.length === 0 || (values.length === 1 && typeof values[0] === 'string');
  if (!cacheable) return planFragment(kind, values);
  const cacheKey = values.length ? `${kind}:${values[0] as string}` : kind;
  let planned = fragmentCache.get(cacheKey);
  if (!planned) {
    planned = planFragment(kind, values);
    planned.catch(() => fragmentCache.delete(cacheKey));
    fragmentCache.set(cacheKey, planned);
  }
  return planned;
}

/**
 * Db-bound planned statement: planning is lazy on first use, then the fixed
 * owner statement executes on the bound caller connection. This preserves
 * the synchronous statement shape of the retired JSON-contract reads (callers
 * still invoke `.first()` / `.all()` / `.run()` directly) and the caller-unit
 * execution of the assertion clear, whose boundary runners accept sql-less
 * run-capable statements. No planner configuration fails closed at first use.
 */
function plannedStatement(db: SqlDatabase, kind: string, values: readonly unknown[], head: RegExp): SqlStatement {
  let planned: Promise<Planned> | undefined;
  const planOnce = () => (planned ??= planSystem(kind, values, head));
  const statement: SqlStatement = {
    bind(...extra) { return plannedStatement(db, kind, [...values, ...extra], head); },
    async first<T>(column?: string) { return executeNativeFirst<T>(db, await planOnce(), column); },
    async all<T>() { return executeNativeAll<T>(db, await planOnce()); },
    async run<T>() { return executeNativeRun<T>(db, await planOnce()); },
    async raw<T>(options?: { columnNames?: boolean }) { return nativeStatement(db, await planOnce()).raw<T>(options); },
  };
  return statement;
}

/** Db-bound planned read for the config-free point-read ports. */
export function nativePlannedRead(db: SqlDatabase, kind: string, values: readonly unknown[]): SqlStatement {
  return plannedStatement(db, kind, values, /^\s*select\b/i);
}

/** Db-bound planned assertion clear on the caller's own unit. */
export function nativePlannedClear(db: SqlDatabase, values: readonly unknown[]): SqlStatement {
  return plannedStatement(db, 'wf_native_command_assertion_clear', values, /^\s*delete\b/i);
}

/** Plan one fixed held source statement and prepare it for the caller's open
 * unit. The caller batches the returned statement, preserving lock order. */
export async function nativePlannedLock(db: SqlDatabase, kind: string): Promise<SqlStatement> {
  if (!/^wf_native_lock_[a-z0-9_]{1,100}$/.test(kind)) return unavailable();
  return nativeStatement(db, await planSystem(kind, [], /^\s*lock\s+table\b/i));
}
