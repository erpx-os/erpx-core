import 'server-only';
import {nativeFinanceReadAll} from './native-finance-read';
import {nativeFinanceLockEffect} from './native-finance-lock';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {requirePermission} from '@erpx/identity-access-server/public/iam-permissions';
import {requireQueuedCommandAuthority} from '@erpx/identity-access-server/public/queued-command-authority';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {requireFinanceMoneyScale} from '@erpx/finance-server/public/finance-money-policy';
import { assertProductionModuleEnabled } from "@erpx/pms-server/public/feature-availability";

type Chart={id:string;name:string;base_currency:string;status:string;version:number;source:string};
type Account={id:string;chart_id:string;code:string;name:string;category:string;currency:string;control_kind:string;status:string;version:number;source:string};
type Mapping={chartId:string;currency:string;receivableAccountId:string;payableAccountId:string;revenueAccountId:string;inventoryAccountId:string;clearingAccountId:string;cogsAccountId:string;inputTaxAccountId:string;outputTaxAccountId:string;cashAccountId:string};
const rules={receivableAccountId:['asset','receivable'],payableAccountId:['liability','payable'],revenueAccountId:['revenue','none'],inventoryAccountId:['asset','none'],clearingAccountId:['liability','none'],cogsAccountId:['expense','none'],inputTaxAccountId:['asset','none'],outputTaxAccountId:['liability','none'],cashAccountId:['asset','bank']} as const;

/** Same Company-level finance.write rule as the original initial ledger setup,
 * plus the original finance.read authority for chart/account references.
 * Current published IAM/selected context is checked without granting Finance. */
export async function requireCommercePostingFinanceAuthority(database:SqlDatabase,actor:WorkContext){
 requirePermission(actor,'finance.read');
 requirePermission(actor,'finance.write');
 if(actor.scope.kind!=='holding'||actor.branchId||actor.departmentId)throw new ApiError(403,'COMPANY_FINANCE_REQUIRED','Use a Company Finance assignment for initial posting configuration.');
 const current=await requireQueuedCommandAuthority(database,actor,'finance.write');
 requirePermission(current,'finance.read');
 await assertProductionModuleEnabled(database,actor.companyId,'procurement');await assertProductionModuleEnabled(database,actor.companyId,'finance');
 return current;
}
export function commercePostingFinanceSourceReadLocks(database:SqlDatabase){return [nativeFinanceLockEffect('finance_lock_commerce_posting_setup_share',[],database)];}
/** Native owner rows stay private; consumers project only explicit choices. */
export async function commercePostingFinanceReferences(database:SqlDatabase,actor:WorkContext){
 const [charts,accounts]=await Promise.all([
  nativeFinanceReadAll<Chart>('finance_rd_commerce_posting_charts',[actor.companyId],database),
  nativeFinanceReadAll<Account>('finance_rd_commerce_posting_accounts',[actor.companyId],database),
 ]);
 return {charts:charts.results,accounts:accounts.results,image:JSON.stringify([charts.results.map(row=>row.source),accounts.results.map(row=>row.source)])};
}
/** No placeholder or cross-Company account can establish a posting role.
 * Document and functional accounts may differ, as in original foreign goods. */
export async function validateCommercePostingFinanceReferences(database:SqlDatabase,actor:WorkContext,input:Mapping){
 const references=await commercePostingFinanceReferences(database,actor),chart=references.charts.find(row=>row.id===input.chartId&&row.status==='active');
 if(!chart)throw new ApiError(422,'COMMERCE_POSTING_ACCOUNTS_INVALID','Choose an active chart belonging to this Company.');
 const accounts=new Map(references.accounts.map(row=>[row.id,row]));
 for(const field of Object.keys(rules) as Array<keyof typeof rules>){
  const account=accounts.get(input[field]),[category,control]=rules[field];
  if(!account||account.status!=='active'||account.chart_id!==chart.id||account.category!==category||account.control_kind!==control||![input.currency,chart.base_currency].includes(account.currency))
   throw new ApiError(422,'COMMERCE_POSTING_ACCOUNTS_INVALID','Every selected posting role must use an active Company account in the selected chart with its original category, control and currency meaning.');
 }
 await requireFinanceMoneyScale(database,actor.companyId,input.currency);await requireFinanceMoneyScale(database,actor.companyId,chart.base_currency);
 return references;
}
