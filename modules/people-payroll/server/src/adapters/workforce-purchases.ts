import "server-only";
import {commandReceiptPrior} from './pp-read-tail-r53-native';
import {randomUUID} from "node:crypto";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {isTransactionalSqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {holdingResources} from "../../../../../platform/runtime/server/src/public/runtime";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {assertion} from "@erpx/workflow-server/public/command-assertions";
import {financialConstraintError} from '@erpx/workflow-server/public/command-guards';
import {nativePpLock,nativePpGuard} from '@erpx/people-payroll-server/adapters/native-people-payroll-command';
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
import {PP_LOCK_WORKFORCE_SOURCES_SRE,PP_LOCK_HR_PEOPLE_SHARE} from './pp-lock-tail-r68-native';
import {flushFinanceDeferredEffects} from "@erpx/finance-server/public/finance-transactions";
import {checkPurchasedCapability, readPurchasedAccess, companyPurchaseReadLocks, holdingPurchaseReadLocks, primePurchaseBoundary, purchaseCommandFailure} from "@erpx/commercial-server/public/purchase-boundary-client";
import {peoplePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import type {CapabilityPurpose} from "@erpx/commercial-server/public/rules/packages";
import {requirePeopleCurrentAuthority} from "@erpx/people-payroll-server/adapters/people-purchases";
import {clearWorkflowCommandAssertions} from "@erpx/workflow-server/public/command-assertion-effects";
import {runPpEffects} from "./native-people-payroll-effects";
import {withPpCallerUnit} from "./native-people-payroll-command";
type WorkforceTarget={kind:"time"|"leave"|"overtime"|"configuration";id:string};
type Command={key:string;operation:string;purpose:CapabilityPurpose;target?:WorkforceTarget;resultKind?:Exclude<WorkforceTarget["kind"],"configuration">;permission?:string};

const sourceArgs=(companyId:string,target:WorkforceTarget)=>target.kind==="configuration"?[companyId]:[target.id,companyId];
const sourceKind=(target:WorkforceTarget)=>target.kind==="time"?'people_payroll_rd_workforce_source_time':target.kind==="leave"?'people_payroll_rd_workforce_source_leave':target.kind==="overtime"?'people_payroll_rd_workforce_source_overtime':'people_payroll_rd_workforce_source_configuration';
const sourceGuardKind=(target:WorkforceTarget)=>target.kind==="time"?"pp_guard_workforce_source_time":target.kind==="leave"?"pp_guard_workforce_source_leave":target.kind==="overtime"?"pp_guard_workforce_source_overtime":"pp_guard_workforce_source_configuration";
export function workforceSourceReadLocks(database:SqlDatabase){return [nativePpLock(PP_LOCK_WORKFORCE_SOURCES_SRE,[]).withContext({db:database}),nativePpLock(PP_LOCK_HR_PEOPLE_SHARE,[]).withContext({db:database})];}
export async function withWorkforcePurchasedRead<Result>(actor:WorkContext,run:(database?:SqlDatabase)=>Promise<Result>,provided?:SqlDatabase){
 const mode=await peoplePackageEnforcementMode();if(mode==="disabled")return run(provided);const database=provided??(await holdingResources(actor.holdingId)).write;await checkPurchasedCapability(database,mode,{companyId:actor.companyId,capability:"people.workforce",purpose:"history"});await requirePeopleCurrentAuthority(database,actor,`workforce-read:${randomUUID()}`);return run(database);
}
/** Self-service keeps its original active-person/manager/Company authority.
 * This owner never adds a full People module requirement to an employee. */
export async function withWorkforcePurchasedCommand<Result>(actor:WorkContext,command:Command,run:(database?:SqlDatabase)=>Promise<Result>){
 const mode=await peoplePackageEnforcementMode();if(mode==="disabled")return run();const owner=(await holdingResources(actor.holdingId)).write;if(!isTransactionalSqlDatabase(owner))throw new ApiError(503,"WORKFORCE_TRANSACTION_REQUIRED","Workforce changes require the original Holding transaction.");
 try{return await owner.transaction(async database=>{
  const locks=companyPurchaseReadLocks(database,actor.companyId);await runPpEffects(database,actor,[locks[0],...workforceSourceReadLocks(database),...locks.slice(1)]);
  const prior=await commandReceiptPrior(database,command.key,command.operation,actor.userId,actor.companyId),purchase={companyId:actor.companyId,capability:"people.workforce",purpose:prior?"history" as const:command.purpose},key=`workforce-purchase:${randomUUID()}`;
  await checkPurchasedCapability(database,mode,purchase);await requirePeopleCurrentAuthority(database,actor,key,command.permission);if(command.target&&!(await nativePeoplePayrollReadAll<{image:string}>(sourceKind(command.target),sourceArgs(actor.companyId,command.target),database)).results[0])throw new ApiError(404,"WORKFORCE_SOURCE_NOT_FOUND","The original Workforce source was not found in this Company.");
  const boundary=(await primePurchaseBoundary(database,mode,key,purchase))!;await runPpEffects(database,actor,boundary.before);const result=await withPpCallerUnit(database,true,()=>run(database)),created=command.resultKind&&result&&typeof result==="object"&&"id" in result?{kind:command.resultKind,id:String(result.id)}:undefined,target=command.target??created,witness=target?(await nativePeoplePayrollReadAll<{image:string}>(sourceKind(target),sourceArgs(actor.companyId,target),database)).results[0]?.image??null:null;if(target&&!witness)throw new ApiError(409,"WORKFORCE_SOURCE_CHANGED","The original Workforce source changed before commit.");
  await flushFinanceDeferredEffects(database);await requirePeopleCurrentAuthority(database,actor,key,command.permission);const observed=await runPpEffects(database,actor,[...(target?[nativePpGuard(sourceGuardKind(target),key,"workforce-owner-source",[...sourceArgs(actor.companyId,target),witness])]:[]),...boundary.after,clearWorkflowCommandAssertions(database, key)]);boundary.observe?.(observed);return result;
 });}catch(error){if((error as {code?:string}).code==="23514"&&String((error as {detail?:string}).detail).includes("workforce-owner-source")){const failure=new ApiError(409,"WORKFORCE_SOURCE_CHANGED","The actual Workforce source changed before commit. Refresh before retrying.");failure.cause=error;throw failure;}throw purchaseCommandFailure(error)??financialConstraintError(error)??error;}
}
/** Original accrual authority remains a scheduled owner. Each actual Company
 * is checked before its source is read and again after deferred effects. */
export async function withWorkforceAccrualTransaction<Result>(owner:SqlDatabase,run:(database:SqlDatabase,permits:(companyId:string)=>Promise<boolean>)=>Promise<Result>){
 const mode=await peoplePackageEnforcementMode();if(mode==="disabled")return run(owner,async()=>true);if(!isTransactionalSqlDatabase(owner))throw new ApiError(503,"WORKFORCE_TRANSACTION_REQUIRED","Leave accrual requires its original Holding transaction.");
 try{return await owner.transaction(async database=>{const locks=holdingPurchaseReadLocks(database);await runPpEffects(database,{companyId:""},[locks[0],...workforceSourceReadLocks(database),...locks.slice(1)]);const checks=new Map<string,{key:string;boundary:NonNullable<Awaited<ReturnType<typeof primePurchaseBoundary>>>;witness:string;companyId:string}|null>();const result=await withPpCallerUnit(database,true,()=>run(database,async companyId=>{if(checks.has(companyId))return !!checks.get(companyId);const purchase={companyId,capability:"people.workforce",purpose:"settle-existing" as const},access=await readPurchasedAccess(database,mode,purchase);if(!access.settleExisting){checks.set(companyId,null);return false;}const key=`workforce-accrual:${randomUUID()}`,boundary=(await primePurchaseBoundary(database,mode,key,purchase))!;await runPpEffects(database,{companyId},boundary.before);const witness=(await nativePeoplePayrollReadAll<{image:string}>('people_payroll_rd_workforce_source_configuration',[companyId],database)).results[0]?.image;if(!witness)throw new ApiError(409,"WORKFORCE_SOURCE_CHANGED","The original leave accrual source changed.");checks.set(companyId,{key,boundary,witness,companyId});return true;}));await flushFinanceDeferredEffects(database);const boundaries=[...checks.values()].filter(value=>value!==null),observed=[] as Awaited<ReturnType<typeof runPpEffects>>;for(const item of boundaries)observed.push(...await runPpEffects(database,{companyId:item.companyId},[nativePpGuard("pp_guard_workforce_source_configuration",item.key,"workforce-owner-source",[item.companyId,item.witness]),...item.boundary.after,clearWorkflowCommandAssertions(database,item.key)]));boundaries[0]?.boundary.observe?.(observed);return result;});}catch(error){if((error as {code?:string}).code==="23514"&&String((error as {detail?:string}).detail).includes("workforce-owner-source")){const failure=new ApiError(409,"WORKFORCE_SOURCE_CHANGED","The actual leave accrual source changed before commit.");failure.cause=error;throw failure;}throw purchaseCommandFailure(error)??financialConstraintError(error)??error;}
}

export async function workforcePurchaseControls(actor:WorkContext,provided?:SqlDatabase){const mode=await peoplePackageEnforcementMode();if(mode==="disabled")return undefined;const database=provided??(await holdingResources(actor.holdingId)).write;await requirePeopleCurrentAuthority(database,actor,`workforce-controls:${randomUUID()}`);const {newWork,settleExisting,history,revision}=await readPurchasedAccess(database,mode,{companyId:actor.companyId,capability:"people.workforce"});return {newWork,settleExisting,history,revision};}
