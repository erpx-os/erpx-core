import {executeWithNativeEffects} from '@erpx/workflow-server/public/native-workflow-evidence';
import 'server-only';
import {nativeWorkforceActorScopeFeatureExists,nativeWorkforceActorScopeGuard,operationsActorScopeInputExists} from './workforce-actor-scope-source';
import {randomUUID} from 'node:crypto';
import {nativeOperationsReadFirst,nativeOperationsFragmentReadSql} from './native-operations-read';
import {executeNativeAll} from '@erpx/platform-runtime-server/public/native-plan';
import {engineeringVerificationContext} from '@erpx/platform-administration-server/public/engineering-verification';
import type {StaffActor} from '@erpx/operations-server/public/staff-policy';
import {staffGuard} from '@erpx/operations-server/adapters/staff-policy';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {currentAssignmentReadScope} from '@erpx/identity-access-server/public/record-source-authority';
import { scheduledFeaturePredicate } from "@erpx/pms-server/public/feature-availability";
import {workTaskSocialReadPolicy,workTaskSocialReadScope} from '@erpx/collaboration-server/public/work-task-read-policy';
import {workTaskSocialPurchaseSource} from '@erpx/collaboration-server/public/work-task-purchase-source';
import {readPurchasedAccesses} from '@erpx/commercial-server/public/purchase-boundary-client';
import {appsPackageEnforcementMode, projectsPackageEnforcementMode} from '@erpx/commercial-server/public/development-package-enforcement';
import type {TaskWorkState} from '@erpx/operations-server/domain/staff-tasks';
import {clearWorkflowCommandAssertions} from "@erpx/workflow-server/public/command-assertion-effects";
import {iamMutationGuards} from '@erpx/identity-access-server/public/iam-store';
import {workContextGuards} from '@erpx/workflow-server/public/command-guards';
type TaskSource={id:string;company_id:string;branch_id:string|null;department_id:string|null;creator_user_id:string;assignee_user_id:string;project_id:string|null;template_id:string|null;schedule_id:string|null;state:string;version:number};
const source=(database:SqlDatabase,actor:StaffActor,id:string)=>nativeOperationsReadFirst<TaskSource>('operations_rd_work_task_source',[id,actor.companyId],database);
async function authority(actor:StaffActor){const scope=await currentAssignmentReadScope(actor,'workforce_actor_scope');return {sql:operationsActorScopeInputExists(`${scope.where} AND ${await scheduledFeaturePredicate('workforce_actor_scope.company_id','operations')}`),args:[actor.companyId,actor.branchId,actor.departmentId,...scope.args]};}
async function current(database:SqlDatabase,actor:StaffActor,key:string,write=false){if(!await nativeWorkforceActorScopeFeatureExists(database,actor))throw new ApiError(403,'WORK_TASK_AUTHORITY_CHANGED','Choose the current original task account and Company role.');if(write)await executeWithNativeEffects(database, [await nativeWorkforceActorScopeGuard(database,key,'work-task-current',actor),...workContextGuards(database,actor,key),...iamMutationGuards(database,actor,key),staffGuard(database,key,actor.companyId,actor.userId,'work-task-actor'),clearWorkflowCommandAssertions(database, key)], {db:database,companyId:actor.companyId,userId:actor.userId,assignmentId:actor.assignmentId,key,now:Date.now()});}
async function capabilities(database:SqlDatabase,actor:StaffActor,task:TaskSource|null,ordinary:boolean,postId?:string){
 if(!ordinary)return [];const codes=['work.actions'];if(task?.template_id)codes.push('work.advanced-routines');if((await workTaskSocialPurchaseSource(database,actor.companyId,task?.id??'',postId)).workSocial)codes.push('work.social');return codes;
}
/** Fragment gate for the social-source probe: the Rust template owns the
 *  fixed SELECT-1-WHERE head and the already-rendered policy fragment is
 *  spliced verbatim (census-verified byte-identical across all actor/mode
 *  shapes). Production/engineering scheduled forms, empty or unsafe (`;`)
 *  fragments, and placeholder/bind mismatches keep the retained prepare. */
function socialProbeFragmentKind(policy:{where:string,args:unknown[]}){
 if(!policy.where||policy.where.includes(';'))return '';
 if(policy.where.includes('engineering_subject')&&!(process.env.NODE_ENV==='production'&&engineeringVerificationContext()))return '';
 if((policy.where.match(/\?/g)??[]).length!==policy.args.length)return '';
 return 'operations_rd_work_task_social_source_probe_frag';
}
async function requireSocialSource(database:SqlDatabase,actor:StaffActor,id:string){const policy=await workTaskSocialReadPolicy(database,actor,id);if(policy.where==='TRUE')return;const kind=socialProbeFragmentKind(policy);if(!kind)throw new ApiError(503,'OPERATIONS_NATIVE_READ_UNAVAILABLE','The native Operations read service is unavailable.');const found=(await executeNativeAll(database,await nativeOperationsFragmentReadSql(kind,policy.args,policy.where))).results[0];if(!found)throw new ApiError(403,'WORK_TASK_SOURCE_UNAVAILABLE','The original conversation source is no longer available to this task account.');}
export async function workTaskPurchaseAccess(database:SqlDatabase,actor:StaffActor,id:string){const mode=await appsPackageEnforcementMode();if(mode==='disabled'&&await projectsPackageEnforcementMode()!=='enforced')return;await requireSocialSource(database,actor,id);if(mode==='disabled')return;const task=await source(database,actor,id);if(!task||task.project_id)return;await current(database,actor,`work-task-read:${randomUUID()}`);const codes=await capabilities(database,actor,task,true),all=await readPurchasedAccesses(database,mode,actor.companyId,codes);if(codes.some(code=>!all[code].history))throw new ApiError(403,'PACKAGE_REQUIRED','This ordinary Work task requires its purchased capability or retained history.');return {newWork:codes.every(code=>all[code].newWork),settleExisting:codes.every(code=>all[code].settleExisting),history:true,revision:codes.map(code=>all[code].revision).join(':')};}
export async function workTaskReadScope(database:SqlDatabase,actor:StaffActor){
 const mode=await appsPackageEnforcementMode();if(mode==='disabled'&&await projectsPackageEnforcementMode()!=='enforced')return {where:'TRUE',args:[] as (string|number|null)[]};
 const social=await workTaskSocialReadScope(database,actor);if(mode!=='disabled'){await current(database,actor,`work-task-list:${randomUUID()}`);await readPurchasedAccesses(database,mode,actor.companyId,['work.actions','work.advanced-routines','work.social']);}if(mode!=='enforced')return social;
 /** Enforced scope keeps authority+social only; the clock purchase segment is owned by the Rust RD probes. */
 const live=await authority(actor);return {args:[...live.args,...social.args],where:`EXISTS(${live.sql}) AND (${social.where})`};}
export async function workTaskWorkState(database:SqlDatabase,actor:StaffActor,id:string,state:TaskWorkState){const access=await workTaskPurchaseAccess(database,actor,id);if(!access)return state;const permittedActions=state.permittedActions.filter(action=>['edit','revise','submit'].includes(action)?access.newWork:access.settleExisting);return {...state,permittedActions,blockedReason:state.blockedReason??(permittedActions.length===0&&state.permittedActions.length>0?'This retained Work task is available for history.':null)};}
