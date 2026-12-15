import {expenseCurrentAuthorityImage,requireExpensePurchasedHistory} from "@erpx/people-payroll-server/adapters/expense-purchases";
import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {AttachmentOperation} from "@erpx/files-server/public/attachments/types";
import {workContextGuards} from '@erpx/workflow-server/public/command-guards';
import {iamMutationGuards} from "@erpx/identity-access-server/public/iam-store";
import {checkPurchasedCapability, primePurchaseBoundary, observePurchaseResults} from "@erpx/commercial-server/public/purchase-boundary-client";
import {peoplePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import type {CapabilityPurpose} from "@erpx/commercial-server/public/rules/packages";
import {financeDeferredEffectStatements} from "@erpx/finance-server/public/finance-transactions";
import {requirePayrollCurrentAuthority} from "@erpx/people-payroll-server/adapters/payroll-purchases";
import {nativePpLock,nativePpGuard} from '@erpx/people-payroll-server/adapters/native-people-payroll-command';
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
import {PP_LOCK_ATTACHMENT_SOURCE_PAYROLL_RUN,PP_LOCK_ATTACHMENT_SOURCE_PAYROLL_ADVANCE,PP_LOCK_ATTACHMENT_SOURCE_PAYROLL_FINAL_PAY,PP_LOCK_ATTACHMENT_SOURCE_EXPENSE_CLAIM,PP_LOCK_ATTACHMENT_SOURCE_EXPENSE_PAYMENT,PP_LOCK_ASSIGNMENT_SHARE} from './pp-lock-tail-r68-native';
import {PP_GUARD_ATTACHMENT_SOURCE_PAYROLL_RUN,PP_GUARD_ATTACHMENT_SOURCE_PAYROLL_ADVANCE,PP_GUARD_ATTACHMENT_SOURCE_PAYROLL_FINAL_PAY,PP_GUARD_ATTACHMENT_SOURCE_EXPENSE_CLAIM,PP_GUARD_ATTACHMENT_SOURCE_EXPENSE_PAYMENT} from './pp-read-tail-r69-native';
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {clearWorkflowCommandAssertions} from "@erpx/workflow-server/public/command-assertion-effects";

const attachmentSourceKinds:Record<string,{read:string;lock:string;guard:string}>={
 payroll_run:{read:'people_payroll_rd_attachment_source_payroll_run',lock:PP_LOCK_ATTACHMENT_SOURCE_PAYROLL_RUN,guard:PP_GUARD_ATTACHMENT_SOURCE_PAYROLL_RUN},
 payroll_advance:{read:'people_payroll_rd_attachment_source_payroll_advance',lock:PP_LOCK_ATTACHMENT_SOURCE_PAYROLL_ADVANCE,guard:PP_GUARD_ATTACHMENT_SOURCE_PAYROLL_ADVANCE},
 payroll_final_pay:{read:'people_payroll_rd_attachment_source_payroll_final_pay',lock:PP_LOCK_ATTACHMENT_SOURCE_PAYROLL_FINAL_PAY,guard:PP_GUARD_ATTACHMENT_SOURCE_PAYROLL_FINAL_PAY},
 expense_claim:{read:'people_payroll_rd_attachment_source_expense_claim',lock:PP_LOCK_ATTACHMENT_SOURCE_EXPENSE_CLAIM,guard:PP_GUARD_ATTACHMENT_SOURCE_EXPENSE_CLAIM},
 expense_payment:{read:'people_payroll_rd_attachment_source_expense_payment',lock:PP_LOCK_ATTACHMENT_SOURCE_EXPENSE_PAYMENT,guard:PP_GUARD_ATTACHMENT_SOURCE_EXPENSE_PAYMENT},
};
type Target=keyof typeof attachmentSourceKinds;
export type PayrollAttachmentPurchase={companyId:string;capability:"people.payroll"|"people.expenses";purpose:CapabilityPurpose;actor:WorkContext;targetType:Target;targetId:string;sourceImage:string;authorityImage?:string};
const capability=(targetType:Target)=>targetType==="expense_claim"||targetType==="expense_payment"?"people.expenses":"people.payroll";
function target(value:string):value is Target{return Object.hasOwn(attachmentSourceKinds,value);}
export async function payrollAttachmentPurchaseScope(database:SqlDatabase,actor:WorkContext,targetType:string,targetId:string,purpose:CapabilityPurpose="settle-existing"):Promise<PayrollAttachmentPurchase|null>{
 if(!target(targetType)||await peoplePackageEnforcementMode()==="disabled")return null;
 const image=await nativePeoplePayrollReadAll<{image:string}>(attachmentSourceKinds[targetType].read,[targetId,actor.companyId],database).then(result=>result.results[0]?.image??null);
 if(!image)throw new ApiError(409,"PAYROLL_ATTACHMENT_SOURCE_CHANGED","The actual Payroll file owner changed. Refresh its retained source.");
 return {companyId:actor.companyId,capability:capability(targetType),purpose,actor,targetType,targetId,sourceImage:image,...(capability(targetType)==="people.expenses"?{authorityImage:await expenseCurrentAuthorityImage(database,actor)}:{})};
}
export async function authorizePayrollAttachmentPurchase(database:SqlDatabase,actor:WorkContext,targetType:string,operation:AttachmentOperation){
 if(!target(targetType))return;
 const mode=await peoplePackageEnforcementMode();if(mode==="disabled")return;
 await checkPurchasedCapability(database,mode,{companyId:actor.companyId,capability:capability(targetType),purpose:operation==="read"?"history":"settle-existing"});
 if(capability(targetType)==="people.expenses")await requireExpensePurchasedHistory(database,actor);else await requirePayrollCurrentAuthority(database,actor,`payroll-file-read:${crypto.randomUUID()}`);
}
/** Original Files transaction and guards remain authoritative. Private source
 * witnesses never become client purchase controls or a role/Company grant. */
export async function payrollAttachmentCommandBoundary(database:SqlDatabase,scopes:readonly PayrollAttachmentPurchase[]){
 const mode=await peoplePackageEnforcementMode();if(!scopes.length||mode==="disabled")return undefined;
 const unique=[...new Map(scopes.map(scope=>[`${scope.companyId}:${scope.capability}:${scope.purpose}`,scope])).values()].sort((a,b)=>a.companyId.localeCompare(b.companyId)||a.purpose.localeCompare(b.purpose));
 const boundaries=await Promise.all(unique.map(async scope=>{const key=`payroll-file-purchase:${crypto.randomUUID()}`;return {key,boundary:(await primePurchaseBoundary(database,mode,key,scope))!};}));
 const actors=[...new Map(scopes.map(scope=>[scope.actor.assignmentId,scope.actor])).values()];
 const guards=(phase:string)=>[
  ...actors.flatMap(actor=>{const key=`payroll-file-${phase}:${crypto.randomUUID()}`;return [nativePpLock(PP_LOCK_ASSIGNMENT_SHARE,[actor.assignmentId,actor.companyId]).withContext({db:database}),...workContextGuards(database,actor,key),...iamMutationGuards(database,actor,key),nativePpGuard("pp_guard_payroll_file_assignment",key,"payroll-file-assignment",[actor.assignmentId,actor.companyId,actor.userId,actor.role,actor.branchId,actor.branchId]),clearWorkflowCommandAssertions(database, key)];}),
  ...scopes.flatMap(scope=>{const key=`payroll-file-source-${phase}:${crypto.randomUUID()}`,kinds=attachmentSourceKinds[scope.targetType];return [nativePpLock(kinds.lock,[scope.targetId,scope.companyId]).withContext({companyId:scope.companyId,db:database}),nativePpGuard(kinds.guard,key,"payroll-file-owner",[scope.targetId,scope.companyId,scope.sourceImage]),clearWorkflowCommandAssertions(database, key)];}),
 ];
 return {before:[...boundaries.flatMap(item=>item.boundary.before),...guards("before")],after:[...financeDeferredEffectStatements(database),...guards("after"),...boundaries.flatMap(item=>item.boundary.after),...boundaries.map(item=>clearWorkflowCommandAssertions(database, item.key))],observe:mode==="shadow"?observePurchaseResults:undefined};
}
/** The actual Files unit invokes this after ALL metadata/audit/cleanup writes
 * and its deferred flush. No assertion, cleanup or receipt is written here. */
export async function assertExpenseAttachmentPurchases(database:SqlDatabase,scopes:readonly PayrollAttachmentPurchase[]){
 const mode=await peoplePackageEnforcementMode();if(mode==='disabled')return;
 for(const scope of scopes){if(scope.capability!=='people.expenses')continue;
  await checkPurchasedCapability(database,mode,scope);await requireExpensePurchasedHistory(database,scope.actor);
  if(!scope.authorityImage||await expenseCurrentAuthorityImage(database,scope.actor)!==scope.authorityImage)throw new ApiError(403,"EXPENSE_ACCESS_CHANGED","The original Expense evidence authority changed before commit.");
  if(await nativePeoplePayrollReadAll<{image:string}>(attachmentSourceKinds[scope.targetType].read,[scope.targetId,scope.companyId],database).then(result=>result.results[0]?.image??null)!==scope.sourceImage)throw new ApiError(409,'EXPENSE_ATTACHMENT_SOURCE_CHANGED','The actual Expense evidence owner changed before commit.');
 }
}
