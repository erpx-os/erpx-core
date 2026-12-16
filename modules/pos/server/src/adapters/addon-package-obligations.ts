import "server-only";
import { createHash } from "node:crypto";
import type { PostgresDatabase } from "@erpx/platform-runtime-server/public/runtime/postgres";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { assertPosPackageObligationSources } from "@erpx/pos-server/adapters/package-obligations";
import { assertPmsPackageObligationSources } from "@erpx/pms-server/public/package-obligations";
import { nativePosAddonObligationsStatement } from "./native-pos-obligation-statement";

type Input = { companyId: string; packageId: string; packageVersion: number; moduleId: string; now: number };
/** Closed source SQL for the included owners. No base product collections
 * or global Stripe connection/payout balances are attributed to an addon.
 *
 * Restaurant and hotel addon facts run through the native obligation
 * bridge below. The restaurant settlement text was retired in
 * retire.pos.next-read-family-9 and the hotel settlement text in
 * retire.pos.next-read-family-10: neither projection has a production
 * caller, so settlement sources fail closed in the Rust registry and no
 * SQL text is served here.
 *
 * CROSS-OWNER CONSUMERS (retained TypeScript): Finance, Inventory and
 * PMS import only the source assertions below; PMS and Inventory addon
 * facts run through their native owner bridges. */
export function posAddonPackageSettlementSources(packageId: string): never {
  void packageId;
  throw new Error('POS_ADDON_PACKAGE_OBLIGATION_SCOPE_REQUIRED');
}
export function assertPosAddonPackageObligationSources(owner: PostgresDatabase, database: SqlDatabase, companyId: string, packageId: string) {
  assertPosPackageObligationSources(owner, database, companyId);
  if (packageId === 'pos-hotel-charge') assertPmsPackageObligationSources(owner, database, companyId);
}
export async function posAddonPackageObligations(owner: PostgresDatabase, database: SqlDatabase, input: Input) {
  assertPosAddonPackageObligationSources(owner, database, input.companyId, input.packageId);
  if (input.moduleId !== 'pos' || !['pos-restaurant','pos-hotel-charge'].includes(input.packageId) || input.packageVersion !== 1 || !Number.isSafeInteger(input.now) || input.now < 0)
    throw new Error('POS_ADDON_PACKAGE_OBLIGATION_SCOPE_REQUIRED');
  const facts = await nativePosAddonObligationsStatement(database, input.companyId, input.packageId);
  return { companyId:input.companyId,packageId:input.packageId,moduleId:'pos',observedAt:input.now,
    revision:createHash('sha256').update(JSON.stringify({companyId:input.companyId,packageVersion:input.packageVersion,packageId:input.packageId,facts})).digest('hex'),outstanding:facts.length };
}
