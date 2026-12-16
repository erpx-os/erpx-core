import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeFinanceReadFirst} from './native-finance-read';
import {nativeFinanceLockEffect} from './native-finance-lock';
/** Fixed native lineage only, never a grant to read arbitrary Finance rows. */
export function payrollFinalPayCancellationFinanceSourceLocks(database:SqlDatabase){return [nativeFinanceLockEffect('finance_lock_payroll_final_pay_journals_share',[],database)];}
export async function payrollFinalPayCancellationMoneyImage(database:SqlDatabase,companyId:string,runId:string){
 const row=await nativeFinanceReadFirst<{present:boolean;image:string}>('finance_rd_payroll_final_pay_cancellation_money',[companyId,runId],database);
 if(!row)throw Error('PAYROLL_FINAL_PAY_CANCELLATION_MONEY_SOURCE_REQUIRED');return {hasMoneyEffects:row.present,image:row.image};
}
