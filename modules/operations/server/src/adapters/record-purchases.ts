import{authority}from '@erpx/operations-server/adapters/evaluation-source-policy';
import {nativeWorkforceActorScopeExists,OPERATIONS_TASK_SCOPE_SQL,operationsActorScopeInput,operationsPurchasedActorScopeClockExists} from './workforce-actor-scope-source';
import {nativeOperationsReadFirst,nativeOperationsFragmentReadFirst,nativeOperationsReadSql} from './native-operations-read';
import {units} from '@erpx/collaboration-server/public/work-social-unit-state';
import {engineeringVerificationContext} from '@erpx/platform-administration-server/public/engineering-verification';
import 'server-only';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';

import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import type {WorkItem} from '@erpx/work-projection-ui/lib/work-item';
import {appsPackageEnforcementMode,projectsPackageEnforcementMode,pmsPackageEnforcementMode,readPurchasedAccess,readPurchasedAccesses} from '@erpx/commercial-server/public/purchase-command-boundary';

import {workTaskPurchaseAccess,workTaskReadScope} from '@erpx/operations-server/adapters/work-task-purchases';
import {projectTaskReadScope} from '@erpx/projects-server/public/task-purchases';
import { scheduledFeaturePredicate } from "@erpx/pms-server/public/feature-availability";
import {workTaskSocialReadScope} from '@erpx/collaboration-server/public/work-task-read-policy';
import {nativeHandbookReads} from '@erpx/collaboration-ui/lib/native-handbook-page';
import {currentAssignmentReadScope} from '@erpx/identity-access-server/public/record-source-authority';
import {operationsTableExists} from './identity-policy-version-guard';

/**
 * Operations-owned policy fragment for records that point at a handbook
 * article. The native handbook service is the sole article reader; this
 * predicate only confines the already-visible Work/Records/Inbox rows to the
 * current assignment and purchase scope, and is owned here until a native
 * scope-predicate port replaces it.
 */
async function handbookReadScope(actor:WorkContext){
 if(await appsPackageEnforcementMode()!=='enforced')return {where:'TRUE',args:[] as (string|number|null)[]};
 const current=currentAssignmentReadScope(actor,'workforce_actor_scope');
 return {where:operationsTableExists(`${operationsActorScopeInput('a.company_id','?::text branch_id','?::text department_id')}workforce_actor_scope`,`${current.where} AND ${scheduledFeaturePredicate('a.company_id','collaboration')}`),args:[actor.branchId,actor.departmentId,...current.args]};
}
async function handbookSourceReadScope(actor:WorkContext,surface:'records'|'staff'|'inbox'){
 if(await appsPackageEnforcementMode()!=='enforced')return {where:'TRUE',args:[] as (string|number|null)[]};
 const id=surface==='records'?'workspace_records.id':surface==='staff'?'staff_notifications.record_id':'e.source_id',company=surface==='records'?'workspace_records.company_id':surface==='staff'?'staff_notifications.company_id':'e.company_id',scope=await handbookReadScope(actor),actual=operationsTableExists('handbook_articles original_handbook',`original_handbook.id=${id}`),visible=operationsTableExists('handbook_articles a',`a.id=${id} AND a.company_id=${company} AND ${scope.where} AND ((a.archived=0 AND a.published_revision IS NOT NULL) OR ?::text='holding_owner' OR ${operationsTableExists('handbook_editors editor','editor.company_id=a.company_id AND editor.user_id=?')}))`);
 const type=surface==='staff'?'staff_notifications.record_type':'e.source_type';
 return {where:surface==='records'?`(NOT ${actual} OR ${visible})`:`(${type} NOT IN ('handbook','handbook_article') OR ${visible})`,args:[...scope.args,actor.role,actor.userId]};
}
/** Native handbook read guard for a single original source. */
async function requireHandbookWorkspaceRead(actor:WorkContext,id:string){
 if(await appsPackageEnforcementMode()==='disabled')return;
 try{await (await nativeHandbookReads(actor,actor.holdingSlug)).handbookArticle(actor,id);}
 catch(error){if(error instanceof ApiError&&[403,404].includes(error.status))throw new ApiError(404,'ARTICLE_NOT_FOUND','This original handbook source is unavailable.');throw error;}
}

/** Fixed completed-task reference alias; actual Project tasks use their named
 * Project reader instead of acquiring ordinary Work purchases. */

/** Native identity determines Task ownership. Project foundations continue
 * through their own reader; a source label cannot grant ordinary Work access. */
export async function workSourceReadScope(database:SqlDatabase,actor:WorkContext,surface:'records'|'staff'|'inbox'){
 const mode=await appsPackageEnforcementMode();if(mode!=='enforced'){
  if(mode==='shadow')await readPurchasedAccess(database,mode,{companyId:actor.companyId,capability:'work.actions'});
  return {where:'TRUE',args:[] as unknown[]};
 }
 /** Task visibility is Rust-owned (the TS task fragments are deleted); only the handbook
  *  fragment and the records project-task witness below remain TS-side. */
 const handbook=await handbookSourceReadScope(actor,surface);
 if(surface!=='records')return handbook;
 const current=authority(actor),projectTaskExists=(await nativeOperationsReadSql('operations_rd_work_record_project_exists_records')).sql;
 return {where:`(module_id<>'operations' OR ${projectTaskExists} OR ${operationsPurchasedActorScopeClockExists('workspace_records.company_id company_id','workspace_records.branch_id','workspace_records.department_id',current.where)}) AND ${handbook.where}`,args:[...current.args,...handbook.args]};
}
/** Fragment gate for the three probes below: the Rust template owns the
 *  fixed probe head/tail and the already-rendered scope fragment is spliced
 *  verbatim (census-verified byte-identical for every modeled shape).
 *  Scope fragments that reach this gate are unreachable when rejected:
 *  every producer (the task/no-task record scopes, the projection scope and
 *  the routine scope) renders a non-empty, semicolon-free fragment with
 *  placeholders in lockstep with its args, and an engineering_subject
 *  marker appears only through the production scheduled-form wrap, which
 *  is rendered only under the same engineering context checked here.
 *  Exact-kind-unmodeled shapes (authority-absent base, handover and
 *  unselected witnesses, remaining mode/flag classes) are served by the
 *  registered FRAG templates; a rejected fragment fails closed with no
 *  fallback planner call. */
function probeFragmentKind(where: string, args: readonly unknown[], kind: string) {
 if (!where || where.includes(';')) return '';
 if (where.includes('engineering_subject') && !(process.env.NODE_ENV === 'production' && engineeringVerificationContext())) return '';
 if ((where.match(/\?/g) ?? []).length !== args.length) return '';
 return kind;
}
function probeFragmentUnavailable(): never {
 throw new ApiError(503, 'OPERATIONS_NATIVE_READ_UNAVAILABLE', 'The native Operations read service is unavailable.');
}
export async function requireWorkWorkspaceRecordRead(database:SqlDatabase,actor:WorkContext,moduleId:string,id:string){
 const mode=await appsPackageEnforcementMode();if(mode==='disabled')return;
 if(moduleId==='collaboration')await requireHandbookWorkspaceRead(actor,id);
 const task=await nativeOperationsReadFirst<{project_id:string|null}>('operations_rd_record_task_project',[id,actor.companyId],database);
 if(task?.project_id||!task&&moduleId!=='operations')return;
 if(mode==='shadow'){await readPurchasedAccess(database,mode,{companyId:actor.companyId,capability:'work.actions'});return;}
 const current=authority(actor);
 const where=operationsPurchasedActorScopeClockExists('?::text company_id','?::text branch_id','?::text department_id',current.where),args=[actor.companyId,actor.branchId,actor.departmentId,...current.args];
 /** Exact native dispatch for the Work record guard, no-task shapes only
  * (args 19 base / 25 auth / 23 HR / 29 auth+HR). The TS task
  * fragment and its task-branch dispatch are deleted: task visibility is
  * Rust-owned. Every other shape takes the registered FRAG template; a
  * gate-rejected fragment fails closed. Binds/order unchanged. */
 let workKind='';
 if(args.length===25)workKind='operations_rd_record_work_probe_notask_auth';else if(args.length===29)workKind='operations_rd_record_work_probe_notask_auth_hr';else if(args.length===19)workKind='operations_rd_record_work_probe_notask_base';else if(args.length===23)workKind='operations_rd_record_work_probe_notask_hr';
 if(workKind){const row=await nativeOperationsReadFirst<{allowed:unknown}>(workKind,[...args,id,actor.companyId],database);if(!row?.allowed)throw new ApiError(404,'WORK_SOURCE_NOT_FOUND','The original Work source is unavailable to this current assignment.');}
 else if(probeFragmentKind(where,args,'operations_rd_record_work_probe_frag')){const row=await nativeOperationsFragmentReadFirst<{allowed:unknown}>('operations_rd_record_work_probe_frag',[...args,id,actor.companyId],where,database);if(!row?.allowed)throw new ApiError(404,'WORK_SOURCE_NOT_FOUND','The original Work source is unavailable to this current assignment.');}
 else probeFragmentUnavailable();
}
export async function filterWorkTaskWork(database:SqlDatabase,actor:WorkContext,items:WorkItem[]){
 if(await appsPackageEnforcementMode()==='disabled'||!items.some(item=>item.type==='staff_task'))return items;
 const output:WorkItem[]=[];
 for(const item of items){
  if(item.type!=='staff_task'){output.push(item);continue;}
  try{
   const access=await workTaskPurchaseAccess(database,actor,item.id);if(!access){output.push(item);continue;}
   const owner=await import('@erpx/operations-server/public/staff-task-read'),task=await (await import('@erpx/operations-server/public/staff-task-read')).getTask(database,actor,item.id),state=await owner.taskWorkState(database,actor,task);
   if(state.permittedActions.some(action=>['edit','submit','start','save-progress','complete','approve','reject'].includes(action))){output.push(item);continue;}
   output.push({...item,canAct:false,actionKind:'work',queue:item.queue==='completed'?'completed':'waiting',relationships:(item.relationships??[]).filter(value=>!['assigned','approval'].includes(value)),flow:item.flow?{...item.flow,canAct:false,canManage:false}:undefined});
  }catch(error){if(error instanceof ApiError&&[403,404].includes(error.status))continue;throw error;}
 }
 return output;
}
/** Fixed native alias t, shared by metric rows and later evidence pages. The
 * original metric cohort still determines which visible tasks are counted. */
export async function workTaskProjectionReadScope(database:SqlDatabase,actor:WorkContext){
 if(await appsPackageEnforcementMode()==='disabled'&&await projectsPackageEnforcementMode()==='disabled')return {where:'TRUE',args:[] as unknown[]};
 const work=await workTaskReadScope(database,actor),project=await projectTaskReadScope(database,actor),social=await workTaskSocialReadScope(database,actor),current=authority(actor),viewer='work_projection_viewer',policy=(await nativeOperationsReadSql('operations_rd_work_projection_task_record_policy')).sql,head=(await nativeOperationsReadSql('operations_rd_work_projection_viewer_clock_head')).sql;
 return {where:`(${work.where}) AND (${project.where}) AND (${social.where}) AND ${head}${viewer} CROSS JOIN LATERAL${OPERATIONS_TASK_SCOPE_SQL}workforce_actor_scope WHERE ${current.where} AND ${policy})`,args:[...work.args,...social.args,actor.userId,actor.assignmentId,...current.args]};
}
export async function workMetricHistoryAccess(database:SqlDatabase,actor:WorkContext){
 const mode=await appsPackageEnforcementMode(),projectMode=await projectsPackageEnforcementMode();
 const result=(tasks:boolean,routines:boolean)=>({'my-tasks':tasks,'open-operations-exceptions':tasks,'exception-resolution-time':tasks,'operations-escalations':tasks,routines});
 if(mode==='disabled'&&projectMode==='disabled')return result(true,true);
 const work=await readPurchasedAccesses(database,mode,actor.companyId,['work.actions','work.advanced-routines']),project=await readPurchasedAccess(database,projectMode,{companyId:actor.companyId,capability:'projects.tasks'});
 const live=mode==='disabled'&&projectMode==='disabled'||await nativeWorkforceActorScopeExists(database,actor);
 if(!live)return result(false,false);
 const source=await workTaskProjectionReadScope(database,actor);
 /** Exact native dispatch for the Work task project probe (104 census
  * statements: 36 selected non-handover + 16 handover-selected + 36
  * unselected + 16 unselected-handover). A kind is selected only when the
  * rendered scope is byte-identical to the registered statement: the exact
  * source-args length for the shape (auth 24/53/82/107, authority+HR
  * 28/61/94/123, base 18/41/64/83, HR 22/49/76/99; unselected Wenf
  * 45/53/57/65, unselected non-Wenf 18/22/24/26/28/30/32/36 by class,
  * unselected-handover Wenf 49/57/61/69 by shape) under the mode class
  * that produced it (Work mode, Projects enforced flag — Projects shadow
  * is its own class only beside Work disabled — and PMS enforced flag;
  * shadow renders identically to disabled for the flag-only classes).
  * Handover-selected shapes are selected only on the unit-state witness
  * below with lengths 87/103/111/127 by shape (the Wenf classes shifted by
  * the handover social binds); unselected+handover shapes only when BOTH
  * witnesses hold (unit present and `selected()` false), behind the
  * handover branch narrowed to its exact length set so they fall through
  * to their own branch. The TRUE-purchase class is unreachable here (the
  * both-disabled early return above), and existing kinds keep priority
  * for every other shape; the rest take the registered FRAG template and
   * a gate-rejected fragment fails closed. Binds unchanged. */
 let taskKind='';
 if(units.get(database)?.handover&&mode==='enforced'&&[87,103,111,127].includes(source.args.length)){
  if(mode==='enforced'&&[87,103,111,127].includes(source.args.length)){
   const pEnf=projectMode==='enforced',mEnf=await pmsPackageEnforcementMode()==='enforced',n=source.args.length;
   taskKind=n===87?(pEnf?(mEnf?'operations_rd_metric_task_project_probe_wenf_p1_m1_base_handover':'operations_rd_metric_task_project_probe_wenf_p1_m0_base_handover'):(mEnf?'operations_rd_metric_task_project_probe_wenf_p0_m1_base_handover':'operations_rd_metric_task_project_probe_wenf_p0_m0_base_handover'))
    :n===103?(pEnf?(mEnf?'operations_rd_metric_task_project_probe_wenf_p1_m1_hr_handover':'operations_rd_metric_task_project_probe_wenf_p1_m0_hr_handover'):(mEnf?'operations_rd_metric_task_project_probe_wenf_p0_m1_hr_handover':'operations_rd_metric_task_project_probe_wenf_p0_m0_hr_handover'))
    :n===111?(pEnf?(mEnf?'operations_rd_metric_task_project_probe_wenf_p1_m1_auth_handover':'operations_rd_metric_task_project_probe_wenf_p1_m0_auth_handover'):(mEnf?'operations_rd_metric_task_project_probe_wenf_p0_m1_auth_handover':'operations_rd_metric_task_project_probe_wenf_p0_m0_auth_handover'))
    :(pEnf?(mEnf?'operations_rd_metric_task_project_probe_wenf_p1_m1_auth_hr_handover':'operations_rd_metric_task_project_probe_wenf_p1_m0_auth_hr_handover'):(mEnf?'operations_rd_metric_task_project_probe_wenf_p0_m1_auth_hr_handover':'operations_rd_metric_task_project_probe_wenf_p0_m0_auth_hr_handover'));
  }
 }
 else if(units.get(database)?.handover&&!(typeof actor.assignmentId==='string'&&typeof actor.role==='string'&&'branchId' in actor&&'departmentId' in actor)){
  if(mode==='enforced'&&[49,57,61,69].includes(source.args.length)){
   const pEnf=projectMode==='enforced',mEnf=await pmsPackageEnforcementMode()==='enforced',n=source.args.length;
   taskKind=n===49?(pEnf?(mEnf?'operations_rd_metric_task_project_probe_wenf_p1_m1_base_unselected_handover':'operations_rd_metric_task_project_probe_wenf_p1_m0_base_unselected_handover'):(mEnf?'operations_rd_metric_task_project_probe_wenf_p0_m1_base_unselected_handover':'operations_rd_metric_task_project_probe_wenf_p0_m0_base_unselected_handover'))
    :n===57?(pEnf?(mEnf?'operations_rd_metric_task_project_probe_wenf_p1_m1_hr_unselected_handover':'operations_rd_metric_task_project_probe_wenf_p1_m0_hr_unselected_handover'):(mEnf?'operations_rd_metric_task_project_probe_wenf_p0_m1_hr_unselected_handover':'operations_rd_metric_task_project_probe_wenf_p0_m0_hr_unselected_handover'))
    :n===61?(pEnf?(mEnf?'operations_rd_metric_task_project_probe_wenf_p1_m1_auth_unselected_handover':'operations_rd_metric_task_project_probe_wenf_p1_m0_auth_unselected_handover'):(mEnf?'operations_rd_metric_task_project_probe_wenf_p0_m1_auth_unselected_handover':'operations_rd_metric_task_project_probe_wenf_p0_m0_auth_unselected_handover'))
    :(pEnf?(mEnf?'operations_rd_metric_task_project_probe_wenf_p1_m1_auth_hr_unselected_handover':'operations_rd_metric_task_project_probe_wenf_p1_m0_auth_hr_unselected_handover'):(mEnf?'operations_rd_metric_task_project_probe_wenf_p0_m1_auth_hr_unselected_handover':'operations_rd_metric_task_project_probe_wenf_p0_m0_auth_hr_unselected_handover'));
  }
 }
 else if(!(typeof actor.assignmentId==='string'&&typeof actor.role==='string'&&'branchId' in actor&&'departmentId' in actor)&&mode!=='enforced'){
  if([18,22,24,26,28,30,32,36].includes(source.args.length)){
   const pEnf=projectMode==='enforced',mEnf=await pmsPackageEnforcementMode()==='enforced',n=source.args.length;
   taskKind=!pEnf&&!mEnf&&n===18?'operations_rd_metric_task_project_probe_wnot_p0_m0_base_unselected'
    :!pEnf&&!mEnf&&n===24?'operations_rd_metric_task_project_probe_wnot_p0_m0_auth_unselected'
    :!pEnf&&!mEnf&&n===22?'operations_rd_metric_task_project_probe_wnot_p0_m0_hr_unselected'
    :!pEnf&&!mEnf&&n===28?'operations_rd_metric_task_project_probe_wnot_p0_m0_auth_hr_unselected'
    :mode==='disabled'&&projectMode==='shadow'&&mEnf&&n===22?'operations_rd_metric_task_project_probe_wdis_pshadow_m1_base_unselected'
    :mode==='disabled'&&projectMode==='shadow'&&mEnf&&n===28?'operations_rd_metric_task_project_probe_wdis_pshadow_m1_auth_unselected'
    :mode==='disabled'&&projectMode==='shadow'&&mEnf&&n===26?'operations_rd_metric_task_project_probe_wdis_pshadow_m1_hr_unselected'
    :mode==='disabled'&&projectMode==='shadow'&&mEnf&&n===32?'operations_rd_metric_task_project_probe_wdis_pshadow_m1_auth_hr_unselected'
    :pEnf&&!mEnf&&n===26?'operations_rd_metric_task_project_probe_wnot_p1_m0_base_unselected'
    :pEnf&&!mEnf&&n===32?'operations_rd_metric_task_project_probe_wnot_p1_m0_auth_unselected'
    :pEnf&&!mEnf&&n===30?'operations_rd_metric_task_project_probe_wnot_p1_m0_hr_unselected'
    :pEnf&&!mEnf&&n===36?'operations_rd_metric_task_project_probe_wnot_p1_m0_auth_hr_unselected'
    :pEnf&&mEnf&&n===26?'operations_rd_metric_task_project_probe_wnot_p1_m1_base_unselected'
    :pEnf&&mEnf&&n===32?'operations_rd_metric_task_project_probe_wnot_p1_m1_auth_unselected'
    :pEnf&&mEnf&&n===30?'operations_rd_metric_task_project_probe_wnot_p1_m1_hr_unselected'
    :pEnf&&mEnf&&n===36?'operations_rd_metric_task_project_probe_wnot_p1_m1_auth_hr_unselected'
    :mode==='shadow'&&!pEnf&&mEnf&&n===26?'operations_rd_metric_task_project_probe_wshadow_p0_m1_base_unselected'
    :mode==='shadow'&&!pEnf&&mEnf&&n===32?'operations_rd_metric_task_project_probe_wshadow_p0_m1_auth_unselected'
    :mode==='shadow'&&!pEnf&&mEnf&&n===30?'operations_rd_metric_task_project_probe_wshadow_p0_m1_hr_unselected'
    :mode==='shadow'&&!pEnf&&mEnf&&n===36?'operations_rd_metric_task_project_probe_wshadow_p0_m1_auth_hr_unselected':'';
  }
 }
 else if(!(typeof actor.assignmentId==='string'&&typeof actor.role==='string'&&'branchId' in actor&&'departmentId' in actor)){
  if(mode==='enforced'&&[45,53,57,65].includes(source.args.length)){
   const pEnf=projectMode==='enforced',mEnf=await pmsPackageEnforcementMode()==='enforced',n=source.args.length;
   taskKind=n===45?(pEnf?(mEnf?'operations_rd_metric_task_project_probe_wenf_p1_m1_base_unselected':'operations_rd_metric_task_project_probe_wenf_p1_m0_base_unselected'):(mEnf?'operations_rd_metric_task_project_probe_wenf_p0_m1_base_unselected':'operations_rd_metric_task_project_probe_wenf_p0_m0_base_unselected'))
    :n===53?(pEnf?(mEnf?'operations_rd_metric_task_project_probe_wenf_p1_m1_hr_unselected':'operations_rd_metric_task_project_probe_wenf_p1_m0_hr_unselected'):(mEnf?'operations_rd_metric_task_project_probe_wenf_p0_m1_hr_unselected':'operations_rd_metric_task_project_probe_wenf_p0_m0_hr_unselected'))
    :n===57?(pEnf?(mEnf?'operations_rd_metric_task_project_probe_wenf_p1_m1_auth_unselected':'operations_rd_metric_task_project_probe_wenf_p1_m0_auth_unselected'):(mEnf?'operations_rd_metric_task_project_probe_wenf_p0_m1_auth_unselected':'operations_rd_metric_task_project_probe_wenf_p0_m0_auth_unselected'))
    :(pEnf?(mEnf?'operations_rd_metric_task_project_probe_wenf_p1_m1_auth_hr_unselected':'operations_rd_metric_task_project_probe_wenf_p1_m0_auth_hr_unselected'):(mEnf?'operations_rd_metric_task_project_probe_wenf_p0_m1_auth_hr_unselected':'operations_rd_metric_task_project_probe_wenf_p0_m0_auth_hr_unselected'));
  }
 }
 else if([24,28,53,61,82,94,107,123].includes(source.args.length)){
  const pEnf=projectMode==='enforced',mEnf=await pmsPackageEnforcementMode()==='enforced',hr=[28,61,94,123].includes(source.args.length),n=source.args.length;
  taskKind=mode!=='enforced'&&!pEnf&&!mEnf&&(n===24||n===28)?(hr?'operations_rd_metric_task_project_probe_wnot_p0_m0_auth_hr':'operations_rd_metric_task_project_probe_wnot_p0_m0_auth')
   :mode==='disabled'&&projectMode==='shadow'&&mEnf&&(n===53||n===61)?(hr?'operations_rd_metric_task_project_probe_wdis_pshadow_m1_auth_hr':'operations_rd_metric_task_project_probe_wdis_pshadow_m1_auth')
   :mode!=='enforced'&&pEnf&&!mEnf&&(n===82||n===94)?(hr?'operations_rd_metric_task_project_probe_wnot_p1_m0_auth_hr':'operations_rd_metric_task_project_probe_wnot_p1_m0_auth')
   :mode!=='enforced'&&pEnf&&mEnf&&(n===82||n===94)?(hr?'operations_rd_metric_task_project_probe_wnot_p1_m1_auth_hr':'operations_rd_metric_task_project_probe_wnot_p1_m1_auth')
   :mode==='shadow'&&!pEnf&&mEnf&&(n===82||n===94)?(hr?'operations_rd_metric_task_project_probe_wshadow_p0_m1_auth_hr':'operations_rd_metric_task_project_probe_wshadow_p0_m1_auth')
   :mode==='enforced'&&!pEnf&&!mEnf&&(n===107||n===123)?(hr?'operations_rd_metric_task_project_probe_wenf_p0_m0_auth_hr':'operations_rd_metric_task_project_probe_wenf_p0_m0_auth')
   :mode==='enforced'&&!pEnf&&mEnf&&(n===107||n===123)?(hr?'operations_rd_metric_task_project_probe_wenf_p0_m1_auth_hr':'operations_rd_metric_task_project_probe_wenf_p0_m1_auth')
   :mode==='enforced'&&pEnf&&!mEnf&&(n===107||n===123)?(hr?'operations_rd_metric_task_project_probe_wenf_p1_m0_auth_hr':'operations_rd_metric_task_project_probe_wenf_p1_m0_auth')
   :mode==='enforced'&&pEnf&&mEnf&&(n===107||n===123)?(hr?'operations_rd_metric_task_project_probe_wenf_p1_m1_auth_hr':'operations_rd_metric_task_project_probe_wenf_p1_m1_auth'):'';
 }
 else if([18,22,41,49,64,76,83,99].includes(source.args.length)){
  const pEnf=projectMode==='enforced',mEnf=await pmsPackageEnforcementMode()==='enforced',hr=[22,49,76,99].includes(source.args.length),n=source.args.length;
  taskKind=mode!=='enforced'&&!pEnf&&!mEnf&&(n===18||n===22)?(hr?'operations_rd_metric_task_project_probe_wnot_p0_m0_hr':'operations_rd_metric_task_project_probe_wnot_p0_m0_base')
   :mode==='disabled'&&projectMode==='shadow'&&mEnf&&(n===41||n===49)?(hr?'operations_rd_metric_task_project_probe_wdis_pshadow_m1_hr':'operations_rd_metric_task_project_probe_wdis_pshadow_m1_base')
   :mode!=='enforced'&&pEnf&&!mEnf&&(n===64||n===76)?(hr?'operations_rd_metric_task_project_probe_wnot_p1_m0_hr':'operations_rd_metric_task_project_probe_wnot_p1_m0_base')
   :mode!=='enforced'&&pEnf&&mEnf&&(n===64||n===76)?(hr?'operations_rd_metric_task_project_probe_wnot_p1_m1_hr':'operations_rd_metric_task_project_probe_wnot_p1_m1_base')
   :mode==='shadow'&&!pEnf&&mEnf&&(n===64||n===76)?(hr?'operations_rd_metric_task_project_probe_wshadow_p0_m1_hr':'operations_rd_metric_task_project_probe_wshadow_p0_m1_base')
   :mode==='enforced'&&!pEnf&&!mEnf&&(n===83||n===99)?(hr?'operations_rd_metric_task_project_probe_wenf_p0_m0_hr':'operations_rd_metric_task_project_probe_wenf_p0_m0_base')
   :mode==='enforced'&&!pEnf&&mEnf&&(n===83||n===99)?(hr?'operations_rd_metric_task_project_probe_wenf_p0_m1_hr':'operations_rd_metric_task_project_probe_wenf_p0_m1_base')
   :mode==='enforced'&&pEnf&&!mEnf&&(n===83||n===99)?(hr?'operations_rd_metric_task_project_probe_wenf_p1_m0_hr':'operations_rd_metric_task_project_probe_wenf_p1_m0_base')
   :mode==='enforced'&&pEnf&&mEnf&&(n===83||n===99)?(hr?'operations_rd_metric_task_project_probe_wenf_p1_m1_hr':'operations_rd_metric_task_project_probe_wenf_p1_m1_base'):'';
 }
 const projectTask=project.history&&!!(taskKind?await nativeOperationsReadFirst(taskKind,[actor.companyId,...source.args],database):probeFragmentKind(source.where,source.args,'operations_rd_metric_task_project_probe_frag')?await nativeOperationsFragmentReadFirst('operations_rd_metric_task_project_probe_frag',[actor.companyId,...source.args],source.where,database):probeFragmentUnavailable());
 /** Exact native dispatch for the routine project probe (13 census statements):
  * TRUE when neither mode is enforced; the other twelve are keyed by routine
  * args length — 27/28 authority, 31/32 authority+HR, 21/22 base, 25/26
  * HR-only — under the enforced flags. No fragment fallback; an unselected
  * shape fails closed. Binds and `.first()` truthiness unchanged. */
 const routineArgs=mode==='enforced'||projectMode==='enforced'?[actor.companyId,actor.branchId,actor.departmentId,...authority(actor).args,actor.userId,actor.assignmentId,...(projectMode==='enforced'?[actor.role]:[])]:[];
 const routineKind=!routineArgs.length?'operations_rd_metric_routine_project_probe_true'
  :routineArgs.length===27&&mode==='enforced'&&projectMode!=='enforced'?'operations_rd_metric_routine_project_probe_work_auth'
  :routineArgs.length===31&&mode==='enforced'&&projectMode!=='enforced'?'operations_rd_metric_routine_project_probe_work_auth_hr'
  :routineArgs.length===28&&mode!=='enforced'&&projectMode==='enforced'?'operations_rd_metric_routine_project_probe_project_auth'
  :routineArgs.length===32&&mode!=='enforced'&&projectMode==='enforced'?'operations_rd_metric_routine_project_probe_project_auth_hr'
  :routineArgs.length===28&&mode==='enforced'&&projectMode==='enforced'?'operations_rd_metric_routine_project_probe_work_project_auth'
  :routineArgs.length===32&&mode==='enforced'&&projectMode==='enforced'?'operations_rd_metric_routine_project_probe_work_project_auth_hr'
  :routineArgs.length===21&&mode==='enforced'&&projectMode!=='enforced'?'operations_rd_metric_routine_project_probe_work_base'
  :routineArgs.length===25&&mode==='enforced'&&projectMode!=='enforced'?'operations_rd_metric_routine_project_probe_work_hr'
  :routineArgs.length===22&&mode!=='enforced'&&projectMode==='enforced'?'operations_rd_metric_routine_project_probe_project_base'
  :routineArgs.length===26&&mode!=='enforced'&&projectMode==='enforced'?'operations_rd_metric_routine_project_probe_project_hr'
  :routineArgs.length===22&&mode==='enforced'&&projectMode==='enforced'?'operations_rd_metric_routine_project_probe_work_project_base'
  :routineArgs.length===26&&mode==='enforced'&&projectMode==='enforced'?'operations_rd_metric_routine_project_probe_work_project_hr':'';
 const projectRoutine=project.history&&!!(routineKind?await nativeOperationsReadFirst(routineKind,[actor.companyId,...routineArgs],database):probeFragmentUnavailable());
 const tasks=live&&(work['work.actions'].history||projectTask),routines=live&&(work['work.actions'].history&&work['work.advanced-routines'].history||projectRoutine);
 return result(tasks,routines);
}
