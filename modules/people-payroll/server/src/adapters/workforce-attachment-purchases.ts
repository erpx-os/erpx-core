import "server-only";
import {nativePpLock,nativePpGuard} from '@erpx/people-payroll-server/adapters/native-people-payroll-command';
import {PP_LOCK_WORKFORCE_EMPLOYEES_SHARE} from './pp-lock-tail-r68-native';
import {randomUUID} from "node:crypto";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {AttachmentOperation,AttachmentPolicy} from "@erpx/files-server/public/attachments/types";
import type {CapabilityPurpose} from "@erpx/commercial-server/public/rules/packages";
import {companyPurchaseReadLocks, checkPurchasedCapability, primePurchaseBoundary, observePurchaseResults} from "@erpx/commercial-server/public/purchase-boundary-client";
import {peoplePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import {workContextGuards} from '@erpx/workflow-server/public/command-guards';
import {iamMutationGuards} from "@erpx/identity-access-server/public/iam-store";
import {financeDeferredEffectStatements} from "@erpx/finance-server/public/finance-transactions";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {requirePeopleCurrentAuthority} from "@erpx/people-payroll-server/adapters/people-purchases";
import {workforceSourceReadLocks} from "@erpx/people-payroll-server/adapters/workforce-purchases";
import {clearWorkflowCommandAssertions} from "@erpx/workflow-server/public/command-assertion-effects";
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
const tables={leave_request:"leave_requests",overtime_request:"overtime_requests",time_entry:"hr_time_entries"} as const;
type Target=keyof typeof tables;
export type WorkforceAttachmentPurchase={companyId:string;capability:"people.workforce";purpose:CapabilityPurpose;actor:WorkContext;targetType:Target;targetId:string;sourceImage:string};
const target=(type:string):type is Target=>Object.hasOwn(tables,type);
const readKinds={leave_request:'people_payroll_rd_workforce_attachment_leave',overtime_request:'people_payroll_rd_workforce_attachment_overtime',time_entry:'people_payroll_rd_workforce_attachment_time'} as const;
const guardKinds={leave_request:'pp_guard_workforce_attachment_leave',overtime_request:'pp_guard_workforce_attachment_overtime',time_entry:'pp_guard_workforce_attachment_time'} as const;
function purposeFor(state:string):CapabilityPurpose{return ['draft','rejected'].includes(state)?'new-work':'settle-existing';}
export async function workforceAttachmentPurchaseScope(database:SqlDatabase,actor:WorkContext,policy:Pick<AttachmentPolicy,'targetType'|'purposeKey'>,targetId:string):Promise<WorkforceAttachmentPurchase|null>{
 if(!target(policy.targetType)||await peoplePackageEnforcementMode()==='disabled')return null;
 const row=(await nativePeoplePayrollReadAll<{image:string;state:string}>(readKinds[policy.targetType],[targetId,actor.companyId],database)).results[0];
 if(!row)throw new ApiError(404,'WORKFORCE_ATTACHMENT_SOURCE_CHANGED','The original Workforce evidence source is unavailable in this Company.');
 return {companyId:actor.companyId,capability:'people.workforce',purpose:purposeFor(row.state),actor,targetType:policy.targetType,targetId,sourceImage:row.image};
}
export async function authorizeWorkforceAttachmentPurchase(database:SqlDatabase,actor:WorkContext,policy:AttachmentPolicy,targetId:string,operation:AttachmentOperation){
 const scope=await workforceAttachmentPurchaseScope(database,actor,policy,targetId);if(!scope)return;
 await requirePeopleCurrentAuthority(database,actor,`workforce-file-read:${randomUUID()}`);
 await checkPurchasedCapability(database,await peoplePackageEnforcementMode(),{...scope,purpose:operation==='read'?'history':scope.purpose});
}
/** Called only at the named Files atomic entry. Writer leases precede the
 * first advisory lock read; two Companies never upgrade competing SHARE leases. */
export async function workforceAttachmentSourceReadLocks(database:SqlDatabase,scopes:readonly WorkforceAttachmentPurchase[]){
 if(!scopes.length||await peoplePackageEnforcementMode()==='disabled')return [];
 const locks=[...new Set(scopes.map(scope=>scope.companyId))].sort().map(companyId=>companyPurchaseReadLocks(database,companyId));
 return [...locks.map(items=>items[0]),...workforceSourceReadLocks(database),nativePpLock(PP_LOCK_WORKFORCE_EMPLOYEES_SHARE,[]).withContext({db:database}),...locks.flatMap(items=>items.slice(1))];
}
export async function workforceAttachmentCommandBoundary(database:SqlDatabase,scopes:readonly WorkforceAttachmentPurchase[]){
 const mode=await peoplePackageEnforcementMode();if(!scopes.length||mode==='disabled')return undefined;
 const unique=[...new Map(scopes.map(scope=>[`${scope.companyId}:${scope.targetType}:${scope.targetId}:${scope.purpose}`,scope])).values()],boundaries=await Promise.all(unique.map(async scope=>{const key=`workforce-file-purchase:${randomUUID()}`;return {key,boundary:(await primePurchaseBoundary(database,mode,key,scope))!};}));
 const guards=(phase:string)=>unique.flatMap(scope=>{const actor=scope.actor,key=`workforce-file-${phase}:${randomUUID()}`;return [...workContextGuards(database,actor,key),...iamMutationGuards(database,actor,key),nativePpGuard('pp_guard_workforce_assignment',key,'workforce-file-authority',[actor.assignmentId,actor.userId,actor.role,actor.companyId]),nativePpGuard(guardKinds[scope.targetType],key,'workforce-file-source',[scope.targetId,scope.companyId,scope.sourceImage,actor.branchId,actor.branchId,actor.departmentId,actor.departmentId]),clearWorkflowCommandAssertions(database, key)];});
 return {before:[...boundaries.flatMap(item=>item.boundary.before),...guards('before')],after:[...financeDeferredEffectStatements(database),...guards('after'),...boundaries.flatMap(item=>item.boundary.after),...boundaries.map(item=>clearWorkflowCommandAssertions(database, item.key))],observe:mode==='shadow'?observePurchaseResults:undefined};
}
export function workforceAttachmentFailure(error:unknown){let cause=error;for(let depth=0;depth<5&&cause&&typeof cause==='object';depth++){const value=cause as {code?:string;detail?:string;cause?:unknown};if(value.code==='23514'&&value.detail?.includes('workforce-file-')){const failure=new ApiError(409,'WORKFORCE_ATTACHMENT_CHANGED','The original Workforce evidence source or selected role changed. Refresh before retrying.');failure.cause=cause;return failure;}cause=value.cause;}return null;}
