import { nativePpStatement, nativePpGuard } from '@erpx/people-payroll-server/adapters/native-people-payroll-command';
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
import {PP_GUARD_COMMERCE_EXPENSE_CLAIMANT,PP_GUARD_COMMERCE_EXPENSE_VERSION,PP_GUARD_COMMERCE_EXPENSE_UNCLAIMED} from './pp-read-tail-r69-native';
import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {Row} from "@erpx/commerce-server/public/commerce-contracts";
/** Expense reimbursement state belongs to People and is staged in the caller's payment transaction. */
export function commerceExpensePaymentEffects(db:SqlDatabase){return {
 read:(expenseId:string|number|null,invoiceId:string,companyId:string)=>nativePeoplePayrollReadAll<Row>('people_payroll_rd_commerce_expense_effects_read',[expenseId,invoiceId,companyId],db).then(result=>result.results[0]??null),
 stage:(facts:{remainingMinor:number;stageRemainingMinor:number;reimbursedRemainingMinor:number;reimbursedAt:number;updatedAt:number;id:string|number|null})=>nativePpStatement('pp_commerce_expense_payment_effects_stmt_1').bind(facts.remainingMinor,facts.stageRemainingMinor,facts.reimbursedRemainingMinor,facts.reimbursedAt,facts.updatedAt,facts.id),
 independentClaimant:(key:string,label:string,values:string[])=>nativePpGuard(PP_GUARD_COMMERCE_EXPENSE_CLAIMANT,key,label,values),
 version:(key:string,label:string,values:(string|number)[],states:string[])=>nativePpGuard(PP_GUARD_COMMERCE_EXPENSE_VERSION,key,label,[values[0]!,values[1]!,states.join(',')]),
 unclaimed:(key:string,label:string,values:(string|number|null)[])=>nativePpGuard(PP_GUARD_COMMERCE_EXPENSE_UNCLAIMED,key,label,values),
};}
