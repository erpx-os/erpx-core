import "server-only";
import { createHash } from "node:crypto";
import type { PostgresDatabase } from "@erpx/platform-runtime-server/public/runtime/postgres";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { packageSettlementSource, type PackageSettlementSourceLock } from "@erpx/commercial-server/public/package-settlement-sources";
import { nativePosPackageObligationsStatement } from "./native-pos-obligation-statement";
import { nativePosPackageObligationLock } from "./native-pos-core-statement";
import contract from "./owner-projection-fragments.json" with { type: "json" };

type Input = { companyId: string; packageId: string; packageVersion: number; moduleId: string; now: number };
const sources = new WeakMap<SqlDatabase, string>();
export async function lockPosPackageObligationSources(owner: PostgresDatabase, lock: PackageSettlementSourceLock) {
  const { database, companyId } = packageSettlementSource(owner, lock);
  await (await nativePosPackageObligationLock(database, companyId)).run();
  sources.set(database, companyId);
}
export function assertPosPackageObligationSources(owner: PostgresDatabase, database: SqlDatabase, companyId: string) {
  owner.assertActiveTransaction(database);
  if (sources.get(database) !== companyId) throw new Error("POS_PACKAGE_OBLIGATION_SOURCE_REQUIRED");
}
/** Closed source projections for the included Finance/Stock owners. All three
 * readers must hold this POS source lease in the same Holding transaction.
 *
 * CROSS-OWNER CONSUMERS (retained TypeScript, removal documented): consumed by
 * `modules/finance/server/src/adapters/pos-package-obligations.ts` and
 * `modules/inventory/server/src/adapters/pos-package-obligations.ts`, which
 * embed these fragments in their own settlement readers. `lockPosPackageObligationSources`
 * is likewise held by `modules/commercial/server/src/adapters/owner-package-obligations.ts`.
 * Each consumer needs its own owner-side settlement source port and removal
 * task before this projection is retired; the owner SQL is mirrored in
 * `erpx_server_pos::public::obligation_reads`. The exact projection bytes
 * live in the Rust-owned `owner-projection-fragments.json` contract
 * (`owner_projection_fragments`); this port carries no statement token. */
export const posPackageSettlementSources = {
  postings: contract.packageSettlementPostings,
  payments: contract.packageSettlementPayments,
  settings: contract.packageSettlementSettings,
  reservations: contract.packageSettlementReservations,
} as const;
export async function posPackageObligations(owner: PostgresDatabase, database: SqlDatabase, input: Input) {
  assertPosPackageObligationSources(owner, database, input.companyId);
  if (input.moduleId !== "pos" || input.packageId !== "pos" || input.packageVersion !== 1 || !Number.isSafeInteger(input.now) || input.now < 0)
    throw new Error("POS_PACKAGE_OBLIGATION_SCOPE_REQUIRED");
  const facts = await nativePosPackageObligationsStatement(database, input.companyId);
  return { companyId: input.companyId, packageId: input.packageId, moduleId: "pos", observedAt: input.now,
    revision: createHash("sha256").update(JSON.stringify({ packageVersion: input.packageVersion, companyId: input.companyId, facts })).digest("hex"), outstanding: facts.length };
}
