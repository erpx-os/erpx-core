import 'server-only';
import { createHash } from 'node:crypto';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { nativeRequest } from '@erpx/platform-runtime-server/public/native-http';
import type { SqlDatabase, SqlResult } from '@erpx/platform-runtime-server/public/runtime/types';
import { executeNativePlan } from '@erpx/platform-runtime-server/public/native-plan';
export { executeNativePlan } from '@erpx/platform-runtime-server/public/native-plan';

/**
 * Strict owner transport for the native People Payroll `command-plan` read route.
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
  throw new ApiError(503, 'PEOPLE_PAYROLL_NATIVE_READ_UNAVAILABLE', 'The native People Payroll read service is unavailable.');
};
const record = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === 'object' && !Array.isArray(v);
const reservedPorts = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);

function configuration(): Settings {
  const raw = process.env.ERPX_NATIVE_PEOPLE_PAYROLL_CONFIG;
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

/** Execute an owner-authored plan on the caller's already-open unit. The SQL
 * text comes only from the owner plan route; this transport normalizes JSON
 * values for the caller driver. */
/** Plan an owner read in Rust and run it on the caller's open unit. Pure read:
 * the kind selects the SQL; only routing-scoped values cross the wire. */
type NativePeoplePayrollReadPlan = { sql: string; values: unknown[] };

async function fetchReadPlans(kind: string, values: readonly unknown[], runtimePredicate?: string): Promise<NativePeoplePayrollReadPlan[] | null> {
  const config = configuration();
  const holding = config.holdings[0]!;
  const key = 'pp-read-' + createHash('sha256').update(kind).update('\u0000').update(JSON.stringify(values)).update('\u0000').update(runtimePredicate ?? '').digest('hex').slice(0, 32);
  const url = new URL(`/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/people-payroll/command-plan`, config.privateBaseUrl);
  let response: Response;
  try {
    response = await nativeRequest(url, {
      method: 'POST',
      headers: {
        host: new URL(holding.origin).host,
        origin: holding.origin,
        'content-type': 'application/json',
        accept: 'application/json',
        'cache-control': 'no-cache',
        'idempotency-key': key,
        'x-erpx-context-company': holding.companyId,
      },
      body: JSON.stringify({ kind, values, now: Date.now(), ...(runtimePredicate !== undefined ? { runtimePredicate } : {}) }),
    }, config.timeoutMs);
  } catch { return null; }
  if (response.status !== 200) {
    void response.body?.cancel().catch(() => undefined);
    const payload = await response.json().catch((): unknown => null);
    const err = record(payload) ? (payload as { error?: { code?: string; message?: string } }).error : undefined;
    if (response.status >= 400 && response.status < 500) {
      throw new ApiError(response.status, err?.code ?? 'PEOPLE_PAYROLL_NATIVE_READ_FAILED', err?.message ?? 'The native People Payroll read was rejected.');
    }
    return null;
  }
  const payload = await response.json().catch((): unknown => null);
  const statements = record(payload) ? (payload as { data?: { statements?: unknown } }).data?.statements : undefined;
  if (!Array.isArray(statements) || statements.length !== 1) return null;
  const planned: NativePeoplePayrollReadPlan[] = [];
  for (const statement of statements) {
    if (!record(statement) || typeof statement.sql !== 'string' || !Array.isArray(statement.values)) return null;
    planned.push({ sql: statement.sql, values: statement.values });
  }
  return planned;
}

/** Fetch an owner-planned read without executing it. Callers that must preserve
 * a caller-unit placeholder style (for example `$n`) execute the plan on their
 * own client. */
export async function nativePeoplePayrollReadPlan(kind: string, values: readonly unknown[], runtimePredicate?: string): Promise<NativePeoplePayrollReadPlan | null> {
  return (await fetchReadPlans(kind, values, runtimePredicate))?.[0] ?? null;
}

export async function nativePeoplePayrollReadAll<T>(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
  runtimePredicate?: string,
): Promise<SqlResult<T>> {
  const planned = await fetchReadPlans(kind, values, runtimePredicate);
  if (!planned) return unavailable();
  const results = await executeNativePlan<T>(db, planned);
  return results[0] ?? { results: [], success: true, meta: { changes: 0, duration: 0 } };
}
