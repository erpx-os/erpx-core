import{nativeSources}from '@erpx/projects-server/adapters/evaluation-source-policy';
import {hasPermission} from "@erpx/platform-contracts/permissions";
import {nativeOperationsReadSql} from '@erpx/operations-server/public/native-operations-read';
import "server-only";

import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {WorkItem} from "@erpx/work-projection-ui/lib/work-item";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {projectsPackageEnforcementMode,readPurchasedAccess} from "@erpx/commercial-server/public/purchase-command-boundary";

import {projectPurchaseControls} from "@erpx/projects-server/adapters/purchases";
import {projectTaskPurchaseAccess} from "@erpx/projects-server/adapters/task-purchases";
import {nativeProjectReadFirst} from './native-projects-read';
import heads from './canonical-read-heads.json' with {type:'json'};

const sourceKinds="('project','staff_project','project_milestone','project_work_log','project_actual_time','project_cost_allocation','project_handoff')";
/** Byte-identical native-source identity probe shared by the records/staff/inbox
 * read scope and the workspace-record read. Only the source alias and id predicate
 * vary; the joined native source relation stays as in both former inline copies. */
const fill = (template: string, slot: string, value: string) => template.split(slot).join(value);
const nativeSourceIdentity = (alias: string, predicate: string) => fill(fill(fill(heads.recordNativeIdentity,'{sources}',nativeSources),'{alias}',alias),'{predicate}',predicate);

/** Fixed Evaluation reference aliases retain the ordinary Project/Task source
 * authority. The consumer still proves the employee's actual participation. */

/** Actual native identities supplement the generic Module policy. Other Work
 * tasks/references and durable event rows retain their original owners. */
export async function projectSourceReadScope(database:SqlDatabase,actor:WorkContext,surface:'records'|'staff'|'inbox'){
 const mode=await projectsPackageEnforcementMode();if(mode!=='enforced'){
  if(mode==='shadow')await readPurchasedAccess(database,mode,{companyId:actor.companyId,capability:'projects.wbs'});
  return {where:'TRUE',args:[] as unknown[]};
 }
 const id=surface==='records'?'workspace_records.id':surface==='staff'?'staff_notifications.record_id':'e.source_id';
 const native=`EXISTS(${nativeSourceIdentity('project_source_identity',`project_source_identity.id=${id}`)})`,kind=surface==='staff'?'staff_notifications.record_type':'e.source_type';
 const relevant=surface==='records'?native:`(${kind} IN ${sourceKinds} OR ${kind} IN ('task','staff_task','staff_task_alert') AND ${fill(heads.recordRelevantExists,'{id}',id)})`;
 const records=hasPermission(actor,'records.read'),finance=hasPermission(actor,'finance.read');
 const kinds=surface==='records'?{RECORDS_FINANCE:'operations_rd_project_visible_source_records_records_finance',RECORDS:'operations_rd_project_visible_source_records_records',FINANCE:'operations_rd_project_visible_source_records_finance',NONE:'operations_rd_project_visible_source_records_none'}:surface==='staff'?{RECORDS_FINANCE:'operations_rd_project_visible_source_staff_records_finance',RECORDS:'operations_rd_project_visible_source_staff_records',FINANCE:'operations_rd_project_visible_source_staff_finance',NONE:'operations_rd_project_visible_source_staff_none'}:{RECORDS_FINANCE:'operations_rd_project_visible_source_inbox_records_finance',RECORDS:'operations_rd_project_visible_source_inbox_records',FINANCE:'operations_rd_project_visible_source_inbox_finance',NONE:'operations_rd_project_visible_source_inbox_none'};
 const suffix=records&&finance?'RECORDS_FINANCE':records?'RECORDS':finance?'FINANCE':'NONE';
 const visible={sql:(await nativeOperationsReadSql(kinds[suffix])).sql,args:[actor.userId,actor.assignmentId,actor.role,actor.branchId,actor.departmentId]};
 const controls=surface==='records'?await projectPurchaseControls(database,actor):undefined;
 const generic=surface==='records'?` AND (module_id<>'projects' OR ${controls?.['projects.wbs'].history?'TRUE':'FALSE'})`:'';
 return {where:`(NOT (${relevant}) OR ${visible.sql})${generic}`,args:visible.args};
}
export async function requireProjectWorkspaceRecordRead(database:SqlDatabase,actor:WorkContext,moduleId:string,id:string){
 if(await projectsPackageEnforcementMode()==='disabled')return;
 if(moduleId==='projects'){const controls=await projectPurchaseControls(database,actor);if(controls&&!controls['projects.wbs'].history)throw new ApiError(403,'PACKAGE_REQUIRED','Projects history is unavailable.');}
 const exists=await nativeProjectReadFirst<Record<string,unknown>>('projects_rd_native_source_identity',[id],database);
 if(!exists)return;
 const mode=await projectsPackageEnforcementMode();if(mode==='shadow'){await readPurchasedAccess(database,mode,{companyId:actor.companyId,capability:'projects.wbs'});return;}
 const allowed=await nativeProjectReadFirst<{allowed:boolean}>('projects_rd_record_source_visibility',[actor.userId,actor.assignmentId,actor.role,actor.branchId,actor.departmentId,id,actor.companyId],database);
 if(!allowed?.allowed)throw new ApiError(403,'PROJECT_SOURCE_FORBIDDEN','This Project source is unavailable in the current assignment.');
}
export async function filterProjectWork(database:SqlDatabase,actor:WorkContext,items:WorkItem[]){
 if(await projectsPackageEnforcementMode()==='disabled'||!items.some(item=>item.type==='staff_task'||item.type==='project_handoff'))return items;
 const controls=await projectPurchaseControls(database,actor),handoffs=items.some(item=>item.type==='project_handoff')?new Map((await (await import('@erpx/projects-server/public/project-structure')).projectHandoffWork(actor)).map(item=>[item.id,item])):undefined;
 const output:WorkItem[]=[];
 for(const item of items){
  if(item.type==='project_handoff'){const actual=handoffs?.get(item.id);if(actual)output.push({...item,canAct:item.canAct&&actual.canAct,...(!actual.canAct?{queue:actual.queue,actionKind:'work' as const,flow:item.flow?{...item.flow,canAct:false,canManage:false}:undefined}: {})});continue;}
  if(item.type!=='staff_task'){output.push(item);continue;}
  try{const access=await projectTaskPurchaseAccess(database,actor,item.id);if(!access){output.push(item);continue;}
   const owner=await import('@erpx/operations-server/public/staff-task-read'),task=await (await import('@erpx/operations-server/public/staff-task-read')).getTask(database,actor,item.id),state=await owner.taskWorkState(database,actor,task);
   if(state.permittedActions.some(action=>['edit','submit','start','save-progress','complete','approve','reject'].includes(action))&&controls?.['projects.tasks'].history){output.push(item);continue;}
   output.push({...item,canAct:false,actionKind:'work',queue:item.queue==='completed'?'completed':'waiting',flow:item.flow?{...item.flow,canAct:false,canManage:false}:undefined,relationships:(item.relationships??[]).filter(value=>!['assigned','approval'].includes(value))});
  }catch(error){if(error instanceof ApiError&&[403,404].includes(error.status))continue;throw error;}
 }
 return output;
}
