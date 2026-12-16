/**
 * Commercial-owned client surface for the native purchase boundary.
 * Importer owners adopt this one entry point instead of reaching into
 * adapter internals: locks, capability checks, reads, the legacy sync
 * boundary, the pre-planned deferred boundary, and failure mapping.
 * No statement text lives here; every plan is native-owned and every
 * statement executes on the caller's own database/unit.
 */
import "server-only";
import type { SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";
import { executeNativeAll, executeNativeFirst } from "@erpx/platform-runtime-server/public/native-plan";
import { nativeOwnerStatement } from "@erpx/commercial-server/adapters/native-owner-write";
import { nativeCommercialOwnerDynamic } from "@erpx/commercial-server/adapters/native-owner-read";
import { createHash } from "node:crypto";
import type { SqlDatabase, SqlResult } from "@erpx/platform-runtime-server/public/runtime/types";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { capabilityRevisionSource } from "@erpx/commercial-server/domain/capability-decision";
import { purchasedCapability, type CompanyPackageGrant, type CompanyPackageHistoryRight, type CapabilityPurpose } from "@erpx/commercial-server/domain/packages";
import { readCompanyPurchaseFacts } from "@erpx/commercial-server/adapters/package-grants";
import { COMMERCIAL_LOCK_COMPANY_FENCE, COMMERCIAL_LOCK_COMPANY_GRANT_IDS, COMMERCIAL_LOCK_HOLDING_GRANT_PAIRS, COMMERCIAL_LOCK_HOLDING_SWEEP, nativeCommercialLockStatement, packageWriterFence } from "@erpx/commercial-server/adapters/package-locks";
import type { PackageEnforcementMode } from "@erpx/commercial-server/adapters/development-package-enforcement";

/** Execute a purchase boundary in order. Owner-authored executable guards run
 * on the caller unit; real SQL statements batch on the same unit in order. */
export async function runPurchaseBoundary(database: SqlDatabase, statements: readonly SqlStatement[]): Promise<SqlResult[]> {
  const results: SqlResult[] = [];
  let pending: SqlStatement[] = [];
  const flush = async () => { if (!pending.length) return; results.push(...await database.batch(pending)); pending = []; };
  for (const statement of statements) {
    const candidate = statement as SqlStatement & { sql?: unknown };
    if (typeof candidate.run === 'function' && typeof candidate.sql !== 'string') {
      await flush();
      results.push(await candidate.run());
    } else pending.push(statement);
  }
  await flush();
  return results;
}

type Scope = { companyId: string; capability: string; purpose: CapabilityPurpose };
export type PurchasedAccess = { newWork: boolean; settleExisting: boolean; history: boolean; revision: string;
  codes: Record<CapabilityPurpose, ReturnType<typeof purchasedCapability>["code"]> };
type Observation = { commercial_purchase_observation: true; company_id: string; capability: string; purpose: CapabilityPurpose;
  allowed: boolean; observed_at: number; grants: CompanyPackageGrant[] | string; history: CompanyPackageHistoryRight[] | string };
function observe(input: Scope, grants: CompanyPackageGrant[], history: CompanyPackageHistoryRight[], now: number, phase: "read" | "checked") {
  const decision = purchasedCapability(grants, input.companyId, input.capability, input.purpose, now, history);
  const purchaseRevision = createHash("sha256").update(capabilityRevisionSource(input.companyId, grants, now, history)).digest("hex");
  // Scoped decision telemetry only. No record, user, evidence or grant bodies.
  try { console.info(JSON.stringify({ event: "commercial.purchase.shadow", phase, ...input, code: decision.code, purchaseRevision })); }
  catch { /* Telemetry failure never changes owner command behavior. */ }
  return decision;
}

/** Purchase is one gate. Existing release, IAM, record and transaction guards
 * remain owner responsibilities; this reader never fabricates those gates. */
export async function checkPurchasedCapability(database: SqlDatabase, mode: PackageEnforcementMode, input: Scope) {
  if (mode === "disabled") return;
  const { grants, history } = await readCompanyPurchaseFacts(database, input.companyId), now = Date.now();
  const decision = mode === "shadow" ? observe(input, grants, history, now, "read") : purchasedCapability(grants, input.companyId, input.capability, input.purpose, now, history);
  if (mode === "enforced" && !decision.allowed) throw new ApiError(403, decision.code, "This package does not permit the requested work.");
}

/** One request-local presentation observation, without private grant facts.
 * Owner authority/release/record policy must still intersect these flags. */
export async function readPurchasedAccess(database: SqlDatabase | (() => Promise<SqlDatabase>), mode: PackageEnforcementMode, input: Omit<Scope, "purpose">): Promise<PurchasedAccess> {
  return (await readPurchasedAccesses(database, mode, input.companyId, [input.capability]))[input.capability];
}

/** Related owner controls share one Company purchase/history snapshot. */
export async function readPurchasedAccesses(database: SqlDatabase | (() => Promise<SqlDatabase>), mode: PackageEnforcementMode, companyId: string, capabilities: readonly string[]): Promise<Record<string, PurchasedAccess>> {
  const purposes = ["new-work", "settle-existing", "history"] as const;
  if (mode === "disabled") return Object.fromEntries(capabilities.map(capability => [capability, { newWork: true, settleExisting: true, history: true, revision: "disabled",
    codes: { "new-work": "GRANTED", "settle-existing": "GRANTED", history: "GRANTED" } }]));
  const { grants, history } = await readCompanyPurchaseFacts(typeof database === "function" ? await database() : database, companyId), now = Date.now();
  const revision = createHash("sha256").update(capabilityRevisionSource(companyId, grants, now, history)).digest("hex");
  return Object.fromEntries([...new Set(capabilities)].map(capability => {
    const decisions = purposes.map(purpose => mode === "shadow" ? observe({ companyId, capability, purpose }, grants, history, now, "read")
      : purchasedCapability(grants, companyId, capability, purpose, now, history));
    const allowed = (index: number) => mode === "shadow" || decisions[index].allowed;
    return [capability, { newWork: allowed(0), settleExisting: allowed(1), history: allowed(2), revision,
      codes: { "new-work": decisions[0].code, "settle-existing": decisions[1].code, history: decisions[2].code } }];
  }));
}

/** Attach to an owner's existing atomic batch, before aggregate/IAM locks and
 * after receipts/audit/outbox. The last clock is sampled after all owner writes. */
export function purchaseCommandBoundary(database: SqlDatabase, mode: PackageEnforcementMode, key: string, input: Scope) {
  if (mode === "disabled") return undefined;
  // The capability predicate is evaluated as a read on the caller's owned
  // snapshot; the resulting typed boolean is written by the native Commercial
  // axum command. Both evaluation statements (assertion and shadow
  // observation) are planned by the native dynamic planner at run() time
  // from compact values; no shell or predicate is rendered in TypeScript.
  const guard = (phase: string) => {
    const step = `commercial-purchase-${phase}`;
    const statement: SqlStatement = {
      bind() { return statement; },
      async run<T>(): Promise<SqlResult<T>> {
        const planned = await nativeCommercialOwnerDynamic('purchase.assertion-eval', [input.companyId, input.capability, input.purpose]);
        const row = await executeNativeFirst<{ ok: number }>(database, planned);
        // Before/after are distinct native writes sharing one boundary key: the
        // idempotency key carries the phase so the after-guard never replays or
        // conflicts with the before-guard's receipt. values[0] keeps the stable
        // boundary key for assertion matching.
        await nativeOwnerStatement('purchase.assertion', [key, step, Number(row?.ok ?? 0)], input.companyId, 'system', `${key}:${phase}`, undefined, database).run();
        return { results: [], success: true, meta: { changes: 1, duration: 0 } };
      },
      async first<T>(): Promise<T | null> { throw new Error('COMMERCIAL_OWNER_WRITE_READ_UNSUPPORTED'); },
      async all<T>(): Promise<SqlResult<T>> { throw new Error('COMMERCIAL_OWNER_WRITE_READ_UNSUPPORTED'); },
      async raw<T>(): Promise<T[]> { throw new Error('COMMERCIAL_OWNER_WRITE_READ_UNSUPPORTED'); },
    };
    return statement;
  };
  const before = [...companyPurchaseReadLocks(database, input.companyId),
    ...(mode === "enforced" ? [guard("before")] : [])];
  const observation = (): SqlStatement => {
    const plan = () => nativeCommercialOwnerDynamic('purchase.observation-eval', [input.companyId, input.capability, input.purpose]);
    const statement: SqlStatement = {
      bind() { return statement; },
      async run<T>(): Promise<SqlResult<T>> { return executeNativeAll<T>(database, await plan()); },
      async first<T>(): Promise<T | null> { return executeNativeFirst<T>(database, await plan()); },
      async all<T>(): Promise<SqlResult<T>> { return executeNativeAll<T>(database, await plan()); },
      async raw<T>(): Promise<T[]> { return (await executeNativeAll<T>(database, await plan())).results; },
    };
    return statement;
  };
  const after = mode === "enforced" ? [guard("after")] : [observation()];
  return { before, after, observe: mode === "shadow" ? observePurchaseResults : undefined };
}

export type PrimedPurchaseBoundary = { before: SqlStatement[]; after: SqlStatement[];
  observe: typeof observePurchaseResults | undefined };

/** Pre-planned twin of purchaseCommandBoundary for deferred commit paths
 * (files-service attachment commit, owner batches that assemble statement
 * lists first and execute them later on the same caller unit). The native
 * eval plan is fetched once here, before any lock or write is minted, so a
 * planning failure aborts before the caller batch begins. Execution-time
 * behaviour is unchanged: locks, eval and assertion statements still run on
 * the caller's database in before/effects/after order, the database clock
 * is sampled by the planned statement at execution, and the assertion write
 * still goes through the native owner-write plan on the caller unit. */
export async function primePurchaseBoundary(database: SqlDatabase, mode: PackageEnforcementMode, key: string, input: Scope): Promise<PrimedPurchaseBoundary | undefined> {
  if (mode === "disabled") return undefined;
  if (mode === "shadow") {
    const planned = await nativeCommercialOwnerDynamic('purchase.observation-eval', [input.companyId, input.capability, input.purpose]);
    const statement: SqlStatement = {
      bind() { return statement; },
      async run<T>(): Promise<SqlResult<T>> { return executeNativeAll<T>(database, planned); },
      async first<T>(): Promise<T | null> { return executeNativeFirst<T>(database, planned); },
      async all<T>(): Promise<SqlResult<T>> { return executeNativeAll<T>(database, planned); },
      async raw<T>(): Promise<T[]> { return (await executeNativeAll<T>(database, planned)).results; },
    };
    return { before: companyPurchaseReadLocks(database, input.companyId), after: [statement], observe: observePurchaseResults };
  }
  const planned = await nativeCommercialOwnerDynamic('purchase.assertion-eval', [input.companyId, input.capability, input.purpose]);
  const guard = (phase: string) => {
    const step = `commercial-purchase-${phase}`;
    const statement: SqlStatement = {
      bind() { return statement; },
      async run<T>(): Promise<SqlResult<T>> {
        const row = await executeNativeFirst<{ ok: number }>(database, planned);
        await nativeOwnerStatement('purchase.assertion', [key, step, Number(row?.ok ?? 0)], input.companyId, 'system', `${key}:${phase}`, undefined, database).run();
        return { results: [], success: true, meta: { changes: 1, duration: 0 } };
      },
      async first<T>(): Promise<T | null> { throw new Error('COMMERCIAL_OWNER_WRITE_READ_UNSUPPORTED'); },
      async all<T>(): Promise<SqlResult<T>> { throw new Error('COMMERCIAL_OWNER_WRITE_READ_UNSUPPORTED'); },
      async raw<T>(): Promise<T[]> { throw new Error('COMMERCIAL_OWNER_WRITE_READ_UNSUPPORTED'); },
    };
    return statement;
  };
  return { before: [...companyPurchaseReadLocks(database, input.companyId), guard("before")], after: [guard("after")], observe: undefined };
}

/** Company owner commands take these before aggregate/IAM locks, including
 * when deciding whether a receipt is a replay under retained history. */
export function companyPurchaseReadLocks(database: SqlDatabase, companyId: string) {
  return [packageWriterFence(database),
    nativeCommercialLockStatement(database, COMMERCIAL_LOCK_COMPANY_FENCE, [`commercial.package:company:${companyId}`]),
    nativeCommercialLockStatement(database, COMMERCIAL_LOCK_COMPANY_GRANT_IDS, [companyId])];
}

/** Observational only: may run after a pool batch has committed. */
export function observePurchaseResults(results: SqlResult[]): undefined {
  try {
    for (const result of results) for (const row of result.results) {
      if (row.commercial_purchase_observation !== true) continue;
      const item = row as unknown as Observation;
      const grants = typeof item.grants === "string" ? JSON.parse(item.grants) as CompanyPackageGrant[] : item.grants;
      const history = typeof item.history === "string" ? JSON.parse(item.history) as CompanyPackageHistoryRight[] : item.history;
      observe({ companyId: item.company_id, capability: item.capability, purpose: item.purpose }, grants, history, Number(item.observed_at), "checked");
    }
  } catch { /* Never turn telemetry failure into an owner command failure. */ }
  return undefined;
}

/** A Holding-wide owner sweep uses the same order as normal Company writers.
 * Follow with locks on the owner's source rows before evaluating effects. */
export function holdingPurchaseReadLocks(database: SqlDatabase) {
  return [packageWriterFence(database),
    nativeCommercialLockStatement(database, COMMERCIAL_LOCK_HOLDING_SWEEP, []),
    nativeCommercialLockStatement(database, COMMERCIAL_LOCK_HOLDING_GRANT_PAIRS, [])];
}

export function purchaseCommandFailure(error: unknown) {
  let current = error;
  for (let depth = 0; depth < 5 && current && typeof current === "object"; depth++) {
    const failure = current as { code?: string; detail?: string; cause?: unknown };
    if (failure.code === "23514" && failure.detail?.includes(", commercial-purchase-"))
      return new ApiError(409, "PACKAGE_CAPABILITY_CHANGED", "Package access changed. Reload and review before retrying.");
    current = failure.cause;
  }
  return null;
}
