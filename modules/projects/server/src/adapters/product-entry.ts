import 'server-only';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import type {ProjectTaskSourceEntry,ProjectTaskEntryScope} from '@erpx/projects-server/domain/product-entry';
import {holdingResources} from '../../../../../platform/runtime/server/src/public/runtime';
import {readPurchasedAccess} from '@erpx/commercial-server/public/purchase-command-boundary';
import {projectsPackageEnforcementMode} from '@erpx/commercial-server/adapters/development-package-enforcement';
import {nativeProjectReadFirst} from './native-projects-read';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
/** Role candidate discovery uses current native owner policy; it never chooses
 * a role or creates an acting WorkContext from a candidate assignment. */
async function projectTaskProductRecord(database:SqlDatabase,scope:ProjectTaskEntryScope,target:ProjectTaskSourceEntry){
 if(!Number.isSafeInteger(scope.assignmentVersion)||scope.assignmentVersion<1)return null;
 return await nativeProjectReadFirst<{title:string;status:string}>('projects_rd_task_product_entry',[scope.assignmentId,scope.userId,scope.role,scope.companyId,scope.assignmentVersion,scope.branchId,scope.departmentId,target.id,scope.companyId],database);
}
export async function projectTaskProductSourceEntry(database:SqlDatabase,scope:ProjectTaskEntryScope,target:ProjectTaskSourceEntry){
 return await projectTaskProductRecord(database,scope,target)?{capability:'projects.tasks' as const,purchasePurpose:'history' as const}:null;
}
type ProjectTaskSourceBackdrop={kind:'task';title:string;status:string};
export type ProjectTaskProductPresentationOptions={strictProduct?:true};
/** The canonical record drawer retains its original complete Task presenter.
 * This background reads the actual Task only, without a Work queue snapshot. */
export async function projectTaskSourceRecordBackdrop(actor:WorkContext,target:ProjectTaskSourceEntry,options:ProjectTaskProductPresentationOptions={}):Promise<ProjectTaskSourceBackdrop|null>{
 if(!options.strictProduct&&await projectsPackageEnforcementMode()!=='enforced')return null;
 const database=(await holdingResources(actor.holdingId)).write,work=await readPurchasedAccess(database,'enforced',{companyId:actor.companyId,capability:'work.actions'});
 if(work.history)return null;
 if(options.strictProduct){
  const version=actor.authority?.assignmentVersion??actor.iam?.queuedAssignmentVersion??(await nativeProjectReadFirst<{version:number}>('projects_rd_assignment_version',[actor.assignmentId,actor.userId,actor.companyId,actor.role],database))?.version;
  const source=typeof version==='number'?await projectTaskProductRecord(database,{companyId:actor.companyId,branchId:actor.branchId,departmentId:actor.departmentId,userId:actor.userId,assignmentId:actor.assignmentId,assignmentVersion:version,role:actor.role},target):null;
  if(!source)throw new ApiError(404,'PROJECT_TASK_NOT_FOUND','The Project task is unavailable in this workspace.');
  return {kind:'task',title:source.title,status:source.status};
 }
 const source=await nativeProjectReadFirst<{project_id:string|null}>('projects_rd_task_project_id',[target.id,actor.companyId],database);if(!source?.project_id)return null;
 const {getTask}=await import('@erpx/operations-server/public/staff-task-read'),task=await getTask(database,actor,target.id);
 return {kind:'task',title:task.title,status:task.state};
}
