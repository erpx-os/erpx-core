import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeFinanceReadFirst} from './native-finance-read';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import type {CommercePostingSetupConfiguration} from '@erpx/commerce-server/public/posting-setup';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {validateCommercePostingFinanceReferences} from '@erpx/finance-server/adapters/commerce-posting-setup';
import {salesGoodsPostingFinanceState} from '@erpx/finance-server/adapters/sales-goods-posting-setup';
import {manufacturingExistingPostingEconomicReferences} from '@erpx/manufacturing-server/public/existing-posting-sources';

/** Only the original Manufacturing owner's actual Finance foreign keys. Full
 * owner rows stay private; no caller SQL, source label or Company-wide scan. */
export async function manufacturingExistingPostingFinancialHistory(database:SqlDatabase,actor:WorkContext){
 const source=await manufacturingExistingPostingEconomicReferences(database,actor.companyId);
 const state=await nativeFinanceReadFirst<{image:string;invalid:boolean}>('finance_rd_manufacturing_existing_posting_image',[JSON.stringify(source.journalIds),JSON.stringify(source.orderIds),actor.companyId,actor.companyId,actor.companyId],database);
 if(!state)throw new ApiError(503,'MANUFACTURING_POSTING_SOURCE_UNAVAILABLE','The original Manufacturing financial evidence is unavailable.');
 return {image:JSON.stringify([source.image,state.image]),invalid:source.invalid||state.invalid};
}

/** Confirmation retains BOTH the real nine-role row and the original reader's
 * effective reviewed Sales overrides. It never reconciles them by rewriting. */
export async function validateManufacturingExistingPostingFinanceState(database:SqlDatabase,actor:WorkContext,configuration:CommercePostingSetupConfiguration){
 const state=await salesGoodsPostingFinanceState(database,actor),history=await manufacturingExistingPostingFinancialHistory(database,actor);
 await validateCommercePostingFinanceReferences(database,actor,configuration);
 if(state.references.charts.find(row=>row.id===configuration.chartId)?.base_currency!=='THB')throw new ApiError(422,'MANUFACTURING_CURRENCY_ADAPTER','The original production accounting adapter requires a THB functional chart.');
 if(state.historyInvalid||state.defaultsBlocked||history.invalid)throw new ApiError(409,'MANUFACTURING_POSTING_HISTORY_REQUIRES_REVIEW','Reconcile the original financial source before confirming this unchanged mapping.');
 const d=state.defaults;
 if(d){
  if(d.chart_id!==configuration.chartId||d.currency!==configuration.currency)throw new ApiError(409,'MANUFACTURING_POSTING_SOURCE_CHANGED','Retain the actual reviewed Sales chart and document currency.');
  await validateCommercePostingFinanceReferences(database,actor,{...configuration,receivableAccountId:d.receivable_account_id,revenueAccountId:d.revenue_account_id,outputTaxAccountId:d.tax_account_id??configuration.outputTaxAccountId});
 }
 return state;
}
