import 'server-only';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {hasPermission} from '@erpx/platform-contracts/permissions';
import {loadIamAuthority} from '@erpx/identity-access-server/adapters/iam-store';
import {assignmentReadSql,currentAssignmentReadScope} from '@erpx/identity-access-server/adapters/record-source-authority';
import {workflowActiveContext,workflowActiveGrant} from '@erpx/identity-access-server/adapters/workflow-command-authority';
import {lockQueuedOrganizationAuthority} from '@erpx/organization-server/public/queued-command-authority';
import {lockQueuedPeopleAuthority} from '@erpx/people-payroll-server/public/queued-command-authority';
import { executeNativeFirst } from '@erpx/platform-runtime-server/public/native-plan';
import {planIdentityControlRead,planIdentityStatement} from './native-control-read-plan';
/** Cover inserted and changed authority sources before any owner snapshot. */
export async function lockQueuedCommandAuthority(database:SqlDatabase){
 await planIdentityStatement(database,'pc_lock_queued_authority_share',[]).run();
 await lockQueuedOrganizationAuthority(database);await lockQueuedPeopleAuthority(database);
}
/** Read-only after the owner's deferred-effects flush. The caller retains the
 * source leases; no role is selected or fabricated for this queued identity. */
async function queuedAuthority(database:SqlDatabase,actor:WorkContext,permission?:string){
 const scope=permission?{args:[actor.assignmentId,actor.userId,actor.role]}:await currentAssignmentReadScope(actor,'workforce_actor_scope');
 const kind=permission?'pc_queued_permission_authority':actor.authority?(actor.iam?.hrAppointmentVersion!==undefined?'pc_queued_account_context_hr':'pc_queued_account_authority_context'):(actor.iam?.hrAppointmentVersion!==undefined?'pc_queued_account_hr':'pc_queued_account_authority');
 const values=[...scope.args,...(permission?[permission]:[]),actor.userId,actor.authority?.sessionId??null,actor.iam?.queuedAssignmentVersion??null,actor.assignmentId,actor.iam?.queuedAssignmentVersion??null,actor.companyId,actor.branchId,actor.departmentId];
 const row=await executeNativeFirst<boolean>(database,await planIdentityControlRead(kind,values),'allowed');
 if(!row)throw new ApiError(403,'QUEUED_AUTHORITY_CHANGED','The original queued assignment or principal is no longer current.');
 if(actor.authority){const context=await workflowActiveContext(database,actor);if(!context||context.revision!==actor.authority.revision||context.assignment_id!==actor.assignmentId||context.assignment_version!==actor.authority.assignmentVersion||!await workflowActiveGrant(database,actor,Date.now()))throw new ApiError(403,'QUEUED_AUTHORITY_CHANGED','The original queued Work context changed.');}
 const current=await loadIamAuthority(database,actor.companyId,actor.userId,actor.role,actor.authority?.sessionId);
 for(const field of ['identityVersion','roleRevision','hrAppointmentVersion','emergencyUntil'] as const)if(actor.iam?.[field]!==undefined&&actor.iam[field]!==current[field])throw new ApiError(403,'QUEUED_AUTHORITY_CHANGED','The original queued IAM authority changed.');
 if(permission&&!hasPermission({...actor,iam:current},permission))throw new ApiError(403,'QUEUED_AUTHORITY_CHANGED','The original queued permission is unavailable.');
 const versionPlan=await planIdentityControlRead('pc_queued_assignment_version',[actor.assignmentId,actor.companyId,actor.userId,actor.role]);
 const version=await executeNativeFirst<number>(database, versionPlan, 'version');
 if(!version)throw new ApiError(403,'QUEUED_AUTHORITY_CHANGED','The original queued assignment is unavailable.');
 return {...actor,iam:{...current,queuedAssignmentVersion:version}};
}
export function requireQueuedCommandAuthority(database:SqlDatabase,actor:WorkContext,permission:string){return queuedAuthority(database,actor,permission);}
/** Permission-free account binding for an original owner operation that has
 * no named permission (for example its own Calendar invitation). The owner
 * still repeats its actual creator/organizer/attendee record policy. */
export function requireQueuedAccountAuthority(database:SqlDatabase,actor:WorkContext){return queuedAuthority(database,actor);}
