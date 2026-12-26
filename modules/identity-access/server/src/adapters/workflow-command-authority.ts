import { executeNativeFirst } from '@erpx/platform-runtime-server/public/native-plan';
import {planIdentityAssertion,planIdentityControlRead,planIdentityStatement} from './native-control-read-plan';
import type {SqlDatabase,SqlStatement} from "@erpx/platform-runtime-server/public/runtime/types";
import type {CommandActor} from "@erpx/workflow-server/public/commands-contract";
export type WorkflowAssertionPort=(db:SqlDatabase,id:string,step:string,query:string,args?:(string|number|null)[])=>SqlStatement;
export function createWorkflowCommandGuards(assertion:WorkflowAssertionPort){
 if(typeof assertion!=='function')throw new Error('WORKFLOW_ASSERTION_PORT_REQUIRED');
function withCompany(statement:SqlStatement,companyId:string){return (statement as SqlStatement&{withContext(next:{companyId:string}):SqlStatement}).withContext({companyId});}
function workflowWorkContextGuards(db:SqlDatabase,actor:CommandActor,id:string):SqlStatement[]{
 return (actor.authority ? [
       planIdentityStatement(db,'pc_workflow_active_context_lock',[actor.authority.sessionId,actor.companyId]),
       withCompany(planIdentityAssertion(db,id,'work-context','pc_workflow_context_guard',[actor.authority.sessionId,actor.companyId,actor.userId,actor.assignmentId,actor.authority.revision,actor.authority.assignmentVersion],{userId:actor.userId,assignmentId:actor.assignmentId}),actor.companyId),
       planIdentityStatement(db,'pc_assignment_share',[actor.assignmentId]),
       withCompany(planIdentityAssertion(db,id,'assignment-version','pc_workflow_assignment_version_guard',[actor.assignmentId,actor.authority.assignmentVersion,actor.userId,actor.role,actor.companyId,actor.branchId,actor.departmentId],{userId:actor.userId,assignmentId:actor.assignmentId}),actor.companyId),
      ]:[]);
}
function workflowAssignmentGuard(db:SqlDatabase,actor:CommandActor,id:string){return withCompany(planIdentityAssertion(db,id,"assignment",'pc_workflow_assignment_guard',[actor.assignmentId,actor.userId,actor.role,actor.companyId,actor.branchId,actor.departmentId],{userId:actor.userId,assignmentId:actor.assignmentId}),actor.companyId);}
 return Object.freeze({workflowWorkContextGuards,workflowAssignmentGuard});
}
export async function workflowActiveContext(db:SqlDatabase,actor:CommandActor){const plan=await planIdentityControlRead('pc_workflow_active_context',[actor.authority!.sessionId,actor.companyId]);return executeNativeFirst<{revision:number;assignment_id:string;assignment_version:number}>(db, plan);}
export async function workflowActiveGrant(db:SqlDatabase,actor:CommandActor,now:number){const plan=await planIdentityControlRead('pc_workflow_active_grant',[actor.authority!.sessionId,actor.companyId,actor.userId,actor.assignmentId,actor.userId,actor.role,actor.authority!.assignmentVersion,now,now,now]);return executeNativeFirst(db, plan);}
