import {nativeFinanceLockEffect,nativeFinanceReadAll} from './native-finance-read';
import 'server-only';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {requirePermission} from '@erpx/identity-access-server/public/iam-permissions';
import {requireQueuedCommandAuthority} from '@erpx/identity-access-server/public/queued-command-authority';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import { assertProductionModuleEnabled } from "@erpx/pms-server/public/feature-availability";
import {salesGoodsPostingFulfillmentSources} from '@erpx/commerce-server/public/sales-goods-posting-sources';
import {approvedSalesPostingDefaults,approvedSalesPostingDefaultMatches,approvedSalesPostingEffectiveService} from '@erpx/finance-server/adapters/approved-sales-posting-defaults';
import {commercePostingFinanceReferences,validateCommercePostingFinanceReferences} from '@erpx/finance-server/adapters/commerce-posting-setup';
import type {SalesGoodsPostingSetupInput} from '@erpx/commerce-server/public/sales-goods-posting-setup';

export async function requireSalesGoodsPostingFinanceAuthority(database:SqlDatabase,actor:WorkContext){
 requirePermission(actor,'finance.read');requirePermission(actor,'finance.write');
 if(actor.scope.kind!=='holding'||actor.branchId||actor.departmentId)throw new ApiError(403,'COMPANY_SCOPE_REQUIRED','Use a current Company Finance assignment for Sales goods posting setup.');
 const current=await requireQueuedCommandAuthority(database,actor,'finance.write');requirePermission(current,'finance.read');
 await assertProductionModuleEnabled(database,actor.companyId,'sales');await assertProductionModuleEnabled(database,actor.companyId,'finance');return current;
}
/** Financial source images stay inside the owner. No chart/account permission
 * or package is inferred from a caller's source label. */
export function salesGoodsPostingFinanceSourceLocks(database:SqlDatabase){return [nativeFinanceLockEffect('finance_lock_sales_goods_posting_sources_share',[],database)];}
export async function salesGoodsPostingFinanceState(database:SqlDatabase,actor:WorkContext){
 const [references,approved,money,history]=await Promise.all([
  commercePostingFinanceReferences(database,actor),
  approvedSalesPostingDefaults(database,actor.companyId),
  nativeFinanceReadAll<{kind:string;source:string}>('finance_rd_sales_goods_settings_image',[actor.companyId,actor.companyId,actor.companyId],database),
  nativeFinanceReadAll<{kind:string;source:string}>('finance_rd_sales_goods_posting_history',[actor.companyId],database),
 ]);
 const {defaults,expectedSalesDefaults,service}=approved;
 return {references,defaults,expectedSalesDefaults,service,retainedFinancialImage:JSON.stringify([approved.editions.map(row=>row.source),history.results]),historyInvalid:history.results.some(row=>row.kind==='integrity'&&Object.values(JSON.parse(row.source) as Record<string,boolean>).some(Boolean)),defaultsBlocked:approved.defaultsBlocked,image:JSON.stringify([references.image,approved.editions.map(row=>row.source),money.results,history.results])};
}
export async function validateSalesGoodsPostingFinanceState(database:SqlDatabase,actor:WorkContext,input:SalesGoodsPostingSetupInput,requiresApprovedDefaults:boolean){
 const state=await salesGoodsPostingFinanceState(database,actor);
 if(state.historyInvalid)throw new ApiError(409,'SALES_GOODS_POSTING_HISTORY_REQUIRES_REVIEW','The existing Sales financial source has a missing or foreign owner relationship. Reconcile the original source before initial goods setup.');
 await validateCommercePostingFinanceReferences(database,actor,input);
 if(state.defaultsBlocked||requiresApprovedDefaults&&!state.defaults)throw new ApiError(409,'SALES_DEFAULTS_REQUIRED','Restore or independently approve current Sales defaults before adding goods posting to existing documents.');
 if(JSON.stringify(input.expectedSalesDefaults)!==JSON.stringify(state.expectedSalesDefaults))throw new ApiError(409,'SALES_GOODS_POSTING_DEFAULTS_CHANGED','The reviewed Sales defaults edition changed. Keep the mapping draft and review the current edition.');
 if(!approvedSalesPostingDefaultMatches(state.defaults,input))throw new ApiError(409,'SALES_GOODS_POSTING_DEFAULTS_CHANGED','Retain the current independently approved Sales ledger, currency, receivable, revenue and VAT settings.');
}
/** Inserting a genuine goods mapping must leave the effective reviewed Sales
 * settings intact, including the original optional no-VAT default behavior. */
export function salesGoodsPostingEffectiveService(database:SqlDatabase,actor:WorkContext){return approvedSalesPostingEffectiveService(database,actor.companyId);}
