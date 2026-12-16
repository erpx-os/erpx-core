import "server-only";
import { createHash } from "node:crypto";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { nativeRequest } from "@erpx/platform-runtime-server/public/native-http";
import { nativeStatement } from "@erpx/platform-runtime-server/public/native-plan";
import type { SqlDatabase, SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";
import { assertionPlan } from "@erpx/workflow-server/public/command-assertions";
import type { TargetRow } from "@erpx/files-server/public/contracts/attachments-operational";

/**
 * Native Ecommerce read-tail plan transport (r16 kinds, the r32 version
 * step, and the r33 purchase-boundary kinds). Closed kinds only: the owner
 * command-plan route plans the exact statement in Rust
 * (`ecommerce_read_tail_r16::plan`, `ecommerce_read_tail_r32::attachment_version_step`,
 * `ecommerce_read_tail_r33::plan`); this file emits no
 * SQL and accepts no caller-supplied statement. Reads execute the planned
 * statement on the caller's open unit. Guard and step descriptors stay
 * synchronous to assemble and plan on execution, so the operational facts
 * shapes are unchanged; missing configuration fails closed with no
 * TypeScript fallback. R33 templates carry named cross-owner fragment
 * slots; the existing named producers compute each fill and this file
 * substitutes it into the returned template, replicating the retired
 * bridge validation (non-empty fills, no residual token, post-fill bind
 * count equal to the supplied values) before preparing the statement.
 */
type Holding = Readonly<{ origin: string; holdingSlug: string; holdingId: string; companyId: string }>;
type Settings = Readonly<{ privateBaseUrl: string; timeoutMs: number; holdings: readonly Holding[] }>;
const unavailable = (): never => {
  throw new ApiError(503, "ECOMMERCE_NATIVE_READ_UNAVAILABLE", "The native Ecommerce read service is unavailable.");
};
const record = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === "object" && !Array.isArray(v);
const reservedPorts = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);
function configuration(): Settings {
  const raw = process.env.ERPX_NATIVE_ECOMMERCE_READ_CONFIG;
  if (!raw) return unavailable();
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
  const holdings = value.holdings.map((item: unknown) => {
    if (!record(item) || typeof item.origin !== "string" || typeof item.holdingSlug !== "string" || typeof item.holdingId !== "string" || typeof item.companyId !== "string") return unavailable();
    let origin: URL;
    try { origin = new URL(item.origin); } catch { return unavailable(); }
    if (origin.protocol !== "https:" || item.origin !== origin.origin || origin.username || origin.password || !/^[a-z0-9_-]{1,128}$/.test(item.holdingSlug)) return unavailable();
    return { origin: item.origin, holdingSlug: item.holdingSlug, holdingId: item.holdingId, companyId: item.companyId };
  });
  if (holdings.length < 1 || holdings.length > 64) return unavailable();
  return { privateBaseUrl: base.origin, timeoutMs: value.timeoutMs, holdings };
}
/** Test seam: the production transport always preserves the explicit Host. */
let readTransport: ((url: URL, init: RequestInit) => Promise<Response>) | undefined;
export function setNativeEcommerceReadTransportForTest(
  transport: (url: URL, init: RequestInit) => Promise<Response>,
): void {
  readTransport = transport;
}
async function planStatements(
  kind: string,
  values: readonly unknown[],
): Promise<{ sql: string; values: readonly unknown[] }> {
  const config = configuration();
  const holding = config.holdings[0]!;
  const key = "ec-read-" + createHash("sha256").update(kind).update("\u0000").update(JSON.stringify(values)).digest("hex").slice(0, 32);
  const url = new URL(`/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/ecommerce/command-plan`, config.privateBaseUrl);
  const init: RequestInit = {
    method: "POST",
    headers: {
      host: new URL(holding.origin).host,
      origin: holding.origin,
      "content-type": "application/json",
      "cache-control": "no-cache",
      "idempotency-key": key,
      "x-erpx-context-company": holding.companyId,
    },
    body: JSON.stringify({ kind, values: [...values], now: Date.now() }),
    cache: "no-store",
    redirect: "error",
    signal: AbortSignal.timeout(config.timeoutMs),
  };
  let response: Response;
  try {
    response = readTransport
      ? await readTransport(url, init)
      : await nativeRequest(url, {
          method: "POST",
          headers: Object.fromEntries(new Headers(init.headers).entries()),
          body: typeof init.body === "string" ? init.body : undefined,
          signal: init.signal ?? undefined,
        }, config.timeoutMs);
  } catch { return unavailable(); }
  if (response.status !== 200) {
    void response.body?.cancel().catch(() => undefined);
    const payload = await response.json().catch((): unknown => null);
    const err = record(payload) ? (payload as { error?: { code?: string; message?: string } }).error : undefined;
    if (response.status >= 400 && response.status < 500) {
      throw new ApiError(response.status, err?.code ?? "ECOMMERCE_NATIVE_READ_FAILED", err?.message ?? "The native Ecommerce read was rejected.");
    }
    return unavailable();
  }
  const payload = await response.json().catch((): unknown => null);
  const statements = record(payload) ? (payload as { data?: { statements?: unknown } }).data?.statements : undefined;
  if (!Array.isArray(statements) || statements.length !== 1) return unavailable();
  const [statement] = statements as unknown[];
  if (!record(statement) || typeof statement.sql !== "string" || !Array.isArray(statement.values)) return unavailable();
  return { sql: statement.sql, values: statement.values };
}
const binds: Readonly<Record<string, number>> = {
  ecommerce_rd_listing_witness: 2,
  ecommerce_rd_listing_image: 2,
  ecommerce_rd_listing_channel_row: 2,
  ecommerce_guard_listing_version: 3,
  ecommerce_attachment_version_step: 3,
};
const readKinds = new Set(["ecommerce_rd_listing_witness", "ecommerce_rd_listing_image", "ecommerce_rd_listing_channel_row"]);
/** Plan one closed owner kind in Rust. Bind arity fails closed locally. */
export async function nativeEcommercePlan(
  kind: string,
  values: readonly unknown[],
): Promise<{ sql: string; values: readonly unknown[] }> {
  if (binds[kind] === undefined) throw new Error("ECOMMERCE_NATIVE_PLAN_KIND_INVALID");
  if (values.length !== binds[kind]) throw new Error("ECOMMERCE_NATIVE_PLAN_BINDS_INVALID");
  return planStatements(kind, values);
}
/** Plan one listing read in Rust and run it on the caller's open unit. */
export async function nativeEcommerceReadFirst<T>(
  db: SqlDatabase,
  kind: string,
  values: readonly unknown[],
  column?: string,
): Promise<T | null> {
  if (!readKinds.has(kind)) throw new Error("ECOMMERCE_NATIVE_READ_KIND_REQUIRED");
  if (values.length !== binds[kind]) throw new Error("ECOMMERCE_NATIVE_PLAN_BINDS_INVALID");
  return nativeStatement(db, await planStatements(kind, values)).first<T>(column);
}
type Deferred = SqlStatement & {
  __nativeWrite: true;
  withContext(next: { db?: SqlDatabase; companyId?: string }): Deferred;
  planStatement(): Promise<SqlStatement>;
};
/** Synchronous descriptor that plans on execution, so callers can keep
 * synchronous effect arrays and batch the returned statement in order. */
function deferred(db: SqlDatabase, make: (unit: SqlDatabase) => Promise<SqlStatement>): Deferred {
  const ctx: { db?: SqlDatabase; companyId?: string } = { db };
  const descriptor: Deferred = {
    __nativeWrite: true as const,
    withContext(next) { Object.assign(ctx, next); return descriptor; },
    async planStatement() { return make(ctx.db ?? db); },
    bind() { return descriptor; },
    async run<T = Record<string, unknown>>() { return (await descriptor.planStatement()).run<T>(); },
    async first<T = Record<string, unknown>>(column?: string) { return (await descriptor.planStatement()).first<T>(column); },
    async all<T = Record<string, unknown>>() { return (await descriptor.planStatement()).all<T>(); },
    async raw<T = unknown[]>() { return (await descriptor.planStatement()).raw<T>(); },
  };
  return descriptor;
}
/** Listing version guard as a deferred assertion descriptor. Kind and bind
 * arity fail closed synchronously; the guard SQL is planned in Rust on
 * execution and packaged as the native assertion statement. */
export function listingGuard(
  db: SqlDatabase,
  key: string,
  step: string,
  kind: string,
  values: readonly unknown[],
): Deferred {
  if (kind !== "ecommerce_guard_listing_version") throw new Error("ECOMMERCE_NATIVE_GUARD_KIND_REQUIRED");
  if (values.length !== 3) throw new Error("ECOMMERCE_NATIVE_PLAN_BINDS_INVALID");
  const bound = [...values];
  return deferred(db, async (unit) => {
    const planned = await planStatements(kind, bound);
    const descriptor = assertionPlan(unit, key, step, planned);
    descriptor.withContext({ db: unit, companyId: bound[1] as string });
    return descriptor.planStatement();
  });
}
export const RD_FILE_ALLOWED = "ecommerce_rd_file_allowed" as const;
export const RD_FILE_REVIEWER = "ecommerce_rd_file_reviewer" as const;
export const RD_PURCHASE_RELEASE = "ecommerce_rd_purchase_release" as const;
export const RD_PURCHASE_MODULE_ASSIGNMENT = "ecommerce_rd_purchase_module_assignment" as const;
export const RD_PURCHASE_RECEIPT = "ecommerce_rd_purchase_receipt" as const;
export const RD_PACKAGE_OBLIGATIONS = "ecommerce_rd_package_obligations" as const;
export const GD_FILE_AUTHORITY = "ecommerce_guard_file_authority" as const;
export const GD_FILE_REVIEW = "ecommerce_guard_file_review" as const;
export const GD_FILE_MODULE = "ecommerce_guard_file_module" as const;
type R33Entry = Readonly<{ guard: boolean; tokens: readonly string[]; binds: number; company: number }>;
const r33: Readonly<Record<string, R33Entry>> = {
  [RD_FILE_ALLOWED]: { guard: false, tokens: ["{featurePredicate}"], binds: 3, company: 1 },
  [RD_FILE_REVIEWER]: { guard: false, tokens: ["{assignmentRecordsReview}", "{assignmentCommerceApprove}"], binds: 9, company: 6 },
  [RD_PURCHASE_RELEASE]: { guard: false, tokens: ["{featurePredicate}"], binds: 1, company: 0 },
  [RD_PURCHASE_MODULE_ASSIGNMENT]: { guard: false, tokens: [], binds: 2, company: 1 },
  [RD_PURCHASE_RECEIPT]: { guard: false, tokens: [], binds: 5, company: 4 },
  [RD_PACKAGE_OBLIGATIONS]: { guard: false, tokens: ["{commerceProducts}", "{financeParties}", "{commerceWarehouses}", "{commerceOrders}", "{commerceDeliveries}", "{commerceReturns}"], binds: 1, company: 0 },
  [GD_FILE_AUTHORITY]: { guard: true, tokens: ["{assignmentCommerceSales}"], binds: 6, company: 3 },
  [GD_FILE_REVIEW]: { guard: true, tokens: ["{assignmentRecordsReview}", "{assignmentCommerceApprove}"], binds: 9, company: 3 },
  [GD_FILE_MODULE]: { guard: true, tokens: ["{featurePredicate}"], binds: 3, company: 1 },
};
function checkFills(entry: R33Entry, fills: Readonly<Record<string, string>>): void {
  for (const token of entry.tokens) {
    const value = fills[token.slice(1, -1)];
    if (typeof value !== "string" || !value) throw new Error("ECOMMERCE_NATIVE_PLAN_FILL_INVALID");
  }
}
async function planR33(
  kind: string,
  entry: R33Entry,
  fills: Readonly<Record<string, string>>,
  values: readonly unknown[],
): Promise<{ sql: string; values: readonly unknown[] }> {
  const template = await planStatements(kind, values);
  let sql = template.sql;
  for (const token of entry.tokens) {
    if (!sql.includes(token)) throw new Error("ECOMMERCE_NATIVE_PLAN_FILL_INVALID");
    const value = fills[token.slice(1, -1)];
    if (typeof value !== "string" || !value) throw new Error("ECOMMERCE_NATIVE_PLAN_FILL_INVALID");
    sql = sql.split(token).join(value);
  }
  if (/\{[a-zA-Z]+\}/.test(sql) || (sql.match(/\?/g) ?? []).length !== values.length) {
    throw new Error("ECOMMERCE_NATIVE_PLAN_BINDS_INVALID");
  }
  return { sql, values: template.values };
}
/** Plan one r33 read template in Rust, post-fill its named fragments, and
 * prepare it on the caller's open unit. Kind, post-fill bind arity and
 * named fills fail closed before any statement is prepared. */
export async function nativeEcommerceR33Read(
  db: SqlDatabase,
  kind: string,
  fills: Readonly<Record<string, string>>,
  values: readonly unknown[],
): Promise<SqlStatement> {
  const entry = r33[kind];
  if (!entry || entry.guard) throw new Error("ECOMMERCE_NATIVE_READ_KIND_REQUIRED");
  if (values.length !== entry.binds) throw new Error("ECOMMERCE_NATIVE_PLAN_BINDS_INVALID");
  checkFills(entry, fills);
  return nativeStatement(db, await planR33(kind, entry, fills, values));
}
/** Purchase-boundary guard as a deferred assertion descriptor. Kind, bind
 * arity and named fills fail closed synchronously; the guard template is
 * planned in Rust, post-filled and packaged on execution, so callers keep
 * synchronous before/after effect arrays in unchanged order. */
export function nativeEcommerceR33Guard(
  db: SqlDatabase,
  key: string,
  step: string,
  kind: string,
  fills: Readonly<Record<string, string>>,
  values: readonly unknown[],
): Deferred {
  const entry = r33[kind];
  if (!entry || !entry.guard) throw new Error("ECOMMERCE_NATIVE_GUARD_KIND_REQUIRED");
  if (values.length !== entry.binds) throw new Error("ECOMMERCE_NATIVE_PLAN_BINDS_INVALID");
  checkFills(entry, fills);
  const bound = [...values];
  const boundFills = { ...fills };
  return deferred(db, async (unit) => {
    const planned = await planR33(kind, entry, boundFills, bound);
    const descriptor = assertionPlan(unit, key, step, planned);
    descriptor.withContext({ db: unit, companyId: bound[entry.company] as string });
    return descriptor.planStatement();
  });
}
const allowedTargets = new Set<string>(["ecommerce_listing"]);
function versionGuard(
  db: SqlDatabase,
  commandId: string,
  targetType: string,
  targetId: string,
  companyId: string,
  version: number,
  index: number,
): SqlStatement | null {
  if (!allowedTargets.has(targetType)) return null;
  return listingGuard(db, commandId, `attachment-owner-${index}`, "ecommerce_guard_listing_version", [targetId, companyId, version]);
}
function versionStep(
  db: SqlDatabase,
  targetType: string,
  targetId: string,
  expectedVersion: number,
  now: number,
): SqlStatement | null {
  if (!allowedTargets.has(targetType)) return null;
  const bound = [now, targetId, expectedVersion];
  return deferred(db, async (unit) => nativeStatement(unit, await planStatements("ecommerce_attachment_version_step", bound)));
}
export function OperationalAttachmentEcommerceFacts(db: SqlDatabase) {
  return {
    readEcommerceListings1: (facts: { targetId: string; companyId: string }) =>
      nativeEcommerceReadFirst<TargetRow>(db, "ecommerce_rd_listing_channel_row", [facts.targetId, facts.companyId]),
    versionGuard: (commandId: string, targetType: string, targetId: string, companyId: string, version: number, index: number) =>
      versionGuard(db, commandId, targetType, targetId, companyId, version, index),
    versionStep: (targetType: string, targetId: string, expectedVersion: number, now: number) =>
      versionStep(db, targetType, targetId, expectedVersion, now),
  };
}
