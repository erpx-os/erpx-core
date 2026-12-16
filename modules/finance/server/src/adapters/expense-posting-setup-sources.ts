import 'server-only';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {requirePermission} from '@erpx/identity-access-server/public/iam-permissions';
import {requireQueuedCommandAuthority} from '@erpx/identity-access-server/public/queued-command-authority';
import { assertProductionModuleEnabled } from "@erpx/pms-server/public/feature-availability";
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import type {ExpensePostingSetupInput} from '@erpx/commerce-server/public/expense-posting-setup';
import {salesGoodsPostingFinanceState,salesGoodsPostingEffectiveService} from '@erpx/finance-server/adapters/sales-goods-posting-setup';
import {validateCommercePostingFinanceReferences} from '@erpx/finance-server/adapters/commerce-posting-setup';
import {approvedSalesPostingDefaultMatches} from '@erpx/finance-server/adapters/approved-sales-posting-defaults';
import {nativeFinanceReadFirst} from './native-finance-read';
import {nativeFinanceLockEffect} from './native-finance-lock';

/** Original Company Finance setup authority; no Supply/Sales/Stock module or
 * purchase is inferred from the physical Commerce mapping table. */
export async function requireExpensePostingFinanceAuthority(database:SqlDatabase,actor:WorkContext,permission:'finance.write'|'finance.approve'='finance.write'){
 requirePermission(actor,'finance.read');requirePermission(actor,permission);
 if(actor.scope.kind!=='holding'||actor.branchId||actor.departmentId)throw new ApiError(403,'COMPANY_FINANCE_REQUIRED','Use a current Company Finance assignment for Expense posting setup.');
 const current=await requireQueuedCommandAuthority(database,actor,permission);requirePermission(current,'finance.read');
 if(current.scope.kind!=='holding'||current.branchId||current.departmentId||current.companyId!==actor.companyId)throw new ApiError(403,'COMPANY_FINANCE_REQUIRED','Use the original Company Finance assignment.');
 for(const feature of ['people_payroll','finance'])await assertProductionModuleEnabled(database,actor.companyId,feature);return current;
}
export function expensePostingFinanceReadLocks(database:SqlDatabase){return [nativeFinanceLockEffect('finance_lock_posting_setup_read_share',[],database)];}
export async function expensePostingFinanceState(database:SqlDatabase,actor:WorkContext){
 const [original,expense]=await Promise.all([
  salesGoodsPostingFinanceState(database,actor),
  nativeFinanceReadFirst<{economics:boolean;image:string}>('finance_rd_expense_posting_setup_state',[actor.companyId],database),
 ]);
 if(!expense)throw Error('Original Expense Finance source unavailable.');return {...original,expenseEconomics:expense.economics,retainedExpenseFinancialImage:expense.image,image:JSON.stringify([original.image,original.expectedSalesDefaults,expense.image])};
}
export async function validateExpensePostingFinanceState(database:SqlDatabase,actor:WorkContext,input:ExpensePostingSetupInput,requiresApprovedDefaults:boolean){
 const state=await expensePostingFinanceState(database,actor);
 if(state.historyInvalid||state.expenseEconomics)throw new ApiError(409,'EXPENSE_POSTING_HISTORY_REQUIRES_REVIEW','Reconcile the original Expense and Sales financial source before initial setup.');
 await validateCommercePostingFinanceReferences(database,actor,input);
 if(state.defaultsBlocked||requiresApprovedDefaults&&!state.defaults)throw new ApiError(409,'SALES_DEFAULTS_REQUIRED','Restore or independently approve current Sales defaults before adding posting roles to existing documents.');
 if(JSON.stringify(input.expectedSalesDefaults??null)!==JSON.stringify(state.expectedSalesDefaults)||!approvedSalesPostingDefaultMatches(state.defaults,input))throw new ApiError(409,'EXPENSE_POSTING_DEFAULTS_CHANGED','Retain the independently approved Sales chart, currency, receivable, revenue and VAT meaning.');
 return state;
}
export {salesGoodsPostingEffectiveService as expensePostingEffectiveService};
