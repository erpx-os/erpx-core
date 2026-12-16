import "server-only";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {SqlDatabase,SqlStatement} from "@erpx/platform-runtime-server/public/runtime/types";
import {nativePeoplePayrollReadAll} from "./native-people-payroll-read";
import {nativePpGuard,nativePpLock} from "@erpx/people-payroll-server/adapters/native-people-payroll-command";
import {PP_LOCK_PAYROLL_DEDUCTION_ADVANCES,PP_LOCK_PAYROLL_DEDUCTION_REPAYMENTS} from "./pp-lock-tail-r68-native";
import {PP_GUARD_PAYROLL_DEDUCTION_SOURCE} from "./pp-read-tail-r69-native";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import { payrollDeductions } from '@erpx/collaboration-server/public/native/native-payroll-deductions';
import {BusinessRuleError} from '@erpx/platform-shared-server/index';import {createPayrollDeductionApplication,type PayrollDeductionMutation,type PayrollDeductionItem} from '@erpx/people-payroll-server/application/payroll-deductions';export async function preparePayrollDeductionConsumption(write:SqlDatabase,actor:WorkContext,runId:string,journalId:string,receivableAccountId:string|undefined,key:string){try{return await createPayrollDeductionApplication({clock:{now:Date.now},items:async runId=>(await nativePeoplePayrollReadAll<PayrollDeductionItem>('people_payroll_rd_payroll_deduction_items',[runId],write)).results,stage:async (m:PayrollDeductionMutation)=>{const{actor,runId,journalId,receivableAccountId,key,now,installments}=m; const guards:SqlStatement[]=[
  nativePpLock(PP_LOCK_PAYROLL_DEDUCTION_ADVANCES,[installments.map(row=>row.id).join(',')]).withContext({companyId:actor.companyId,db:write}),
  nativePpLock(PP_LOCK_PAYROLL_DEDUCTION_REPAYMENTS,[installments.map(row=>row.id).join(',')]).withContext({companyId:actor.companyId,db:write}),
 ];
 const steps:SqlStatement[]=[];
 for(const [index,row] of installments.entries()){
  guards.push(nativePpGuard(PP_GUARD_PAYROLL_DEDUCTION_SOURCE,key,`deduction-source-${index}`,[row.id,actor.companyId,row.version,row.amount,runId,row.engagementId]));
  steps.push(await payrollDeductions(write, actor.companyId).consumption({ id: `payroll-deduction-${key}-${index}`, companyId: actor.companyId, repaymentId: row.id, sourceVersion: row.version, runId, itemId: row.itemId, journalId, receivableAccountId, amount: row.amount, key, now }));
  steps.push(await payrollDeductions(write, actor.companyId).collect({ runId, repaymentId: row.id, companyId: actor.companyId, version: row.version }));
 }
 steps.push(await payrollDeductions(write, actor.companyId).close({ now, companyId: actor.companyId, runId }));
 return {guards,steps};}}).preparePayrollDeductionConsumption(actor,runId,journalId,receivableAccountId,key);}catch(error){if(error instanceof BusinessRuleError)throw new ApiError(error.status,error.code,error.message);throw error;}}
