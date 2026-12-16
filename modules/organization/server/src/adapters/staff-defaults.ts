import "server-only";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {requirePermission} from "@erpx/identity-access-server/public/iam-permissions";
import {replayCommand} from "@erpx/workflow-server/public/commands";
import {nativeOrganizationCommandCommit} from './native-organization-command';
import {requireCompanyAuthority} from "@erpx/operations-server/public/staff-policy";
import {stageOrganizationLevelLeavePolicy,stageOrganizationPayRecommendation,stageOrganizationLeaveRecommendation} from "@erpx/people-payroll-server/public/organization-defaults";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {BusinessRuleError} from "@erpx/platform-shared-server/index";
import {createStaffDefaultApplication} from "@erpx/organization-server/application/staff-defaults";
import {organizationMonthlyPayGroups} from "@erpx/people-payroll-server/public/organization-roster-facts";
import { nativeOrgAll, nativeOrgStatement, nativeOrgOne } from './native-organization-owner-write';
import { organizationLeaveDefaultCatalog } from '@erpx/people-payroll-server/public/organization-authority-people';
import type {PositionPayDefault,LevelLeaveDefault,DefaultRecommendation,PayDefaultFact,LeaveDefaultFact,ExistingLeaveFact} from "@erpx/organization-server/domain/staff-defaults";
export {positionPayInput,levelLeaveInput} from "@erpx/organization-server/domain/staff-defaults";
export const canSeeDefaultPay=(actor:WorkContext)=>hasPermission(actor,'people.compensation.read');
async function catalog(db:SqlDatabase,actor:WorkContext){
  const leave = (await organizationLeaveDefaultCatalog(db,actor.companyId)).results;
  const pay = canSeeDefaultPay(actor) ? await (async()=>{
    const rows=await nativeOrgAll<{position_id:string;version:number;pay_group_id:string;currency:string;monthly_amount_minor:number}>(db,actor.companyId,'staff_default_catalog_pay',[actor.companyId,actor.branchId,actor.branchId,actor.departmentId,actor.departmentId]);
    const names=new Map((rows.length?await organizationMonthlyPayGroups(db,actor):[]).map(group=>[group.id,group.name]));
    return rows.map(row=>({...row,pay_group_name:names.get(row.pay_group_id)??''}));
  })() : [];
  return { pay, leave };
}
function application(db:SqlDatabase,actor:WorkContext){return createStaffDefaultApplication({clock:{now:()=>Date.now()},canSeePay:canSeeDefaultPay(actor),async authorizePeople(){actor=requirePermission(actor,'people.manage');},async authorizeLeavePolicy(){actor=requirePermission(actor,'leave.policy.manage');},authorizeCompanyLeavePolicy:async()=>{await requireCompanyAuthority(db,actor,'leave.policy.manage');},catalog:()=>catalog(db,actor),replay:(key,operation,id,input)=>replayCommand(db,actor,key,operation,id,input),
 position:async(id)=>!!await nativeOrgOne(db,actor.companyId,'staff_default_position_active',[id,actor.companyId,actor.branchId,actor.branchId,actor.departmentId,actor.departmentId]),
 payGroup:async(id,currency)=>!!await nativeOrgOne(db,actor.companyId,'staff_default_pay_group',[id,actor.companyId,currency]),
 payVersion:async(id)=>Number((await nativeOrgOne<{version:number}>(db,actor.companyId,'staff_default_pay_version',[actor.companyId,id]))?.version??0),
 level:(id)=>nativeOrgOne<{level_number:number}>(db,actor.companyId,'staff_default_level',[id,actor.companyId]),
 leaveTypes:async()=>nativeOrgAll<{id:string;code:string}>(db,actor.companyId,'staff_default_leave_types',[actor.companyId]),
 leaveVersion:async(id)=>Number((await nativeOrgOne<{version:number}>(db,actor.companyId,'staff_default_leave_version',[actor.companyId,id]))?.version??0),
 savePay:async(m)=>nativeOrganizationCommandCommit(db,actor,m.key,'position.pay-default.save',m.input,m.id,m.input.expectedVersion+1,{id:m.id,version:m.input.expectedVersion+1},[await nativeOrgStatement(db,actor.companyId,'position_pay_default_insert',[m.id,actor.companyId,m.positionId,m.input.expectedVersion+1,m.input.payGroupId,m.input.currency,m.input.monthlyAmount,actor.userId,m.now],m.key,m.now)]),
 saveLeave:async(m)=>{const version=m.input.expectedVersion+1,policyId=`policy-${m.key}`;return nativeOrganizationCommandCommit(db,actor,m.key,'level.leave-default.save',m.input,m.id,version,{id:m.id,version,policyVersionId:policyId},[...stageOrganizationLevelLeavePolicy(db,actor,{policyId,version,levelNumber:m.levelNumber,today:m.today,types:m.types,annualDays:m.input.annualDays,sickDays:m.input.sickDays,now:m.now}),await nativeOrgStatement(db,actor.companyId,'level_leave_default_insert',[m.id,actor.companyId,m.levelId,version,policyId,actor.userId,m.now],m.key,m.now)]);},
 priorCompensation:async(id)=>!!await nativeOrgOne(db,actor.companyId,'staff_default_prior_compensation',[id]),
 payDefault:(id)=>nativeOrgOne<PayDefaultFact>(db,actor.companyId,'staff_default_pay_default',[actor.companyId,id,actor.branchId,actor.branchId,actor.departmentId,actor.departmentId]),
 leaveDefault:(id)=>nativeOrgOne<LeaveDefaultFact>(db,actor.companyId,'staff_default_leave_default',[actor.companyId,id]),
 existingLeave:(id,startDate)=>nativeOrgOne<ExistingLeaveFact>(db,actor.companyId,'staff_default_existing_leave',[actor.companyId,id,startDate]),
 stagePay:async(options,pay,now)=>stageOrganizationPayRecommendation(db,actor,{engagementId:options.engagementId,startDate:options.startDate,commandId:options.commandId,payGroupId:pay.pay_group_id,amount:pay.monthly_amount_minor,currency:pay.currency,now}),
 stageLeave:async(options,recommendation,now)=>stageOrganizationLeaveRecommendation(db,actor,{engagementId:options.engagementId,commandId:options.commandId,...recommendation,now}),
 });}
async function invoke<T>(call:()=>Promise<T>):Promise<T>{try{return await call();}catch(error){if(error instanceof BusinessRuleError)throw new ApiError(error.status,error.code,error.message);throw error;}}
export const defaultCatalog=(db:SqlDatabase,a:WorkContext)=>invoke(()=>application(db,a).catalog());
export const savePositionPayDefault=(db:SqlDatabase,a:WorkContext,id:string,input:PositionPayDefault,key:string)=>invoke(()=>application(db,a).savePay(id,input,key));
export const saveLevelLeaveDefault=(db:SqlDatabase,a:WorkContext,id:string,input:LevelLeaveDefault,key:string)=>invoke(()=>application(db,a).saveLeave(id,input,key));
export const recommendationStatements=(db:SqlDatabase,a:WorkContext,options:DefaultRecommendation)=>invoke(()=>application(db,a).recommendation(options));
