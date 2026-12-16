import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {payrollFinalPayCancellationMoneyImage} from '@erpx/finance-server/public/payroll-final-pay-cancellation-sources';
import type {FinalPayCancellationSource} from '@erpx/people-payroll-server/domain/final-pay-cancellation';
export async function readFinalPayCancellationSource(database:SqlDatabase,actor:WorkContext,runId:string,excludeEventId=''){
 const result=(await nativePeoplePayrollReadAll<Omit<FinalPayCancellationSource,'image'|'noMoneyEffects'>&{financeImage?:string}>('people_payroll_rd_final_pay_cancellation_source',[excludeEventId,runId,actor.companyId],database)).results[0] ?? null;
 if(!result)return null;
 const money=await payrollFinalPayCancellationMoneyImage(database,actor.companyId,runId),children=JSON.parse(result.childrenImage) as Record<string,Array<Record<string,unknown>>>;
 const noMoneyEffects=!money.hasMoneyEffects&&children.postings.length===0&&children.payslips.length===0&&children.batches.length===0&&children.deductions.length===0&&children.corrections.length===0&&!children.items.some(item=>item.status==='approved'||item.status==='posted');
 return {...result,financeImage:money.image,noMoneyEffects,image:JSON.stringify([result.preparationImage,result.runImage,result.taskImage,result.caseImage,result.engagementImage,result.childrenImage,result.eventsImage,money.image,result.originalPreparation,result.originalParentCancellation])};
}
/** Owner-native final-pay schema probe. SQL is planned by the People Payroll
 * native read port (`RD_FINAL_PAY_CANCELLATION_SCHEMA_AVAILABLE`) and executed
 * on the caller's open unit; this module carries no SQL for this read. */
export async function finalPayCancellationSchemaAvailable(database:SqlDatabase){
  const result=await nativePeoplePayrollReadAll<{ready:boolean}>('people_payroll_rd_final_pay_cancellation_schema_available',[],database);
  return Boolean(result.results[0]?.ready);
}
