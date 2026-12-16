import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
import {nativePpLock} from '@erpx/people-payroll-server/adapters/native-people-payroll-command';
import {PP_LOCK_EXPENSE_POSTING_SETUP} from './pp-lock-tail-r68-native';
/** Initial Finance mapping cannot adopt an original posted or reversed claim.
 * Draft claim intent remains unchanged, not relabelled as executed money. */
export function expensePostingSetupSourceLocks(database:SqlDatabase){return [nativePpLock(PP_LOCK_EXPENSE_POSTING_SETUP,[]).withContext({db:database})];}
export async function expensePostingSetupSources(database:SqlDatabase,companyId:string){
 const row=(await nativePeoplePayrollReadAll<{economics:boolean;image:string}>('people_payroll_rd_expense_posting_setup',[companyId],database)).results[0];
 if(!row)throw Error('Original Expense posting source unavailable.');return row;
}
