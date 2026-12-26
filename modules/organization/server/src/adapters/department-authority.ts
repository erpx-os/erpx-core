import {nativeDepartmentReadPorts}from '@erpx/organization-server/adapters/department-authority-reads';
import "server-only";
import type {SqlDatabase,SqlStatement} from '@erpx/platform-runtime-server/public/runtime/types';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {replayCommand} from '@erpx/workflow-server/public/commands';
import {nativeOrganizationCommandCommit} from './native-organization-command';

import { stageOrganizationSelfCeo, organizationAuthorityHolderGuard, organizationFlowPublisherGuard } from '@erpx/people-payroll-server/public/organization-authority-people';
import {BusinessRuleError} from '@erpx/platform-shared-server/index';
import { createDepartmentAuthorityApplication } from '@erpx/organization-server/application/department-authority';
import { nativeOrgGuard, nativeOrgStatement } from './native-organization-owner-write';

export type {FlowSelector} from '@erpx/organization-server/domain/department-authority';
type UnitGuard = SqlStatement & {withContext(next: {companyId?: string; userId?: string; assignmentId?: string; now?: number; db?: SqlDatabase; key?: string}): SqlStatement};
function powerGuard(db:SqlDatabase,key:string,actor:WorkContext,power:string){
  if(power==="owner")return nativeOrgGuard('dept_auth_guard_owner_power',key,"owner-appointment-power",[actor.assignmentId,actor.userId,actor.companyId],db,actor.companyId);
  return (organizationAuthorityHolderGuard(key,actor.companyId,actor.companyId,power,actor.userId) as UnitGuard).withContext({db,companyId:actor.companyId,userId:actor.userId,assignmentId:actor.assignmentId,key,now:Date.now()});
}

function application(db:SqlDatabase,actor:WorkContext){return createDepartmentAuthorityApplication({...nativeDepartmentReadPorts(db,actor),replay:(key,operation,id,input)=>replayCommand(db,actor,key,operation,id,input),change:async(input,key,power,scopeId,selfCeo,effectiveAt,now)=>{const operation='authority.appointment.change',recordId=`${input.kind}:${scopeId}`,version=input.expectedVersion+1;
  return nativeOrganizationCommandCommit(db,actor,key,operation,input,recordId,version,{kind:input.kind,scopeId,version,personId:input.personId,positionId:input.positionId},[
    powerGuard(db,key,actor,power),
    nativeOrgGuard('dept_auth_guard_appointment_version',key,"appointment-version",[input.expectedVersion,actor.companyId,input.kind,scopeId,actor.companyId,input.kind,scopeId,input.expectedVersion],db,actor.companyId),
    await nativeOrgStatement(db,actor.companyId,'authority_seat_upsert',[actor.companyId,input.kind,scopeId,version,input.positionId,input.personId,effectiveAt],key,now),
    await nativeOrgStatement(db,actor.companyId,'authority_appointment_insert',[`appointment-${key}`,actor.companyId,input.kind,scopeId,version,input.positionId,input.personId,effectiveAt,actor.userId,input.reason,key,now],key,now),
    ...(selfCeo?[stageOrganizationSelfCeo(db,actor.companyId,input.personId,input.positionId,now)]:[]),
    ...(input.kind==="head" && input.personId ? [await nativeOrgStatement(db,actor.companyId,'department_head_upsert',[scopeId,actor.companyId,input.personId,version,actor.userId,now],key,now)]:[]),
  ],{companyId:actor.companyId,branchId:null,departmentId:input.kind==="head"?scopeId:null});
 },publish:async(input,key,authority,now)=>{const operation='department.flow.publish',recordId=input.departmentId,version=input.expectedVersion+1;
  return nativeOrganizationCommandCommit(db,actor,key,operation,input,recordId,version,{departmentId:recordId,version,steps:input.steps},[
    (organizationFlowPublisherGuard(key,actor.companyId,authority,authority==="head"?input.departmentId:actor.companyId,actor.userId) as UnitGuard).withContext({db,companyId:actor.companyId,userId:actor.userId,assignmentId:actor.assignmentId,key,now}),
    nativeOrgGuard('dept_auth_guard_flow_version',key,"flow-version",[actor.companyId,input.departmentId,input.expectedVersion],db,actor.companyId),
    await nativeOrgStatement(db,actor.companyId,'department_flow_version_insert',[`department-flow-${key}`,actor.companyId,input.departmentId,version,JSON.stringify(input.steps),actor.userId,input.reason,key,now],key,now),
  ],{companyId:actor.companyId,branchId:null,departmentId:input.departmentId});
 }});}
async function invoke<T>(call:()=>Promise<T>):Promise<T>{try{return await call();}catch(error){if(error instanceof BusinessRuleError)throw new ApiError(error.status,error.code,error.message);throw error;}}


export const changeAppointment=(db:SqlDatabase,actor:WorkContext,raw:unknown,key:string)=>invoke(()=>application(db,actor).change(raw,key));
export const publishDepartmentFlow=(db:SqlDatabase,actor:WorkContext,raw:unknown,key:string)=>invoke(()=>application(db,actor).publish(raw,key));
