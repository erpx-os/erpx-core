import "server-only";
import {nativeFinanceReadAll,nativeFinanceReadFirst,nativeFinanceReadStatement} from './native-finance-read';
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import {checkPurchasedCapability} from "@erpx/commercial-server/public/purchase-command-boundary";
import {financePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";

export const groupCompanyPurchases = (companies: readonly string[]) => [...new Set(companies.filter(company=>typeof company==="string"&&company.length>0))].map(companyId => ({companyId,capability:"finance.accounting",purpose:"history" as const}));
export async function requireGroupCompanyHistory(database: SqlDatabase, companyId: string) {
  await checkPurchasedCapability(database,await financePackageEnforcementMode(),{companyId,capability:"finance.accounting",purpose:"history"});
}
export async function groupHistoryPredicate() {
  // Mode probe only (retire.finance.read-tail-fragments-sql): every consumer
  // compares the result against "TRUE" and otherwise discards it, selecting
  // the plain or enforced native kind. Enforced mode plans the zero-bind
  // probe fragment so the comparison stays exact without composing SQL here.
  if (await financePackageEnforcementMode() !== "enforced") return (_company: string) => "TRUE";
  const probe = (await nativeFinanceReadStatement('finance_rd_group_history_probe', [])).sql;
  return (_company: string) => probe;
}
/** A retained edition contains complete source books; never substitute zero
 * balances for a Company whose financial history is unavailable. */
export async function groupEditionPurchases(database: SqlDatabase, actor: WorkContext, id: string) {
  const row = await nativeFinanceReadFirst<{content_json:string}>('finance_rd_group_edition_content', [id,actor.holdingId,actor.companyId], database);
  if (!row) return [];
  const content = JSON.parse(row.content_json) as {entities?:{companyId?:string}[]};
  if (!Array.isArray(content.entities) || content.entities.length<2 || content.entities.some(entity => typeof entity.companyId !== "string" || entity.companyId.length===0)) throw new ApiError(409,"GROUP_PURCHASE_SOURCE_INVALID","The retained edition's Company sources are invalid.");
  return groupCompanyPurchases(content.entities.map(entity=>entity.companyId!));
}
export async function registeredGroupPurchases(database: SqlDatabase, actor: WorkContext, entityIds?: readonly string[]) {
  const rows = entityIds
    ? (await nativeFinanceReadAll<{company_id:string}>('finance_rd_group_entity_ids',[actor.holdingId,entityIds.join(',')],database)).results
    : (await nativeFinanceReadAll<{company_id:string}>('finance_rd_group_entity_active',[actor.holdingId],database)).results;
  return groupCompanyPurchases(rows.map(row=>row.company_id));
}

export async function groupRecordPurchases(database:SqlDatabase,actor:WorkContext,kind:"ownership"|"acquisition"|"pair"|"intercompany",id:string){
 if(kind==="ownership"||kind==="acquisition"){
  const row=await nativeFinanceReadFirst<{investor_entity_id:string;investee_entity_id:string}>(kind==="ownership"?'finance_rd_group_purchase_ownership_row':'finance_rd_group_purchase_acquisition_row',[id,actor.holdingId,actor.companyId],database);return row?registeredGroupPurchases(database,actor,[row.investor_entity_id,row.investee_entity_id]):[];
 }
 const row=await nativeFinanceReadFirst<{source_company_id:string;target_company_id:string}>(kind==="pair"?'finance_rd_group_purchase_pair_companies':'finance_rd_group_purchase_intercompany_companies',[id,actor.holdingId],database);return groupCompanyPurchases(row?[row.source_company_id,row.target_company_id]:[]);
}

