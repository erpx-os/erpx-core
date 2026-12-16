import 'server-only';
import { nativePeoplePayrollReadAll } from './native-people-payroll-read';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {loadIamAuthority} from '@erpx/identity-access-server/public/iam-store';
import {currentAssignmentReadScope} from '@erpx/identity-access-server/public/record-source-authority';
import {activeStaff,type StaffActor} from '@erpx/operations-server/public/staff-policy';
import {purchasedCapability} from '@erpx/commercial-server/public/rules/packages';
import {readCompanyPurchaseFacts} from '@erpx/commercial-server/public/package-grants';
import {hasWorkforceProductRecordHistory} from '@erpx/people-payroll-server/adapters/workforce-record-purchases';
import type {WorkforceSelfServiceEntry,WorkforceSelfServiceEntryScope} from '@erpx/platform-contracts/workforce-self-service-entry';
/** Read-only role candidate discovery, never an acting WorkContext or role
 * selection. Original active employment and exact record privacy still apply. */
export async function workforceProductSelfServiceEntry(database:SqlDatabase,scope:WorkforceSelfServiceEntryScope,target:WorkforceSelfServiceEntry){
 if(!Number.isSafeInteger(scope.assignmentVersion)||scope.assignmentVersion<1)return null;
 try{
  const iam=await loadIamAuthority(database,scope.companyId,scope.userId,scope.role,scope.sessionId),actor:StaffActor={userId:scope.userId,assignmentId:scope.assignmentId,role:scope.role,companyId:scope.companyId,branchId:scope.branchId,departmentId:scope.departmentId,iam};
  const current=await currentAssignmentReadScope(actor,'workforce_actor_scope');
  const scopeKind=current.args.length===16?'people_payroll_rd_self_service_entry_scope_base':current.args.length===20?'people_payroll_rd_self_service_entry_scope_hr':null;
  if(!scopeKind)throw new ApiError(503,'PEOPLE_PAYROLL_NATIVE_READ_UNAVAILABLE','The native People Payroll read service is unavailable.');
  if(!(await nativePeoplePayrollReadAll<Record<string,unknown>>(scopeKind,[scope.companyId,scope.branchId,scope.departmentId,...current.args,scope.assignmentId,scope.assignmentVersion,scope.sessionId??null,scope.companyId,scope.userId],database)).results[0])return null;
  if(target.kind==='leave-record'||target.kind==='overtime-record'){
   if(!await hasWorkforceProductRecordHistory(database,actor,target.kind==='leave-record'?'leave':'overtime',target.id))return null;
  }else{
   // This is the same activeStaff owner used by the original module-free
   // Leave summary/create and Overtime self-service, without a directory grant.
   await activeStaff(database,scope.companyId,scope.userId);
   const facts=await readCompanyPurchaseFacts(database,scope.companyId);
   if(!purchasedCapability(facts.grants,scope.companyId,'people.workforce','history',Date.now(),facts.history).allowed)return null;
  }
  return {capability:'people.workforce',purchasePurpose:'history' as const};
 }catch(error){if(error instanceof ApiError&&([403,404].includes(error.status)||(error.status===409&&error.code==='STAFF_LINK_REQUIRED')))return null;throw error;}
}
