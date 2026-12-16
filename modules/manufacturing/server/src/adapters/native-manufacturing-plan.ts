import "server-only";
import { createHash } from "node:crypto";
import { nativeStatement } from "@erpx/platform-runtime-server/public/native-plan";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import type { SqlDatabase, SqlResult, SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";

/**
 * Strict owner transport for the native Manufacturing caller-unit write-plan
 * route.
 *
 * The axum owner resolves one allow-listed fixed-write kind against its
 * frozen registry and returns the exact statement plus validated positional
 * values. This bridge emits no query text and accepts none from a caller.
 * Planning stays deferred until the returned descriptor runs on the caller's
 * already-open unit (the same lazy shape as the owner guards), so bind order
 * and transaction scope are unchanged. Missing configuration or any
 * configured failure fails closed with no TypeScript fallback; the SQL text
 * formerly read from `manufacturing-caller-unit-plans.json` here is now
 * Rust-owned only (`include_str!`).
 */
export const MANUFACTURING_WRITE_ORDER_VERSION_STEP = "manufacturing_write_order_version_step";
export const MANUFACTURING_WRITE_SPECIFICATION_VERSION_STEP = "manufacturing_write_specification_version_step";

type Holding = Readonly<{ origin: string; holdingSlug: string; holdingId?: string }>;
type Settings = Readonly<{ base: string; timeoutMs: number; holdings: readonly Holding[] }>;

/** Closed write kinds and their exact positional arity (owner re-validates). */
const WRITE_ARITY: Readonly<Record<string, number>> = {
  [MANUFACTURING_WRITE_ORDER_VERSION_STEP]: 3,
  [MANUFACTURING_WRITE_SPECIFICATION_VERSION_STEP]: 3,
};

const unavailable = (): never => {
  throw new ApiError(503, "MANUFACTURING_NATIVE_PLAN_UNAVAILABLE", "The native Manufacturing plan is unavailable.");
};
const record = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === "object" && !Array.isArray(v);
const reservedPorts = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);

/** Same registered targets as the read-plan transport (one router, one config). */
function configuration(): Settings {
  const raw = process.env.ERPX_NATIVE_MANUFACTURING_READ_CONFIG ?? process.env.ERPX_NATIVE_MANUFACTURING_CONFIG;
  if (raw === undefined) return unavailable();
  let value: unknown;
  try { value = JSON.parse(raw); } catch { return unavailable(); }
  if (!record(value) || typeof value.privateBaseUrl !== "string" || !Array.isArray(value.holdings)) return unavailable();
  if (typeof value.timeoutMs !== "number" || !Number.isSafeInteger(value.timeoutMs) || value.timeoutMs < 250 || value.timeoutMs > 30_000) return unavailable();
  let base: URL;
  try { base = new URL(value.privateBaseUrl); } catch { return unavailable(); }
  const port = Number(base.port);
  if (
    base.protocol !== "http:" || !["127.0.0.1", "[::1]"].includes(base.hostname) || !base.port ||
    reservedPorts.has(port) || (port >= 3200 && port <= 3299) || base.username || base.password ||
    value.privateBaseUrl !== base.origin
  ) return unavailable();
  const holdings = value.holdings.map((item: unknown): Holding => {
    if (!record(item) || typeof item.origin !== "string" || typeof item.holdingSlug !== "string") return unavailable();
    if (item.holdingId !== undefined && typeof item.holdingId !== "string") return unavailable();
    let origin: URL;
    try { origin = new URL(item.origin); } catch { return unavailable(); }
    if (origin.protocol !== "https:" || item.origin !== origin.origin || origin.username || origin.password ||
        !/^[a-z0-9_-]{1,128}$/.test(item.holdingSlug)) return unavailable();
    return { origin: item.origin, holdingSlug: item.holdingSlug, holdingId: item.holdingId as string | undefined };
  });
  if (holdings.length < 1 || holdings.length > 64) return unavailable();
  return { base: base.origin, timeoutMs: value.timeoutMs, holdings };
}

type NativeWritePlan = Readonly<{ sql: string; values: readonly unknown[] }>;

/** Plan one allow-listed fixed write through the owner route. No SQL is
 * minted or accepted here; the owner statement and echoed values are
 * shape-checked before anything executes. */
async function transportPlan(kind: string, values: readonly unknown[]): Promise<NativeWritePlan> {
  const config = configuration();
  const holding = config.holdings[0]!;
  const key = "mfg-write-" + createHash("sha256").update(kind).update("\u0000").update(JSON.stringify(values)).digest("hex").slice(0, 32);
  const url = new URL(`/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/manufacturing/write-plan`, config.base);
  let response: Response;
  try {
    response = await fetch(url, {
      method: "POST",
      headers: {
        host: new URL(holding.origin).host,
        origin: holding.origin,
        "content-type": "application/json",
        accept: "application/json",
        "cache-control": "no-cache",
        "idempotency-key": key,
      },
      body: JSON.stringify({ kind, values }),
      cache: "no-store",
      redirect: "error",
      signal: AbortSignal.timeout(config.timeoutMs),
    });
  } catch { return unavailable(); }
  if (response.status !== 200) {
    const payload: unknown = await response.json().catch((): unknown => null);
    const err = record(payload) && record(payload.error) ? payload.error : undefined;
    if (response.status >= 400 && response.status < 500) {
      throw new ApiError(
        response.status,
        typeof err?.code === "string" ? err.code : "MANUFACTURING_NATIVE_PLAN_FAILED",
        typeof err?.message === "string" ? err.message : "The native Manufacturing write plan was rejected.",
      );
    }
    return unavailable();
  }
  const payload: unknown = await response.json().catch((): unknown => null);
  const data = record(payload) && record(payload.data) ? payload.data : undefined;
  const statements = data?.statements;
  if (!Array.isArray(statements) || statements.length !== 1) return unavailable();
  const statement = record(statements[0]) ? statements[0] : undefined;
  if (!statement || typeof statement.sql !== "string" || statement.sql.length === 0 || statement.sql.length > 16 * 1024) return unavailable();
  if (!/^UPDATE manufacturing_[a-z0-9_]+\s/i.test(statement.sql)) return unavailable();
  const plannedValues = statement.values;
  if (!Array.isArray(plannedValues) || plannedValues.length !== values.length) return unavailable();
  if (!plannedValues.every((v, i) => v === values[i])) return unavailable();
  if (statement.sql.split("?").length - 1 !== plannedValues.length) return unavailable();
  return { sql: statement.sql, values: plannedValues as readonly unknown[] };
}

type WriteContext = Readonly<{ holdingId?: string; companyId?: string; db?: SqlDatabase; key?: string; now?: number }>;

/**
 * Lazy caller-unit descriptor for one allow-listed fixed owner write.
 * Carries only the closed kind and positional values; planning happens in
 * `run()` through the owner route and executes on the caller's open unit.
 * Caller-unit flushes supply their context through withContext.
 */
export function nativeManufacturingWrite(kind: string, database: SqlDatabase, values: readonly unknown[]): SqlStatement {
  if (!/^manufacturing_write_[a-z0-9_]{1,100}$/.test(kind) || !Object.hasOwn(WRITE_ARITY, kind) || WRITE_ARITY[kind] !== values.length)
    throw new ApiError(503, "MANUFACTURING_NATIVE_PLAN_UNAVAILABLE", "The native Manufacturing plan is unavailable.");
  let context: WriteContext | undefined;
  const execute = async (): Promise<SqlResult<Record<string, unknown>>> => {
    const planned = await transportPlan(kind, values);
    return nativeStatement(context?.db ?? database, { sql: planned.sql, values: planned.values }).run();
  };
  const descriptor = {
    __nativeWrite: true,
    kind,
    values,
    withContext(next: WriteContext) { context = { ...context, ...next }; return descriptor; },
    bind() { return descriptor; },
    run() { return execute(); },
    async first<T>() { await execute(); return null as T | null; },
    async all<T>() { await execute(); return { results: [] as T[], success: true, meta: { changes: 0, duration: 0 } } as SqlResult<T>; },
    async raw<T>() { return [] as T[]; },
  };
  return descriptor as unknown as SqlStatement;
}
