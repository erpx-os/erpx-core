import 'server-only';
import { PP_LOCK_EXPENSE_PAYMENT_DRAFT_ROW, PP_LOCK_EXPENSE_ROW, ppLockFirst } from './pp-lock-tail-r68-native';
import { PP_GUARD_EXPENSE_PAYMENT_CANCEL_DRAFT, PP_GUARD_EXPENSE_PAYMENT_CANCEL_PARENT, PP_GUARD_EXPENSE_PAYMENT_CANCEL_NATIVE_SOURCE, PP_GUARD_EXPENSE_PAYMENT_CANCEL_TREASURY } from './pp-read-tail-r69-native';
import { nativePpGuard } from '@erpx/people-payroll-server/adapters/native-people-payroll-command';
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
import { nativePeopleBatchA } from '@erpx/collaboration-server/public/native/native-people-batch-a';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {holdingResources} from '../../../../../platform/runtime/server/src/public/runtime';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {requirePermission} from '@erpx/identity-access-server/public/iam-permissions';
import {assertion} from "@erpx/workflow-server/public/command-assertions";
import {staffGuard} from '@erpx/operations-server/public/staff-policy';
import {createCancelExpensePayment} from '@erpx/people-payroll-server/application/expense-payment-cancellation';
import {expensePaymentCancellationSchema,type ExpensePaymentCancellationInput} from '@erpx/people-payroll-server/domain/expense-payment-cancellation';
import {expenseMutation,expenseCommandPort} from '@erpx/people-payroll-server/adapters/expense-command-port';
import {paymentFromDatabase} from '@erpx/people-payroll-server/public/expense-payment-read';
import {expensePayers} from '@erpx/people-payroll-server/adapters/expense-workflow-read';
import {expenseAuthoritySnapshot} from '@erpx/people-payroll-server/adapters/expense-routing';
import {withExpensePurchasedCommand,expenseFinalRead} from '@erpx/people-payroll-server/adapters/expense-purchases';
import {expensePaymentDraftExpenseId} from '@erpx/people-payroll-server/adapters/document-page-payment-source';
export {expensePaymentCancellationSchema} from '@erpx/people-payroll-server/domain/expense-payment-cancellation';
export type {ExpensePaymentCancellationInput,ExpensePaymentCancellationResult} from '@erpx/people-payroll-server/domain/expense-payment-cancellation';

function nativeCancellation(database:SqlDatabase){
 const payment=async(actor:WorkContext,id:string)=>{
   const draft=await expensePaymentDraftExpenseId(database,id,actor.companyId);
   if(!draft)throw new ApiError(404,'PAYMENT_DRAFT_NOT_FOUND','Payment preparation not found in this Company.');
   // Canonical parent -> child row order, before the native command receipt.
   await ppLockFirst(PP_LOCK_EXPENSE_ROW, [draft.expense_id, actor.companyId], database, actor.companyId);
   await ppLockFirst(PP_LOCK_EXPENSE_PAYMENT_DRAFT_ROW, [id, actor.companyId], database, actor.companyId);
   return paymentFromDatabase(database,actor,id);
  }
 return createCancelExpensePayment({
  ...expenseCommandPort(database),authorize:actor=>{requirePermission(actor,'expense.pay');},
  payment,
  history:async(actor,expenseId,id,input)=>{
   const read=await payment(actor,id);
   if(read.expense.id!==expenseId||read.draft.expense_id!==expenseId||read.draft.status!=='cancelled'||Number(read.draft.version)<input.expectedVersion+1||!(await expensePayers(database,read.expense)).includes(actor.userId))throw new ApiError(403,'EXPENSE_PAYMENT_HISTORY_UNAVAILABLE','The cancelled payment preparation is not available to the current independent Treasury role.');
   const current=(await nativePeoplePayrollReadAll<{draft:string;expense:string}>('people_payroll_rd_expense_payment_cancel_image_terminal',[id,expenseId,actor.companyId,actor.assignmentId,actor.userId],database)).results[0];
   if(!current)throw new ApiError(409,'EXPENSE_PAYMENT_HISTORY_UNAVAILABLE','The exact native payment cancellation history is unavailable.');
   const authority=await expenseAuthoritySnapshot(database,actor.companyId);
   expenseFinalRead(database,actor,async()=>{const valid=await nativePeoplePayrollReadAll<{ok:boolean}>('people_payroll_rd_expense_payment_cancel_validity_history',[id,actor.companyId,current.draft,current.expense,actor.assignmentId,actor.userId,...authority.args],database).then(result=>result.results[0]?.ok);if(valid!==true)throw new ApiError(409,'EXPENSE_PAYMENT_CHANGED','The original cancellation history or Treasury authority changed before recovery completed.');});
  },payers:row=>expensePayers(database,row),
  prepare:async(actor,id,expenseId,input,key)=>{
   const now=Date.now(),source=(await nativePeoplePayrollReadAll<{draft:string;expense:string}>('people_payroll_rd_expense_payment_cancel_image_current',[id,expenseId,actor.companyId],database)).results[0];
   if(!source)throw new ApiError(409,'EXPENSE_PAYMENT_CHANGED','The original payment preparation changed.');
   const authority=await expenseAuthoritySnapshot(database,actor.companyId),expectedDraft={...JSON.parse(source.draft),status:'cancelled',version:input.expectedVersion+1,updated_at:now};
   const independentArgs=[expenseId,actor.companyId,actor.assignmentId,actor.userId];
   expenseFinalRead(database,actor,async()=>{
    const final=await nativePeoplePayrollReadAll<{ok:boolean}>('people_payroll_rd_expense_payment_cancel_validity_final',[id,actor.companyId,JSON.stringify(expectedDraft),source.expense,id,actor.companyId,...independentArgs,...authority.args],database).then(result=>result.results[0]?.ok);
    if(final!==true)throw new ApiError(409,'EXPENSE_PAYMENT_CHANGED','The payment source or independent Treasury authority changed before cancellation completed.');
   });
   return expenseMutation({id,expenseId,status:'cancelled' as const,version:input.expectedVersion+1,expenseVersion:input.expenseVersion,reason:input.reason,paymentNotExecuted:true as const},[
    staffGuard(database,key,actor.companyId,actor.userId),authority.guard(key),
    nativePpGuard(PP_GUARD_EXPENSE_PAYMENT_CANCEL_PARENT,key,'payment-cancel-parent',[expenseId,actor.companyId,input.expenseVersion,source.expense]),
    nativePpGuard(PP_GUARD_EXPENSE_PAYMENT_CANCEL_DRAFT,key,'payment-cancel-draft',[id,actor.companyId,expenseId,input.expectedVersion,source.draft]),
    nativePpGuard(PP_GUARD_EXPENSE_PAYMENT_CANCEL_NATIVE_SOURCE,key,'payment-cancel-native',[id,actor.companyId]),nativePpGuard(PP_GUARD_EXPENSE_PAYMENT_CANCEL_TREASURY,key,'payment-cancel-treasury',independentArgs),
    await nativePeopleBatchA(database).cancelPayment({companyId:actor.companyId,now,id,expectedVersion:input.expectedVersion}),
   ]);
  },
 });
}
function nativeExpensePaymentCancellation(database:SqlDatabase){
 return (actor:WorkContext,expenseId:string,id:string,input:ExpensePaymentCancellationInput,key:string)=>withExpensePurchasedCommand(database,actor,{key,purpose:'settle-existing',requireUnit:true},tx=>nativeCancellation(tx)(actor,expenseId,id,input,key));
}
export async function cancelExpensePayment(actor:WorkContext,expenseId:string,id:string,raw:ExpensePaymentCancellationInput,key:string){
 const input=expensePaymentCancellationSchema.parse(raw);requirePermission(actor,'expense.pay');
 return nativeExpensePaymentCancellation((await holdingResources(actor.holdingId)).write)(actor,expenseId,id,input,key);
}
