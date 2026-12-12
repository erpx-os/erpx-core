import { PP_LOCK_TABLE_FINAL_PAY_TERMINAL, ppLockRows } from './pp-lock-tail-r68-native';
import 'server-only';
import {recordAttachmentVersionSourceReadLocks} from '@erpx/files-server/public/record-version-receipts';
import {payrollFinalPayCancellationFinanceSourceLocks} from '@erpx/finance-server/public/payroll-final-pay-cancellation-sources';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
export async function finalPayCancellationTerminalSourceReadLocks(database:SqlDatabase){
 await ppLockRows(PP_LOCK_TABLE_FINAL_PAY_TERMINAL, [], database);
 await database.batch(recordAttachmentVersionSourceReadLocks(database));for(const lock of payrollFinalPayCancellationFinanceSourceLocks(database))await lock.run();
}
export async function finalPayCancellationTerminal(database:SqlDatabase,companyId:string,preparationId:string){return Boolean((await nativePeoplePayrollReadAll('people_payroll_rd_final_pay_cancellation_terminal',[companyId,preparationId,companyId],database)).results[0]);}
