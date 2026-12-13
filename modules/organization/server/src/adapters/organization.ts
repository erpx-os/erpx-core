
import { platformOwnerProjectionSources as commercePlatformSources } from "@erpx/commerce-server/public/platform-owner-projection-sources";
import { platformOwnerProjectionSources as identity_accessPlatformSources } from "@erpx/identity-access-server/public/platform-owner-projection-sources";
import { platformOwnerProjectionSources as people_payrollPlatformSources } from "@erpx/people-payroll-server/public/platform-owner-projection-sources";

import "server-only";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import {samePerson} from "@erpx/platform-contracts/iam";
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {requirePermission} from '@erpx/identity-access-server/public/iam-permissions';
import {stageOrganizationDepartmentAssignment} from '@erpx/identity-access-server/public/organization-department-relocation';
import type {SqlDatabase,SqlStatement} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {sha256} from '@erpx/platform-runtime-server/public/crypto';
import {assertion} from "@erpx/workflow-server/public/command-assertions";
import {replayCommand} from '@erpx/workflow-server/public/commands';
import {nativeOrganizationCommandCommit} from './native-organization-command';
import {spendingTemplate} from '@erpx/people-payroll-server/public/spending-template-read';
import {stageOrganizationDepartmentPeople} from '@erpx/people-payroll-server/public/organization-department-relocation';
import { organizationRosterExitEngagementIds, organizationMonthlyPayGroups } from '@erpx/people-payroll-server/public/organization-roster-facts';
import { workReportPeoplePayrollFacts } from '@erpx/people-payroll-server/public/work-report-facts';
import {stageOrganizationNodeChannels} from '@erpx/collaboration-server/public/organization-node-channels';
import {prepareAttachmentBinding} from '@erpx/files-server/public/attachments/service';
import {attachmentPurposeFacts} from '@erpx/files-server/public/attachment-purpose-facts';
import type { OrganizationPerson, OrganizationNode, OrganizationNodeChange } from "@erpx/organization-ui/lib/organization";
import {BusinessRuleError} from '@erpx/platform-shared-server/index';
import {canReadOrganizationChanges} from '@erpx/organization-server/adapters/organization-work';
import {nativeOrganizationChangeNotice} from './native-organization-change-notice';
import { nativeOrgAll, nativeOrgGuard, nativeOrgOne, nativeOrgSql, nativeOrgStatement } from './native-organization-owner-write';
import { organizationChannelMemberIds } from '@erpx/people-payroll-server/public/organization-authority-people';
import {canSeeDefaultPay,defaultCatalog} from '@erpx/organization-server/adapters/staff-defaults';
import {createOrganizationApplication,type OrganizationPorts,type RelocationAuthority} from '@erpx/organization-server/application/organization';
import type {ChangeFilters,NodeChangeInput,NodeDecisionInput} from '@erpx/organization-server/domain/organization';
export {positionSchema,organizationNodeChangeSchema} from '@erpx/organization-server/domain/organization';
import {organizationGuard}from '@erpx/organization-server/public/organization-graph-guard';
import {organizationRoster}from '@erpx/organization-server/public/organization-roster-read';

async function organizationNodeImpact(db:SqlDatabase,companyId:string,nodeId:string){
  return (await nativeOrgOne<{child_nodes:number;staff:number;positions:number;assignments:number;warehouses:number}>(db,companyId,'org_read_node_impact',[companyId,nodeId,companyId,nodeId,nodeId,companyId,nodeId,nodeId,companyId,nodeId,companyId,nodeId]))!;
}
async function relocationSnapshot(db:SqlDatabase,companyId:string,departmentId:string){
  const [engagements,positions,assignments,rules,head,legacyHead,flow]=await Promise.all([
    nativeOrgAll(db,companyId,'org_read_relocation_engagements',[companyId,departmentId]).then(results=>({results})),
    nativeOrgAll(db,companyId,'org_read_relocation_positions',[companyId,departmentId]).then(results=>({results})),
    nativeOrgAll(db,companyId,'org_read_relocation_assignment_versions',[companyId,departmentId]).then(results=>({results})),
    nativeOrgAll(db,companyId,'org_read_relocation_gpo_versions',[companyId,departmentId]).then(results=>({results})),
    nativeOrgOne(db,companyId,'org_read_relocation_head',[companyId,departmentId]),
    nativeOrgOne(db,companyId,'org_read_relocation_legacy_head',[companyId,departmentId]),
    nativeOrgOne(db,companyId,'org_read_relocation_flow',[companyId,departmentId]),
  ]);
  return sha256(JSON.stringify({engagements:engagements.results,positions:positions.results,assignments:assignments.results,rules:rules.results,head,legacyHead,flow}));
}
function changeSelection(_companyId:string,filters:ChangeFilters){const mode=filters.changeState,id=filters.changeId??null,search=`%${filters.changeQuery.replace(/[\\%_]/g,"\\$&")}%`,stateValue=mode==='open'||mode==='all'?null:mode;return {args:[id,id,mode,mode,stateValue,search,search] as unknown[]};}
function portsFor(db:SqlDatabase):OrganizationPorts<SqlStatement>{return {
clock:{now:()=>Date.now()},authorize:actor=>requirePermission(actor,'organization.manage'),hasPermission,samePerson,canManageUnits:actor=>canReadOrganizationChanges(db,actor),canSeeDefaultPay,defaults:actor=>defaultCatalog(db,actor),spendingTemplate:companyId=>spendingTemplate(db,companyId),monthlyPayGroups:actor=>organizationMonthlyPayGroups(db,actor),roster:companyId=>organizationRoster(db,companyId),
 independentReviewer:async(actor,id)=>!(await nativeOrgOne<{same_person:boolean}>(db,actor.companyId,'org_read_same_person',[actor.userId,id,actor.companyId]))?.same_person,
 nodes:async(actor)=>nativeOrgAll<OrganizationNode>(db,actor.companyId,'org_read_visible_nodes',[actor.companyId,actor.branchId,actor.branchId,actor.branchId,actor.departmentId,actor.departmentId]),
 levels:async(companyId)=>nativeOrgAll<{id:string;name:string;level_number:number}>(db,companyId,'org_access_read_levels',[companyId]),
 templates:async(companyId)=>nativeOrgAll<{id:string;name:string;version:number;positions_json:string}>(db,companyId,'org_access_read_templates',[companyId]),
 channelNodes:async(actor)=>organizationChannelMemberIds(db,actor.companyId,actor.userId),
 managerGrants:async(companyId,from,to)=>nativeOrgAll<{user_id:string;scope_kind:string;scope_node_id:string|null}>(db,companyId,'org_read_spending_manager_grants',[companyId,from,to]),
 changeTotal:async(companyId,filters)=>{const {args}=changeSelection(companyId,filters);return Number((await nativeOrgOne<{total:number}>(db,companyId,'org_read_change_total',[companyId,...args]))?.total??0);},
 changes:async(actor,filters,page,pageSize)=>{const {args}=changeSelection(actor.companyId,filters);return nativeOrgAll<OrganizationNodeChange&{independent_reviewer:boolean}>(db,actor.companyId,'org_read_change_list',[actor.userId,actor.companyId,...args,pageSize,(page-1)*pageSize]);},
 events:async(companyId,ids)=>{if(!ids.length)return [];const [rows,people]=await Promise.all([nativeOrgAll<{change_id:string;action:string;version:number;created_at:number;snapshot_json:string;actor_id:string}>(db,companyId,'org_read_change_events',[companyId,JSON.stringify(ids)]),workReportPeoplePayrollFacts(db).people(companyId)]);const names=new Map(people.results.map(person=>[person.user_id,person.legal_name]));return rows.map(({actor_id,...event})=>({...event,actor_name:names.get(actor_id)??actor_id}));},
 graphGuard:(companyId,key)=>organizationGuard(db,companyId,key),replay:(actor,key,operation,id,input)=>replayCommand(db,actor,key,operation,id,input),
 branchActive:async(companyId,id)=>!!await nativeOrgOne(db,companyId,'org_read_branch_active',[id,companyId]),
 departmentActive:async(companyId,id,branchId)=>!!await nativeOrgOne(db,companyId,'org_read_department_active',[companyId,id,branchId]),
 node:(companyId,id)=>nativeOrgOne<OrganizationNode>(db,companyId,'org_access_read_node',[id,companyId]),
 reservedDepartment:async(companyId,id)=>!!await nativeOrgOne(db,companyId,'org_read_draft_reservation',[companyId,id,id]),
 hasChildren:async(companyId,id)=>!!await nativeOrgOne(db,companyId,'org_read_node_child_exists',[companyId,id]),
 slugConflict:async(companyId,branchId,slug)=>!!await nativeOrgOne(db,companyId,'org_read_node_child_slug',[companyId,branchId,slug]),
 change:(companyId,id)=>nativeOrgOne<OrganizationNodeChange>(db,companyId,'org_read_change_by_id',[id,companyId]),
 target:(companyId,id)=>nativeOrgOne<{branch_id:string|null;slug:string}>(db,companyId,'org_read_node_target',[id,companyId]),
 relocationSnapshot:(companyId,id)=>relocationSnapshot(db,companyId,id),impact:(companyId,id)=>organizationNodeImpact(db,companyId,id),submittedSnapshot:async(companyId,id)=>(await nativeOrgAll<{snapshot_json:string}>(db,companyId,'change_event_snapshot_submitted',[id]).then(rows=>rows[0]??null))?.snapshot_json??null,
 attachmentSets:(companyId,ids)=>attachmentPurposeFacts(db,companyId,ids),prepareReviewBinding:(actor,id,attachmentSetIds,version,key,decision)=>prepareAttachmentBinding(db,actor,{attachmentSetIds,bindingContract:{targetType:'organization_change',bindingType:'organization_change_review',contexts:[{purposeKey:'org_change_proof',componentKind:'action',componentRef:'organization-change-review'}]},targetId:id,expectedTargetVersion:version,commandId:key,bindingId:`${id}:${decision}:${version+1}`}),
 reviewGuards:(actor,id,version,key,requesterId)=>[nativeOrgGuard('org_guard_change_version_submitted',key,'change-version',[id,actor.companyId,version],db,actor.companyId),assertion(db,key,'independent-review','NOT iam_same_person(?,?,?)',[actor.userId,requesterId,actor.companyId])],
 stageCreateNode:async(actor,change,nodeId)=>[await nativeOrgStatement(db,actor.companyId,'node_create',[nodeId,change.node_kind,change.slug,change.display_name,change.node_kind==='branch'?actor.companyId:change.branch_id,actor.companyId,change.branch_id],`org-node:${change.id}`,Date.now())],
 stageNodeVersion:(actor,change,key)=>[nativeOrgGuard('org_guard_node_version',key,'node-version',[change.target_node_id,actor.companyId,change.expected_node_version!,change.node_kind,change.action==='relocate'?change.source_branch_id:change.branch_id],db,actor.companyId)],
 relocationAuthority:async(companyId,id)=>{const [head,legacyHead,flow]=await Promise.all([nativeOrgOne<RelocationAuthority['head']&{}>(db,companyId,'org_read_relocation_head',[companyId,id]),nativeOrgOne<RelocationAuthority['legacyHead']&{}>(db,companyId,'org_read_relocation_legacy_head',[companyId,id]),nativeOrgOne<RelocationAuthority['flow']&{}>(db,companyId,'org_read_relocation_flow',[companyId,id])]);return {head,legacyHead,flow};},
stageRelocate:async (actor,change,id,appliedNodeId,key,{head,legacyHead,flow},now)=>{
        return [
          nativeOrgGuard('org_guard_branch_active',key,'relocation-destination-active',[change.branch_id,actor.companyId],db,actor.companyId),
          nativeOrgGuard('org_guard_node_no_children',key,"relocation-no-children",[actor.companyId,change.target_node_id],db,actor.companyId),
          nativeOrgGuard('org_guard_node_slug_available',key,"relocation-slug-available",[change.target_node_id,actor.companyId,change.branch_id],db,actor.companyId),
          head?nativeOrgGuard('org_guard_relocation_head',key,'relocation-head-unchanged',[actor.companyId,change.target_node_id,head.version,head.position_id,head.person_id,head.effective_at],db,actor.companyId):nativeOrgGuard('org_guard_relocation_head_absent',key,'relocation-head-unchanged',[actor.companyId,change.target_node_id],db,actor.companyId),
          legacyHead?nativeOrgGuard('org_guard_relocation_legacy_head',key,'relocation-legacy-head-unchanged',[actor.companyId,change.target_node_id,legacyHead.version,legacyHead.person_id],db,actor.companyId):nativeOrgGuard('org_guard_relocation_legacy_head_absent',key,'relocation-legacy-head-unchanged',[actor.companyId,change.target_node_id],db,actor.companyId),
          flow?nativeOrgGuard('org_guard_relocation_flow',key,'relocation-flow-unchanged',[actor.companyId,change.target_node_id,flow.id,flow.id,actor.companyId,change.target_node_id,flow.version,typeof flow.steps_json==="string"?flow.steps_json:JSON.stringify(flow.steps_json)],db,actor.companyId):nativeOrgGuard('org_guard_relocation_flow_absent',key,'relocation-flow-unchanged',[actor.companyId,change.target_node_id],db,actor.companyId),
          await nativeOrgStatement(db,actor.companyId,'node_relocate_copy',[appliedNodeId,change.display_name,change.branch_id,change.branch_id,change.target_node_id,actor.companyId],key,now),
          await nativeOrgStatement(db,actor.companyId,'node_archive',[change.target_node_id,actor.companyId],key,now),
...await stageOrganizationDepartmentPeople(db,actor.companyId,change.target_node_id,change.branch_id,appliedNodeId,now),
          await nativeOrgStatement(db,actor.companyId,'node_position_relocate',[change.branch_id,appliedNodeId,now,actor.companyId,change.target_node_id],key,now),
stageOrganizationDepartmentAssignment(db,actor.companyId,change.target_node_id,change.branch_id,appliedNodeId),
          await nativeOrgStatement(db,actor.companyId,'relocated_authority_seat',[appliedNodeId,actor.companyId,change.target_node_id],key,now),
          await nativeOrgStatement(db,actor.companyId,'relocated_authority_appointment',[`appointment-relocated-${id}`,appliedNodeId,now,actor.userId,change.target_node_id,`appointment-relocated-${id}`,now,actor.companyId,change.target_node_id],key,now),
          await nativeOrgStatement(db,actor.companyId,'relocated_department_head',[appliedNodeId,actor.userId,now,actor.companyId,change.target_node_id,appliedNodeId,actor.userId,now,actor.companyId,change.target_node_id],key,now),
          await nativeOrgStatement(db,actor.companyId,'relocated_flow_version',[`department-flow-relocated-${id}`,appliedNodeId,actor.userId,`department-flow-relocated-${id}`,now,actor.companyId,change.target_node_id],key,now),
        ];
},stageUpdateNode:async(actor,change)=>{const status=change.action==='suspend'?'suspended':change.action==='archive'?'archived':change.action==='reactivate'?'active':null;return [await nativeOrgStatement(db,actor.companyId,'node_update',[change.display_name,status,change.target_node_id,actor.companyId],`org-node:${change.target_node_id}`,Date.now())];},stageChannels:async (actor,change,nodeId,now)=>await stageOrganizationNodeChannels(db,actor.companyId,change.display_name,nodeId,now),
commitReview:async(actor,id,input,key,_change,state,version,appliedNodeId,stages,bindingSteps,now)=>{const operation='organization.node-change.review';
  stages.push(
    await nativeOrgStatement(db,actor.companyId,'change_review',[state,version,actor.userId,input.reason,now,input.decision==="approve"?now:null,now,id,actor.companyId],key,now),
    await nativeOrgStatement(db,actor.companyId,'change_event_insert',[`org-change-event-${key}`,id,actor.companyId,input.decision==="approve"?"applied":"rejected",actor.userId,version,JSON.stringify({decision:input.decision,reason:input.reason,appliedNodeId}),now],key,now),
    ...bindingSteps,
    await nativeOrganizationChangeNotice(db,actor,id,key,state),
  );
  return nativeOrganizationCommandCommit(db,actor,key,operation,input,id,version,{id,version,state,nodeId:appliedNodeId},stages);
},saveChange:async(actor,id,input,key,submit,sourceBranchId,slug,now)=>{const recordId=id??`org-change-${key}`,operation=`organization.node-change.${submit?'submit':'save'}`,version=input.expectedVersion+1,state=submit?'submitted':'draft',result={id:recordId,version,state},guard=id?await nativeOrgSql(actor.companyId,'org_guard_change_version_editable',[id,actor.companyId,input.expectedVersion]):null;
  return nativeOrganizationCommandCommit(db,actor,key,operation,input,recordId,version,result,[
    ...(guard?[assertion(db,key,"change-version",guard.query,guard.args)]:[]),
    await nativeOrgStatement(db,actor.companyId,'change_save',[recordId,actor.companyId,input.targetNodeId,input.action,input.kind,slug,input.displayName,input.branchId,sourceBranchId,input.expectedNodeVersion,state,version,actor.userId,input.reason,now,now],key,now),
    await nativeOrgStatement(db,actor.companyId,'change_event_insert',[`org-change-event-${key}`,recordId,actor.companyId,submit?"submitted":"drafted",actor.userId,version,JSON.stringify({...input,state}),now],key,now),
    ...(submit?[await nativeOrganizationChangeNotice(db,actor,recordId,key,"submitted")]:[]),
  ]);
},
level:(companyId,id)=>nativeOrgOne<{level_number:number|null}>(db,companyId,'org_read_level_number',[companyId,id])};}
async function invoke<T>(call:()=>Promise<T>):Promise<T>{try{return await call();}catch(error){if(error instanceof BusinessRuleError)throw new ApiError(error.status,error.code,error.message);throw error;}}
const application=(db:SqlDatabase)=>createOrganizationApplication(portsFor(db));
export const organizationOverview=(db:SqlDatabase,actor:WorkContext,query:Record<string,unknown>={})=>invoke(()=>application(db).overview(actor,query));
export const saveOrganizationNodeChange=(db:SqlDatabase,actor:WorkContext,id:string|null,input:NodeChangeInput,key:string,submit:boolean)=>invoke(()=>application(db).saveChange(actor,id,input,key,submit));
export const previewOrganizationNodeChange=(db:SqlDatabase,actor:WorkContext,input:NodeChangeInput)=>invoke(()=>application(db).previewChange(actor,input));
export const decideOrganizationNodeChange=(db:SqlDatabase,actor:WorkContext,id:string,input:NodeDecisionInput,key:string)=>invoke(()=>application(db).reviewChange(actor,id,input,key));
export const validateStaffOrganization=(db:SqlDatabase,companyId:string,person:Pick<OrganizationPerson,'person_id'|'branch_id'|'department_id'|'position_id'|'level_id'|'manager_person_id'>,required:boolean)=>invoke(()=>application(db).validateStaff(companyId,person,required));
