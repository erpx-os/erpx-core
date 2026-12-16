import 'server-only';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {requirePermission} from '@erpx/identity-access-server/public/iam-permissions';
import {requireQueuedCommandAuthority} from '@erpx/identity-access-server/public/queued-command-authority';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeFinanceLockEffect} from './native-finance-lock';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {salesGoodsPostingFinanceState,validateSalesGoodsPostingFinanceState} from '@erpx/finance-server/adapters/sales-goods-posting-setup';
import type {PosPostingSetupInput} from '@erpx/commerce-server/public/pos-posting-setup';
import { assertProductionModuleEnabled } from "@erpx/pms-server/public/feature-availability";
/** Original Company Finance setup authority, without Finance discovery or a
 * personal Finance module requirement. The actual POS owner still separately
 * requires its three original bootstrap permissions and independent review. */
export async function requirePosStartupFinanceAuthority(database:SqlDatabase,actor:WorkContext,permission:'finance.read'|'finance.write'|'finance.approve'='finance.write'){
 requirePermission(actor,'finance.read');requirePermission(actor,permission);
 if(actor.scope.kind!=='holding'||actor.branchId||actor.departmentId)throw new ApiError(403,'COMPANY_FINANCE_REQUIRED','Use a current Company Finance assignment for POS posting setup.');
 const current=await requireQueuedCommandAuthority(database,actor,permission);requirePermission(current,'finance.read');
 if(current.scope.kind!=='holding'||current.branchId||current.departmentId||current.companyId!==actor.companyId)throw new ApiError(403,'COMPANY_FINANCE_REQUIRED','Use a current Company Finance assignment.');
 for(const feature of ['pos','inventory','finance'] as const)await assertProductionModuleEnabled(database,actor.companyId,feature);
 return current;
}
export {salesGoodsPostingFinanceState as posStartupFinanceState,salesGoodsPostingEffectiveService as posStartupEffectiveService} from '@erpx/finance-server/adapters/sales-goods-posting-setup';
export function posStartupFinanceReadLocks(database:SqlDatabase){return [nativeFinanceLockEffect('finance_lock_posting_setup_read_share',[],database)];}
export async function validatePosStartupFinanceState(database:SqlDatabase,actor:WorkContext,input:PosPostingSetupInput,requiresApprovedDefaults:boolean){
 await validateSalesGoodsPostingFinanceState(database,actor,input,requiresApprovedDefaults);
 const state=await salesGoodsPostingFinanceState(database,actor),chart=state.references.charts.find(row=>row.id===input.chartId);
 if(chart?.base_currency!==input.currency)throw new ApiError(422,'POS_CURRENCY_MISMATCH','The original POS bootstrap requires document currency to equal the active chart functional currency.');
}
