import "server-only";
import { createHash } from "node:crypto";
import type { PostgresDatabase } from "@erpx/platform-runtime-server/public/runtime/postgres";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { assertPmsPackageObligationSources } from "@erpx/pms-server/adapters/package-obligations";
import { assertPosAddonPackageObligationSources } from "@erpx/pos-server/public/addon-package-obligations";
import contract from "./package-obligation-fragments.json" with { type: "json" };
import { nativePmsReadAll } from "./native-pms-read";

type Input = { companyId:string;packageId:string;packageVersion:number;moduleId:string;now:number };
/** PMS owns the source-key/entry relationship and the guest-account settlement
 * unit. Transfers/reversals follow originalId; a different Hotel bill is never
 * selected merely because it shares a property or a configured GL account.
 * Exact fully rendered bytes for both registered addons live in the Rust-owned
 * `package-obligation-fragments.json` contract (`package_obligation_fragments`);
 * this port carries no statement token and selects by validated package id only. */
export function pmsAddonPackageSettlementSources(packageId:string) {
 if(packageId==='pos-hotel-charge') return {
  accounts: contract.pmsAddonPosAccounts,
  postings: contract.pmsAddonPosPostings,
  requiredPostings: contract.pmsAddonPosRequiredPostings,
  payments: contract.pmsAddonPosPayments,
  stockMoves: contract.pmsAddonPosStockMoves,
 } as const;
 if(packageId==='pms-minibar-linen') return {
  accounts: contract.pmsAddonLinenAccounts,
  postings: contract.pmsAddonLinenPostings,
  requiredPostings: contract.pmsAddonLinenRequiredPostings,
  payments: contract.pmsAddonLinenPayments,
  stockMoves: contract.pmsAddonLinenStockMoves,
 } as const;
 throw new Error('PMS_ADDON_PACKAGE_OBLIGATION_SCOPE_REQUIRED');
}
export function assertPmsAddonPackageObligationSources(owner:PostgresDatabase,database:SqlDatabase,companyId:string,packageId:string) {
  assertPmsPackageObligationSources(owner,database,companyId);
  if(packageId==='pos-hotel-charge')assertPosAddonPackageObligationSources(owner,database,companyId,packageId);
}
export async function pmsAddonPackageObligations(owner:PostgresDatabase,database:SqlDatabase,input:Input) {
  assertPmsAddonPackageObligationSources(owner,database,input.companyId,input.packageId);
  if(input.moduleId!=='pms'||!['pos-hotel-charge','pms-minibar-linen'].includes(input.packageId)||input.packageVersion!==1||!Number.isSafeInteger(input.now)||input.now<0)
    throw new Error('PMS_ADDON_PACKAGE_OBLIGATION_SCOPE_REQUIRED');
  const facts=(await nativePmsReadAll(input.packageId==='pos-hotel-charge'?'pms_rd_addon_package_facts_pos':'pms_rd_addon_package_facts_linen',[input.companyId,input.packageId],database)).results;
  return {companyId:input.companyId,packageId:input.packageId,moduleId:'pms',observedAt:input.now,
    revision:createHash('sha256').update(JSON.stringify({companyId:input.companyId,packageId:input.packageId,packageVersion:input.packageVersion,facts})).digest('hex'),outstanding:facts.length};
}
