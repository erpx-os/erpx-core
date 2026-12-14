import "server-only";
import { createHash } from "node:crypto";
import type { PostgresDatabase } from "@erpx/platform-runtime-server/public/runtime/postgres";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { assertPosPackageObligationSources } from "@erpx/pos-server/adapters/package-obligations";
import { assertPmsPackageObligationSources } from "@erpx/pms-server/public/package-obligations";
import { nativePosAddonObligationsStatement } from "./native-pos-obligation-statement";
import contract from "./owner-projection-fragments.json" with { type: "json" };

type Input = { companyId: string; packageId: string; packageVersion: number; moduleId: string; now: number };
/** Closed source SQL for the included owners. No base product collections
 * or global Stripe connection/payout balances are attributed to an addon.
 *
 * The exact rendered hotel bytes live in the Rust-owned
 * `owner-projection-fragments.json` contract (`owner_projection_fragments`),
 * pinned byte-identically against the Rust
 * `obligation_reads::settlement_sources` registry; this port carries no
 * statement token and selects by validated package id only. The restaurant
 * settlement text has no production caller and is no longer served here;
 * restaurant facts still run through the native obligation bridge below.
 *
 * CROSS-OWNER CONSUMERS (retained TypeScript, removal documented): the
 * PMS addon (`modules/pms/server/src/adapters/addon-package-obligations.ts`)
 * embeds `posAddonPackageSettlementSources('pos-hotel-charge').sales` as SQL
 * text in its own settlement reader, so it cannot use the row-returning
 * native obligation bridge yet. It needs its own owner-side settlement
 * source port before this projection is retired. Finance imports only the
 * source assertion below. */
export function posAddonPackageSettlementSources(packageId: string) {
  if (packageId === 'pos-hotel-charge') return {
    sales: contract.addonHotelSalesSource,
    payments: contract.addonHotelPaymentsSource,
    fulfillments: contract.addonHotelFulfillmentsSource,
    reservations: contract.addonHotelReservationsSource,
    stockMoves: contract.addonHotelStockMovesSource,
    requiredPostings: contract.addonHotelRequiredPostingsSource,
    postings: contract.addonHotelPostingsSource,
  } as const;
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
