
import "server-only";
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {ApiError} from '@erpx/platform-runtime-server/public/http';

import {activeStaff,staffPeople,eligibleRoleUsers,type ApprovalRoute} from '@erpx/operations-server/public/staff-policy';
import { organizationAuthorityActorPerson, organizationAuthorityAppointee, organizationAuthoritySelectorPerson, organizationAuthoritySeatOverview, organizationDepartmentPowerKinds } from '@erpx/people-payroll-server/public/organization-authority-people';
import {BusinessRuleError} from '@erpx/platform-shared-server/index';

import type {AuthorityCheck,AuthoritySeat,DepartmentPolicy,DepartmentRoute} from '@erpx/organization-server/domain/department-authority';
import {createDepartmentAuthorityReads,type DepartmentAuthorityReadPorts}from '@erpx/organization-server/application/department-authority';
import {nativeOrgAll,nativeOrgOne,nativeOrgSql}from './native-organization-owner-write';

/** Owner-local department authority reads are native: the SQL for every kind
 * lives in `erpx-server-organization::adapters::organization_owner_write` and
 * this adapter sends only a typed kind with positional values on the caller's
 * unit. Cross-owner reads are delegated to the People Payroll public producer
 * port; the deferred staff-engagement predicate text is the People Payroll
 * `hr_engagements` owner projection held by the same Rust registry. */
export function nativeDepartmentReadPorts(db:SqlDatabase,actor:WorkContext):DepartmentAuthorityReadPorts<Record<string,unknown>>{return{clock:{now:()=>Date.now()},actor,personForActor:()=>organizationAuthorityActorPerson(db,actor.companyId,actor.userId,actor),currentPowerKinds:(personId,now)=>organizationDepartmentPowerKinds(db,actor.companyId,actor.companyId,personId,now),seat:(kind,scope)=>nativeOrgOne<AuthoritySeat>(db,actor.companyId,'dept_auth_read_seat',[actor.companyId,kind,scope]),overview:async()=>({seats:(await organizationAuthoritySeatOverview(db,actor.companyId)).results,history:await nativeOrgAll(db,actor.companyId,'dept_auth_read_history',[actor.companyId]),policies:await nativeOrgAll(db,actor.companyId,'dept_auth_read_policies',[actor.companyId]),departments:await nativeOrgAll<{id:string;display_name:string}>(db,actor.companyId,'dept_auth_read_departments',[actor.companyId])}),activeStaff:userId=>activeStaff(db,actor.companyId,userId),staffPeople:()=>staffPeople(db,actor.companyId),departmentActive:async(id)=>(await nativeOrgAll(db,actor.companyId,'dept_auth_read_department_active',[id,actor.companyId])).length>0,positionValid:async(id,kind,scope)=>(await nativeOrgAll(db,actor.companyId,'dept_auth_read_position_valid',[id,actor.companyId,kind,kind,scope])).length>0,appointeeUser:(input,scope,self)=>organizationAuthorityAppointee(db,actor.companyId,input,scope,self,actor),selectorUser:id=>organizationAuthoritySelectorPerson(db,actor.companyId,id),flowVersion:async(id)=>(await nativeOrgOne<{version:number}>(db,actor.companyId,'dept_auth_read_flow_version',[actor.companyId,id]))?.version??0,policy:id=>nativeOrgOne<DepartmentPolicy>(db,actor.companyId,'dept_auth_read_policy',[actor.companyId,id]),legacyHead:async(id)=>(await nativeOrgOne<{person_id:string}>(db,actor.companyId,'dept_auth_read_legacy_head',[actor.companyId,id]))?.person_id??null,legacyHrUsers:scope=>eligibleRoleUsers(db,scope,'hr_admin')};}
function application(db:SqlDatabase,actor:WorkContext){return createDepartmentAuthorityReads(nativeDepartmentReadPorts(db,actor));}
async function invoke<T>(call:()=>Promise<T>):Promise<T>{try{return await call();}catch(error){if(error instanceof BusinessRuleError)throw new ApiError(error.status,error.code,error.message);throw error;}}
/** Route-snapshot checks staged downstream through the workflow public
 *  routeCheckAssertion helper, whose Rust planner admits only its closed
 *  ROUTE_CHECK_CONDITIONS byte-for-byte and fails closed on any other
 *  selector. Both conditions emitted here are closed entries (the
 *  department-policy version first, when a policy exists, then each
 *  staff-engagement by Company), in producer order and [id,companyId,version]
 *  bind order below. The {query,args} shape stays at this producer because
 *  ApprovalRoute checks carry no command id or step; workflow staging
 *  supplies those when it converts each check to the
 *  wf_native_route_check_assertion descriptor. No condition text is inlined
 *  here: nativeOrgSql selects it by typed kind from the Organization Rust
 *  owner registry, byte-identical to the closed Workflow conditions. */
export async function departmentRouteChecks(companyId:string,checks:AuthorityCheck[]):Promise<NonNullable<ApprovalRoute['checks']>>{return Promise.all(checks.map(async c=>nativeOrgSql(companyId,c.kind==='department-policy'?'dept_auth_read_policy_check':'dept_auth_read_engagement_check',[c.id,c.companyId,c.version])));}
async function nativeRoute(db:SqlDatabase,companyId:string,route:DepartmentRoute):Promise<ApprovalRoute>{const {checks,...facts}=route;
const mapped=checks?await departmentRouteChecks(companyId,checks):undefined;
return {...facts,...(mapped?{checks:mapped}:{})};}
export const appointmentOverview=(db:SqlDatabase,actor:WorkContext)=>invoke(()=>application(db,actor).overview());
const routeActor=(companyId:string)=>({companyId} as WorkContext);

export const departmentRoute=(db:SqlDatabase,companyId:string,userId:string,excluded:string[]=[],proposed?:import("@erpx/organization-server/domain/department-authority").FlowSelector[])=>invoke(async()=>nativeRoute(db,companyId,await application(db,routeActor(companyId)).departmentRoute(userId,excluded,proposed)));

export const departmentStepEligible=(db:SqlDatabase,companyId:string,userId:string,snapshot:Record<string,unknown>)=>invoke(()=>application(db,routeActor(companyId)).stepEligible(userId,snapshot));

export const appointedHrEligible=(db:SqlDatabase,companyId:string,userId:string,personId:unknown)=>invoke(()=>application(db,routeActor(companyId)).hrEligible(userId,personId));

export const peopleRequestRoute=(db:SqlDatabase,companyId:string,userId:string,excluded:string[]=[])=>invoke(async()=>nativeRoute(db,companyId,await application(db,routeActor(companyId)).peopleRoute(userId,excluded)));

export const previewDepartmentFlow=(db:SqlDatabase,actor:WorkContext,raw:unknown)=>invoke(()=>application(db,actor).preview(raw));
