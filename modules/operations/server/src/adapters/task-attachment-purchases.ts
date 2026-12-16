import 'server-only';
import {randomUUID} from 'node:crypto';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {currentAssignmentReadScope} from '@erpx/identity-access-server/public/record-source-authority';
import {lockQueuedCommandAuthority} from '@erpx/identity-access-server/public/queued-command-authority';
import {iamMutationGuards} from '@erpx/identity-access-server/public/iam-store';
import {workContextGuards} from '@erpx/workflow-server/public/command-guards';
import {workTaskApprovalSourceLocks} from '@erpx/workflow-server/public/work-package-obligation-sources';
import {workTaskSocialSourceLocks,workTaskSocialAudienceSourceLocks} from '@erpx/collaboration-server/public/work-task-purchase-source';
import {workTaskSocialReadPolicy} from '@erpx/collaboration-server/public/work-task-read-policy';
import {projectSocialSourceReadLocks} from '@erpx/projects-server/public/social-purchase-sources';
import {socialPmsSourceReadLocks} from '@erpx/pms-server/public/social-source-facts';
import {lockScheduledFeatureSources} from '@erpx/pms-server/public/scheduled-feature-source-locks';
import {companyPurchaseReadLocks, checkPurchasedCapability, primePurchaseBoundary, observePurchaseResults} from '@erpx/commercial-server/public/purchase-boundary-client';
import {appsPackageEnforcementMode, pmsPackageEnforcementMode, projectsPackageEnforcementMode} from '@erpx/commercial-server/adapters/development-package-enforcement';
import type {CapabilityPurpose} from '@erpx/commercial-server/public/rules/packages';
import {financeDeferredEffectStatements} from '@erpx/finance-server/public/finance-transactions';
import {isTransactionalSqlDatabase,type SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import type {AttachmentOperation} from '@erpx/files-server/public/attachments/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {staffGuard} from '@erpx/operations-server/adapters/staff-policy';
import {clearWorkflowCommandAssertions} from "@erpx/workflow-server/public/command-assertion-effects";
import {
  nativeOperationsGuard,
  nativeOperationsReadFirst,
  nativeOperationsFragmentGuard,
} from './native-operations-read';
import {nativeOperationsLock,OPERATIONS_LOCK_TASK_ATTACHMENT_SOURCES} from './native-operations-plan';

export type WorkTaskAttachmentPurchase={companyId:string;targetId:string;actor:WorkContext;purpose:CapabilityPurpose;capabilities:string[];witness:string;ownedAction:boolean;writer:'creator'|'assignee'|'delegate'};
/** The purchase witness is owner-planned: the two byte variants (ordinary and
 *  owned-action reduction) live in the native read registry and execute on the
 *  caller's open unit with the unchanged `[id, company_id]` bind. */
type WitnessSource={id:string;company_id:string;branch_id:string|null;department_id:string|null;project_id:string|null;state:string;creator_user_id:string;assignee_user_id:string;template_id:string|null;work_social:boolean;witness:string};
const witness=(database:SqlDatabase,ownedAction:boolean,id:string,companyId:string)=>nativeOperationsReadFirst<WitnessSource>(
  ownedAction?'operations_rd_task_attachment_purchase_witness_owned':'operations_rd_task_attachment_purchase_witness',
  [id,companyId],
  database,
);
const fileUnits=new WeakSet<SqlDatabase>();
/** Exact native dispatch for the work-task-file-source guard (24 census
 * statements: owned-action x writer x current-scope args 16/20/22/26).
 * Production rendering is byte-identical (no scheduled-feature fragment
 * in this tree), so every shape is owner-planned; binds/order unchanged. */
const TASK_ATTACHMENT_FILE_SOURCE_KINDS=new Map<string,string>([
 ['false:creator:16','operations_rd_task_attachment_file_source_creator_base'],
 ['false:creator:20','operations_rd_task_attachment_file_source_creator_hr'],
 ['false:creator:22','operations_rd_task_attachment_file_source_creator_authority'],
 ['false:creator:26','operations_rd_task_attachment_file_source_creator_authority_hr'],
 ['false:assignee:16','operations_rd_task_attachment_file_source_assignee_base'],
 ['false:assignee:20','operations_rd_task_attachment_file_source_assignee_hr'],
 ['false:assignee:22','operations_rd_task_attachment_file_source_assignee_authority'],
 ['false:assignee:26','operations_rd_task_attachment_file_source_assignee_authority_hr'],
 ['false:delegate:16','operations_rd_task_attachment_file_source_delegate_base'],
 ['false:delegate:20','operations_rd_task_attachment_file_source_delegate_hr'],
 ['false:delegate:22','operations_rd_task_attachment_file_source_delegate_authority'],
 ['false:delegate:26','operations_rd_task_attachment_file_source_delegate_authority_hr'],
 ['true:creator:16','operations_rd_task_attachment_file_source_owned_creator_base'],
 ['true:creator:20','operations_rd_task_attachment_file_source_owned_creator_hr'],
 ['true:creator:22','operations_rd_task_attachment_file_source_owned_creator_authority'],
 ['true:creator:26','operations_rd_task_attachment_file_source_owned_creator_authority_hr'],
 ['true:assignee:16','operations_rd_task_attachment_file_source_owned_assignee_base'],
 ['true:assignee:20','operations_rd_task_attachment_file_source_owned_assignee_hr'],
 ['true:assignee:22','operations_rd_task_attachment_file_source_owned_assignee_authority'],
 ['true:assignee:26','operations_rd_task_attachment_file_source_owned_assignee_authority_hr'],
 ['true:delegate:16','operations_rd_task_attachment_file_source_owned_delegate_base'],
 ['true:delegate:20','operations_rd_task_attachment_file_source_owned_delegate_hr'],
 ['true:delegate:22','operations_rd_task_attachment_file_source_owned_delegate_authority'],
 ['true:delegate:26','operations_rd_task_attachment_file_source_owned_delegate_authority_hr'],
]);
/** Exact native dispatch for the work-task-file-social-source guard
 *  (15 auth-present census shapes: shared TRUE + 7 enforced-flag classes
 *  x auth/auth-HR at binds 31/35). Only selected web actors carrying
 *  authority, outside production and free of scheduled-feature,
 *  engineering and handover-unit markers, are eligible — the
 *  `operational_handover` marker separates the handover HR shape (binds
 *  31) from the flat auth shape. Every other shape (base/HR,
 *  unselected, handover, production/engineering) splices its
 *  already-rendered social predicate at the fragment marker under the
 *  empty/semicolon/placeholder guards, byte-identical by construction.
 *  Binds/order unchanged. */
const TASK_ATTACHMENT_SOCIAL_SOURCE_KINDS=new Map<string,string>([
 ['wnot_p0_m1:auth','operations_rd_task_attachment_social_source_wnot_p0_m1_auth'],
 ['wnot_p1_m0:auth','operations_rd_task_attachment_social_source_wnot_p1_m0_auth'],
 ['wnot_p1_m1:auth','operations_rd_task_attachment_social_source_wnot_p1_m1_auth'],
 ['wenf_p0_m0:auth','operations_rd_task_attachment_social_source_wenf_p0_m0_auth'],
 ['wenf_p0_m1:auth','operations_rd_task_attachment_social_source_wenf_p0_m1_auth'],
 ['wenf_p1_m0:auth','operations_rd_task_attachment_social_source_wenf_p1_m0_auth'],
 ['wenf_p1_m1:auth','operations_rd_task_attachment_social_source_wenf_p1_m1_auth'],
 ['wnot_p0_m1:auth_hr','operations_rd_task_attachment_social_source_wnot_p0_m1_auth_hr'],
 ['wnot_p1_m0:auth_hr','operations_rd_task_attachment_social_source_wnot_p1_m0_auth_hr'],
 ['wnot_p1_m1:auth_hr','operations_rd_task_attachment_social_source_wnot_p1_m1_auth_hr'],
 ['wenf_p0_m0:auth_hr','operations_rd_task_attachment_social_source_wenf_p0_m0_auth_hr'],
 ['wenf_p0_m1:auth_hr','operations_rd_task_attachment_social_source_wenf_p0_m1_auth_hr'],
 ['wenf_p1_m0:auth_hr','operations_rd_task_attachment_social_source_wenf_p1_m0_auth_hr'],
 ['wenf_p1_m1:auth_hr','operations_rd_task_attachment_social_source_wenf_p1_m1_auth_hr'],
]);
const selectedWebActor=(a:WorkContext)=>typeof a.assignmentId==='string'&&a.assignmentId.length>0&&typeof a.role==='string'&&'branchId' in a&&'departmentId' in a;
function socialSourceFlatKind(actor:WorkContext,s:{where:string;args:readonly unknown[]},wEnf:boolean,pEnf:boolean,mEnf:boolean){
 if(process.env.NODE_ENV==='production'||!selectedWebActor(actor)||!actor.authority)return '';
 if(s.where.includes('company_feature_rollouts')||s.where.includes('engineering_subject')||s.where.includes('operational_handover'))return '';
 const hr=s.args.length===35;if(s.args.length!==31&&!hr)return '';
 const key=wEnf?(pEnf?(mEnf?'wenf_p1_m1':'wenf_p1_m0'):(mEnf?'wenf_p0_m1':'wenf_p0_m0')):(pEnf?(mEnf?'wnot_p1_m1':'wnot_p1_m0'):(mEnf?'wnot_p0_m1':''));
 return key?TASK_ATTACHMENT_SOCIAL_SOURCE_KINDS.get(`${key}:${hr?'auth_hr':'auth'}`)??'':'';
}
function socialSourceGuard(database:SqlDatabase,key:string,actor:WorkContext,s:{where:string;args:readonly unknown[]},wEnf:boolean,pEnf:boolean,mEnf:boolean){
 if(s.where==='TRUE'&&s.args.length===0)return nativeOperationsGuard(database,key,'work-task-file-social-source','operations_rd_task_attachment_social_source_true',[]);
 const flat=socialSourceFlatKind(actor,s,wEnf,pEnf,mEnf);
 if(flat)return nativeOperationsGuard(database,key,'work-task-file-social-source',flat,s.args);
 if(!s.where||s.where.includes(';')||(s.where.match(/\?/g)??[]).length!==s.args.length)throw new ApiError(503,'OPERATIONS_NATIVE_PLAN_UNAVAILABLE','The native Operations plan is unavailable.');
 return nativeOperationsFragmentGuard(database,key,'work-task-file-social-source','operations_rd_task_attachment_social_source_frag',s.args,s.where);
}
export async function workTaskAttachmentPurchaseScope(database:SqlDatabase,actor:WorkContext,type:string,id:string,operation?:AttachmentOperation):Promise<WorkTaskAttachmentPurchase|null>{
 const mode=await appsPackageEnforcementMode();if(type!=='staff_task'||mode==='disabled')return null;
 const ownedAction=false,row=await witness(database,ownedAction,id,actor.companyId);
 if(!row)throw new ApiError(404,'ATTACHMENT_TARGET_NOT_FOUND','The original task evidence owner is unavailable.');
 // The existing Project owner separately licenses its actual foundation.
 if(row.project_id)return null;
 if(mode==='enforced'&&operation!=='read'&&!isTransactionalSqlDatabase(database)&&!fileUnits.has(database)&&!ownedAction)throw new ApiError(503,'WORK_TASK_FILE_TRANSACTION_REQUIRED','Task evidence requires its complete owned Files or task transaction.');
 const creator=row.state==='draft',assignee=await nativeOperationsReadFirst<{assigned:boolean}>('operations_rd_task_attachment_assignee',[row.assignee_user_id,actor.userId,actor.companyId],database),assigned=!!assignee?.assigned;
 return {companyId:actor.companyId,targetId:id,actor,purpose:creator?'new-work':'settle-existing',capabilities:['work.actions',...(row.template_id?['work.advanced-routines']:[]),...(row.work_social?['work.social']:[])],witness:row.witness,ownedAction,writer:creator?'creator':assigned?'assignee':'delegate'};
}
export async function authorizeWorkTaskAttachmentPurchase(database:SqlDatabase,actor:WorkContext,type:string,id:string,operation:AttachmentOperation){
 const scope=await workTaskAttachmentPurchaseScope(database,actor,type,id,operation);if(!scope)return;
 for(const capability of scope.capabilities)await checkPurchasedCapability(database,await appsPackageEnforcementMode(),{companyId:scope.companyId,capability,purpose:operation==='read'?'history':scope.purpose});
}
/** A file command leases its actual native task, routine/social source and
 * current original IAM/HR before its first transactional SELECT. */
export async function workTaskAttachmentSourceReadLocks(database:SqlDatabase,scopes:readonly WorkTaskAttachmentPurchase[]){
 if(!scopes.length||await appsPackageEnforcementMode()==='disabled')return [];
 const locks=[...new Set(scopes.map(scope=>scope.companyId))].sort().map(company=>companyPurchaseReadLocks(database,company));
 await database.batch([...locks.map(items=>items[0]),nativeOperationsLock(OPERATIONS_LOCK_TASK_ATTACHMENT_SOURCES,database),await workTaskApprovalSourceLocks(database),await workTaskSocialSourceLocks(database),await workTaskSocialAudienceSourceLocks(database),await projectSocialSourceReadLocks(database),socialPmsSourceReadLocks(database)]);
 await lockQueuedCommandAuthority(database);await lockScheduledFeatureSources(database);fileUnits.add(database);
 return locks.flatMap(items=>items.slice(1));
}
export async function workTaskAttachmentCommandBoundary(database:SqlDatabase,scopes:readonly WorkTaskAttachmentPurchase[]){
 const mode=await appsPackageEnforcementMode();if(!scopes.length||mode==='disabled')return;
 const unique=[...new Map(scopes.map(scope=>[`${scope.companyId}:${scope.targetId}:${scope.purpose}:${scope.actor.userId}`,scope])).values()],boundaries=await Promise.all(unique.flatMap(scope=>scope.capabilities.map(async capability=>{const key=`work-task-file-purchase:${randomUUID()}`;return {key,boundary:(await primePurchaseBoundary(database,mode,key,{companyId:scope.companyId,capability,purpose:scope.purpose}))!};})));
 const social=await Promise.all(unique.map(scope=>workTaskSocialReadPolicy(database,scope.actor,scope.targetId)));
 const [projectMode,pmsMode]=await Promise.all([projectsPackageEnforcementMode(),pmsPackageEnforcementMode()]);
 /** The social-source guard dispatches its 15 auth-present census shapes
  * to fixed native texts; production/engineering/handover and
  * authority-absent/unselected shapes are gated to the fragment kind
  * (see socialSourceGuard). Binds/order unchanged. */
 const guards=async (phase:string)=>(await Promise.all(unique.map(async (scope,index)=>{
  const actor=scope.actor,key=`work-task-file-${phase}:${randomUUID()}`,current=await currentAssignmentReadScope(actor,'workforce_actor_scope');
  const fileSourceKind=TASK_ATTACHMENT_FILE_SOURCE_KINDS.get(`${scope.ownedAction}:${scope.writer}:${current.args.length}`);
  if(!fileSourceKind)throw new ApiError(503,'OPERATIONS_NATIVE_PLAN_UNAVAILABLE','The native Operations plan is unavailable.');
  return [...workContextGuards(database,actor,key),...iamMutationGuards(database,actor,key),staffGuard(database,key,actor.companyId,actor.userId,'work-task-file-staff'),nativeOperationsGuard(database,key,'work-task-file-source',fileSourceKind,[actor.userId,actor.assignmentId,scope.targetId,scope.companyId,scope.witness,actor.companyId,actor.branchId,actor.departmentId,...current.args]),socialSourceGuard(database,key,actor,social[index],mode==='enforced',projectMode==='enforced',pmsMode==='enforced'),clearWorkflowCommandAssertions(database, key)];
 }))).flat();
 return {before:[...boundaries.flatMap(item=>item.boundary.before),...(await guards('before'))],after:[...financeDeferredEffectStatements(database),...(await guards('after')),...boundaries.flatMap(item=>item.boundary.after),...boundaries.map(item=>clearWorkflowCommandAssertions(database, item.key))],observe:mode==='shadow'?observePurchaseResults:undefined};
}
export function workTaskAttachmentFailure(error:unknown){let cause=error;for(let depth=0;depth<5&&cause&&typeof cause==='object';depth++){const item=cause as {code?:string;detail?:string;cause?:unknown};if(item.code==='23514'&&(item.detail?.includes('work-task-file-before:')||item.detail?.includes('work-task-file-after:')))return new ApiError(409,'WORK_TASK_ATTACHMENT_CHANGED','The original task evidence, current assignment or purchased source changed.');cause=item.cause;}return null;}
