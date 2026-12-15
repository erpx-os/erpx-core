import {performanceSourceReadLocks} from '@erpx/people-payroll-server/adapters/performance-purchases';
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
import {nativePpLock,nativePpGuard} from '@erpx/people-payroll-server/adapters/native-people-payroll-command';
import {PP_LOCK_PEOPLE_FILE_SOURCES} from './pp-lock-tail-r68-native';
import {PP_GUARD_BASE_ATTACHMENT_ASSESSMENT_SCOPED,PP_GUARD_BASE_ATTACHMENT_ASSESSMENT_UNSCOPED,PP_GUARD_BASE_ATTACHMENT_PERSON_SCOPED,PP_GUARD_BASE_ATTACHMENT_PERSON_UNSCOPED,PP_GUARD_BASE_ATTACHMENT_LIFECYCLE_SCOPED,PP_GUARD_BASE_ATTACHMENT_LIFECYCLE_UNSCOPED,PP_GUARD_BASE_ATTACHMENT_CLEARANCE_SCOPED,PP_GUARD_BASE_ATTACHMENT_CLEARANCE_UNSCOPED} from './pp-read-tail-r69-native';
import {companyPurchaseReadLocks} from '@erpx/commercial-server/public/purchase-boundary-client';
import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {AttachmentOperation,AttachmentPolicy} from "@erpx/files-server/public/attachments/types";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import {clearancePermissions,type ClearanceKind} from "@erpx/people-payroll-ui/lib/retirement";
import {assignmentReadSql} from "@erpx/identity-access-server/public/record-source-authority";
import {workContextGuards} from '@erpx/workflow-server/public/command-guards';
import {iamMutationGuards} from "@erpx/identity-access-server/public/iam-store";
import {checkPurchasedCapability, primePurchaseBoundary, observePurchaseResults} from "@erpx/commercial-server/public/purchase-boundary-client";
import {peoplePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import {financeDeferredEffectStatements} from "@erpx/finance-server/public/finance-transactions";
import {requirePeopleCurrentAuthority} from "@erpx/people-payroll-server/adapters/people-purchases";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {clearWorkflowCommandAssertions} from "@erpx/workflow-server/public/command-assertion-effects";
const capabilities={hr_person:"people.directory",people_lifecycle_case:"people.lifecycle",people_clearance_task:"people.lifecycle",hr_evaluation_assessment:"people.performance"} as const;
type Target=keyof typeof capabilities;
export type PeopleAttachmentPurchase={companyId:string;capability:string;purpose:"settle-existing";actor:WorkContext;targetType:Target;targetId:string;sourceImage:string;permission?:string};
const sourceReads:Record<Target,string>={hr_evaluation_assessment:'people_payroll_rd_base_attachment_source_assessment',hr_person:'people_payroll_rd_base_attachment_source_person',people_lifecycle_case:'people_payroll_rd_base_attachment_source_lifecycle',people_clearance_task:'people_payroll_rd_base_attachment_source_clearance'};
const guardKinds:Record<Target,{scoped:string;unscoped:string}>={hr_evaluation_assessment:{scoped:PP_GUARD_BASE_ATTACHMENT_ASSESSMENT_SCOPED,unscoped:PP_GUARD_BASE_ATTACHMENT_ASSESSMENT_UNSCOPED},hr_person:{scoped:PP_GUARD_BASE_ATTACHMENT_PERSON_SCOPED,unscoped:PP_GUARD_BASE_ATTACHMENT_PERSON_UNSCOPED},people_lifecycle_case:{scoped:PP_GUARD_BASE_ATTACHMENT_LIFECYCLE_SCOPED,unscoped:PP_GUARD_BASE_ATTACHMENT_LIFECYCLE_UNSCOPED},people_clearance_task:{scoped:PP_GUARD_BASE_ATTACHMENT_CLEARANCE_SCOPED,unscoped:PP_GUARD_BASE_ATTACHMENT_CLEARANCE_UNSCOPED}};
function target(value:string):value is Target{return Object.hasOwn(capabilities,value);}
export async function peopleAttachmentPurchaseScope(database:SqlDatabase,actor:WorkContext,policy:Pick<AttachmentPolicy,"targetType"|"purposeKey">,targetId:string):Promise<PeopleAttachmentPurchase|null>{
 if(!target(policy.targetType)||await peoplePackageEnforcementMode()==="disabled")return null;
 const row=await nativePeoplePayrollReadAll<{image:string}>(sourceReads[policy.targetType],[targetId,actor.companyId],database).then(result=>result.results.length?result.results[0]:null);if(!row)throw new ApiError(404,"PEOPLE_ATTACHMENT_SOURCE_CHANGED","The actual People file source is no longer available.");
 let permission:string|undefined=policy.targetType==="hr_person"&&!hasPermission(actor,"people.documents.manage")?undefined:"people.documents.manage";
 if(policy.targetType==="people_clearance_task"){const task=await nativePeoplePayrollReadAll<{clearance_type:ClearanceKind}>('people_payroll_rd_base_attachment_clearance_type',[targetId,actor.companyId],database).then(result=>result.results.length?result.results[0]:null);permission=task?clearancePermissions[task.clearance_type]??undefined:undefined;}
 return {companyId:actor.companyId,capability:capabilities[policy.targetType],purpose:"settle-existing",actor,targetType:policy.targetType,targetId,sourceImage:row.image,permission};
}
export async function authorizePeopleAttachmentPurchase(database:SqlDatabase,actor:WorkContext,type:string,operation:AttachmentOperation){
 if(!target(type))return;const mode=await peoplePackageEnforcementMode();await checkPurchasedCapability(database,mode,{companyId:actor.companyId,capability:capabilities[type],purpose:operation==="read"?"history":"settle-existing"});if(mode!=="disabled")await requirePeopleCurrentAuthority(database,actor,`people-file-read:${crypto.randomUUID()}`);
}
/** The original sensitive policy is unchanged. Its actual owner row and
 * selected permission are fenced again after all Files/deferred effects. */
export async function peopleAttachmentCommandBoundary(database:SqlDatabase,scopes:readonly PeopleAttachmentPurchase[]){
 const mode=await peoplePackageEnforcementMode();if(!scopes.length||mode==="disabled")return;
 const boundaries=await Promise.all([...new Map(scopes.map(s=>[`${s.companyId}:${s.capability}`,s])).values()].map(async s=>{const key=`people-file-purchase:${crypto.randomUUID()}`;return {key,boundary:(await primePurchaseBoundary(database,mode,key,s))!};}));
 const guards=(phase:string)=>scopes.flatMap(scope=>{const key=`people-file-${phase}:${crypto.randomUUID()}`,actor=scope.actor,kind=guardKinds[scope.targetType],values=scope.permission?[scope.targetId,scope.companyId,scope.sourceImage,actor.assignmentId,actor.userId,actor.role,scope.permission,actor.branchId,actor.branchId,actor.departmentId,actor.departmentId]:[scope.targetId,scope.companyId,scope.sourceImage,actor.assignmentId,actor.userId,actor.role,actor.branchId,actor.branchId,actor.departmentId,actor.departmentId];
 return [...workContextGuards(database,actor,key),...iamMutationGuards(database,actor,key),nativePpGuard(scope.permission?kind.scoped:kind.unscoped,key,"people-file-source",values),clearWorkflowCommandAssertions(database, key)];});
 return {before:[...boundaries.flatMap(s=>s.boundary.before),...guards("before")],after:[...financeDeferredEffectStatements(database),...guards("after"),...boundaries.flatMap(s=>s.boundary.after),...boundaries.map(s=>clearWorkflowCommandAssertions(database, s.key))],observe:mode==="shadow"?observePurchaseResults:undefined};
}

/** Exact existing base/Performance File scopes enter before the Files atomic
 * unit's first data snapshot. No authority derives from a caller label. */
export async function peopleAttachmentSourceReadLocks(database:SqlDatabase,scopes:readonly PeopleAttachmentPurchase[]){if(!scopes.length||await peoplePackageEnforcementMode()==='disabled')return [];const locks=[...new Set(scopes.map(scope=>scope.companyId))].sort().map(company=>companyPurchaseReadLocks(database,company));return [...locks.map(lock=>lock[0]),...(scopes.some(scope=>scope.targetType==='hr_evaluation_assessment')?performanceSourceReadLocks(database):[]),nativePpLock(PP_LOCK_PEOPLE_FILE_SOURCES,[]).withContext({db:database})];}
