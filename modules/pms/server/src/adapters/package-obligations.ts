import "server-only";
import { createHash } from "node:crypto";
import type { PostgresDatabase } from "@erpx/platform-runtime-server/public/runtime/postgres";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { packageSettlementSource, type PackageSettlementSourceLock } from "@erpx/commercial-server/public/package-settlement-sources";
import contract from "./package-obligation-fragments.json" with { type: "json" };
import {nativePmsLockRun,nativePmsReadAll} from "./native-pms-read";

type Input = { companyId: string; packageId: string; packageVersion: number; moduleId: string; now: number };
const sources = new WeakMap<SqlDatabase, string>();
export async function lockPmsPackageObligationSources(owner: PostgresDatabase, lock: PackageSettlementSourceLock) {
  const { database, companyId } = packageSettlementSource(owner, lock);
  await nativePmsLockRun("pms_lock_package_obligation_sources", [], database);
  sources.set(database, companyId);
}
export function assertPmsPackageObligationSources(owner: PostgresDatabase, database: SqlDatabase, companyId: string) {
  owner.assertActiveTransaction(database);
  if (sources.get(database) !== companyId) throw new Error("PMS_PACKAGE_OBLIGATION_SOURCE_REQUIRED");
}
/** Closed, owner-declared projections for included owners. They must acquire
 * this same source lease, rather than inventing their own Hotel joins. Exact
 * rendered bytes live in the Rust-owned `package-obligation-fragments.json`
 * contract (`package_obligation_fragments`); no statement token remains here. */
export const pmsPackageSettlementSources = {
  properties: contract.pmsPackageProperties,
  postings: contract.pmsPackagePostings,
  payments: contract.pmsPackagePayments,
  stockMoves: contract.pmsPackageStockMoves,
  roomCharges: contract.pmsPackageRoomCharges,
  clearing: contract.pmsPackageClearing,
} as const;
export async function pmsPackageObligations(owner: PostgresDatabase, database: SqlDatabase, input: Input) {
  assertPmsPackageObligationSources(owner, database, input.companyId);
  if (input.moduleId !== "pms" || input.packageId !== "pms" || input.packageVersion !== 1 || !Number.isSafeInteger(input.now) || input.now < 0)
    throw new Error("PMS_PACKAGE_OBLIGATION_SCOPE_REQUIRED");
  // Frozen guest receipt/access mail and failed-mail retries retain history
  // rights after inactivation; they do not orphan a settlement obligation.
  const facts = (await nativePmsReadAll("pms_rd_package_obligation_facts", [input.companyId], database)).results;
  return { companyId: input.companyId, packageId: input.packageId, moduleId: "pms", observedAt: input.now,
    revision: createHash("sha256").update(JSON.stringify({ companyId: input.companyId, packageVersion: input.packageVersion, facts })).digest("hex"), outstanding: facts.length };
}
