import {ppRd42FourColOwnerProjection} from './pp-read-tail-r42-sources';
import {ppRd32TwoColProjection} from './pp-read-tail-r32-sources';
import "server-only";
import {commandReceiptPrior} from './pp-read-tail-r53-native';
import {randomUUID} from "node:crypto";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import {requirePermission} from "@erpx/identity-access-server/public/iam-permissions";
import {assignmentReadSql} from "@erpx/identity-access-server/public/record-source-authority";
import {iamMutationGuards,loadIamAuthority} from "@erpx/identity-access-server/public/iam-store";
import {workContextGuards,financialConstraintError} from '@erpx/workflow-server/public/command-guards';
import {holdingResources} from "../../../../../platform/runtime/server/src/public/runtime";
import {isTransactionalSqlDatabase,type SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {flushFinanceDeferredEffects} from "@erpx/finance-server/public/finance-transactions";
import {checkPurchasedCapability, primePurchaseBoundary, runPurchaseBoundary, purchaseCommandFailure, companyPurchaseReadLocks, holdingPurchaseReadLocks, readPurchasedAccesses} from "@erpx/commercial-server/public/purchase-boundary-client";
import {peoplePackageEnforcementMode, type PackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import type {CapabilityPurpose} from "@erpx/commercial-server/public/rules/packages";
import {clearWorkflowCommandAssertions} from "@erpx/workflow-server/public/command-assertion-effects";
import {runPpEffects} from "./native-people-payroll-effects";
import {withPpCallerUnit} from "./native-people-payroll-command";
import {nativePeoplePayrollReadAll} from "./native-people-payroll-read";

type Capability="people.directory"|"people.lifecycle"|"foundation.identity";
type Target={kind:"person"|"engagement"|"compensation"|"lifecycle"|"preparation-plan"|"preparation-complete";id:string};
type Source={id:string;company_id:string;person_id:string|null;engagement_id:string|null};
type Command={key:string;operation:string;capability:Capability;purpose:CapabilityPurpose;permission?:string;target?:Target;resultKind?:Target["kind"]};
const compositions=new WeakMap<SqlDatabase,{companyId?:string;checks:(()=>Promise<void>)[]}>();
async function source(database:SqlDatabase,target:Target):Promise<Source|null>{
 if(target.kind.startsWith("preparation-"))return nativePeoplePayrollReadAll<Source>(target.kind==="preparation-complete"?'people_payroll_rd_people_preparation_source_complete':'people_payroll_rd_people_preparation_source',[target.id],database).then(result=>result.results[0]);
 const kind=target.kind==="person"?'people_payroll_rd_people_source_person':target.kind==="engagement"?'people_payroll_rd_people_source_engagement':target.kind==="compensation"?'people_payroll_rd_people_source_compensation':'people_payroll_rd_people_source_lifecycle';
 return nativePeoplePayrollReadAll<Source>(kind,[target.id],database).then(result=>result.results[0]);
}
async function current(database:SqlDatabase,actor:WorkContext,key:string,permission?:string){
 if(permission)requirePermission(actor,permission);
 const binds=[actor.assignmentId,actor.userId,actor.role,actor.companyId,actor.branchId,actor.departmentId];
 const row=permission?(await nativePeoplePayrollReadAll<{allowed:boolean}>('people_payroll_rd_people_current_allowed_frag',binds,database,await assignmentReadSql("people_owner_scope",permission))).results[0]??null:(await nativePeoplePayrollReadAll<{allowed:boolean}>('people_payroll_rd_people_current_allowed',binds,database)).results[0]??null;
 if(!row?.allowed)throw new ApiError(403,"PEOPLE_ACCESS_CHANGED","Choose a current authorized People work role.");
 await runPpEffects(database,actor,[...workContextGuards(database,actor,key),...iamMutationGuards(database,actor,key),clearWorkflowCommandAssertions(database, key)]);
}
/** Full People readers use this base capability. Typed worker/learner and
 * organization contact readers retain their smaller owner contracts. */
export async function withPeoplePurchasedRead<Result>(actor:WorkContext,capability:Capability,run:(database:SqlDatabase,actor:WorkContext)=>Promise<Result>,permission?:string,provided?:SqlDatabase){
 const mode=await peoplePackageEnforcementMode(),database=provided??(await holdingResources(actor.holdingId)).write;
 if(mode==="disabled")return run(database,actor);
 await checkPurchasedCapability(database,mode,{companyId:actor.companyId,capability,purpose:"history"});await current(database,actor,`people-read:${randomUUID()}`,permission);
 const live=await loadIamAuthority(database,actor.companyId,actor.userId,actor.role,actor.authority?.sessionId);
 return run(database,{...actor,iam:{...live,permissions:live.permissions.filter(permission=>hasPermission(actor,permission)),grantablePermissions:live.grantablePermissions.filter(permission=>hasPermission(actor,permission))}});
}
/** The original owner still prepares every version/organization/independence,
 * money, receipt/audit/outbox effect on this same Holding transaction. */
export async function withPeoplePurchasedCommand<Result>(actor:WorkContext,command:Command,run:(database:SqlDatabase)=>Promise<Result>,providedOwner?:SqlDatabase){
 const mode=await peoplePackageEnforcementMode();if(mode==="disabled")return run(providedOwner??(await holdingResources(actor.holdingId)).write);
 const owner=(await holdingResources(actor.holdingId)).write;
 const execute=async(database:SqlDatabase)=>{
  const composition=compositions.get(database);if(!composition||composition.companyId&&composition.companyId!==actor.companyId)throw new ApiError(503,"PEOPLE_COMPOSITION_REQUIRED","People requires the complete owned Holding transaction.");
  await database.batch(companyPurchaseReadLocks(database,actor.companyId));
  const replay=await commandReceiptPrior(database,command.key,command.operation,actor.userId,actor.companyId);
  const scope={companyId:actor.companyId,capability:command.capability,purpose:replay?"history" as const:command.purpose},key=`people-purchase:${randomUUID()}`,boundary=(await primePurchaseBoundary(database,mode,key,scope))!;
  const before=command.target?await source(database,command.target):null;
  if(command.target&&(!before||before.company_id!==actor.companyId))throw new ApiError(404,"PEOPLE_SOURCE_NOT_FOUND","The People source was not found in this Company.");
  await checkPurchasedCapability(database,mode,scope);await runPurchaseBoundary(database, boundary.before);await current(database,actor,key,command.permission);
  const result=await withPpCallerUnit(database,true,()=>run(database)),created=command.resultKind&&result&&typeof result==="object"&&"id" in result?{kind:command.resultKind,id:String(result.id)}:null,target=command.target??created,expected=before??(target?await source(database,target):null),createdSource=created?await source(database,created):null;
  if(target&&(!expected||expected.company_id!==actor.companyId)||created&&(!createdSource||createdSource.company_id!==actor.companyId||before?.person_id&&createdSource.person_id!==before.person_id||before?.engagement_id&&createdSource.engagement_id!==before.engagement_id))throw new ApiError(409,"PEOPLE_SOURCE_CHANGED","The People source or Company changed.");
  const check=async()=>{
   await current(database,actor,key,command.permission);
   if(target){const after=await source(database,target);if(JSON.stringify(expected)!==JSON.stringify(after))throw new ApiError(409,"PEOPLE_SOURCE_CHANGED","The original People owner identity changed.");}
   if(created&&JSON.stringify(createdSource)!==JSON.stringify(await source(database,created)))throw new ApiError(409,"PEOPLE_SOURCE_CHANGED","The created People record changed its original owner.");
   const observed=await runPpEffects(database,actor,[...boundary.after,clearWorkflowCommandAssertions(database, key)]);boundary.observe?.(observed);
  };
  await check();composition.checks.push(check);return result;
 };
 if(providedOwner&&!isTransactionalSqlDatabase(providedOwner)){
  const ownership=owner as SqlDatabase&{assertActiveTransaction?:(database:SqlDatabase)=>void};if(!ownership.assertActiveTransaction)throw new ApiError(503,"TRANSACTION_OWNERSHIP_REQUIRED","People requires an active owned Holding transaction.");ownership.assertActiveTransaction(providedOwner);return execute(providedOwner);
 }
 return ownedPeopleTransaction(owner,actor,mode,execute);
}
async function ownedPeopleTransaction<Result>(owner:SqlDatabase,actor:WorkContext|undefined,mode:PackageEnforcementMode,run:(database:SqlDatabase)=>Promise<Result>){
 if(!isTransactionalSqlDatabase(owner))throw new ApiError(503,"PEOPLE_TRANSACTION_REQUIRED","People requires its owned Holding transaction.");
 try{return await owner.transaction(async database=>{
  if(mode==="disabled")return run(database);
  const composition={companyId:actor?.companyId,checks:[] as (()=>Promise<void>)[]};compositions.set(database,composition);
  try{await database.batch(actor?companyPurchaseReadLocks(database,actor.companyId):holdingPurchaseReadLocks(database));const result=await run(database);await flushFinanceDeferredEffects(database);for(const check of composition.checks)await check();return result;}finally{compositions.delete(database);}
 });}catch(error){throw purchaseCommandFailure(error)??financialConstraintError(error)??error;}
}
/** Organization's complete draft transaction owns its original atomic group;
 * a nested lifecycle cancellation registers its final checks on that owner. */
export async function peopleOwnerTransaction<Result>(owner:SqlDatabase,actor:WorkContext|undefined,run:(database:SqlDatabase)=>Promise<Result>){return ownedPeopleTransaction(owner,actor,await peoplePackageEnforcementMode(),run);}
/** Mixed overview counts must not preload private Payroll without its add-on. */
export async function peopleOverviewPurchases(database:SqlDatabase,actor:WorkContext){return readPurchasedAccesses(database,await peoplePackageEnforcementMode(),actor.companyId,["people.directory","people.lifecycle","people.payroll","people.expenses"]);}

/** Minimal request-local controls only; no grant, authority or private source
 * snapshots are serialized into browser props. Owner permissions still apply. */
export async function peoplePurchaseControls(actor:WorkContext,provided?:SqlDatabase):Promise<import("@erpx/people-payroll-ui/lib/purchase-controls").PeoplePurchaseControls>{
 const mode=await peoplePackageEnforcementMode(),database=provided??(await holdingResources(actor.holdingId)).write;
 if(mode!=="disabled")await current(database,actor,`people-controls:${randomUUID()}`);
 const access=await readPurchasedAccesses(database,mode,actor.companyId,["people.directory","people.lifecycle","foundation.identity"]),minimal=(capability:string)=>{const {newWork,settleExisting,history,revision}=access[capability];return {newWork,settleExisting,history,revision};};
 return {directory:minimal("people.directory"),lifecycle:minimal("people.lifecycle"),identity:minimal("foundation.identity")};
}

export {current as requirePeopleCurrentAuthority};

/** Calendar's original task owner retains its receipt, notifications, complete
 * clearance/evidence effects and deferred constraints in this same unit. */
export async function withPeoplePreparationTransaction<Result>(owner:SqlDatabase,actor:WorkContext,input:{id:string;action:"task.plan"|"task.complete"},key:string,run:(database:SqlDatabase)=>Promise<Result>){
 return peopleOwnerTransaction(owner,actor,async database=>{
  if(await peoplePackageEnforcementMode()==="disabled")return run(database);
  const task=(await nativePeoplePayrollReadAll<{case_id:string|null;clearance_type:import("@erpx/people-payroll-ui/lib/retirement").ClearanceKind|null;privileged:boolean}>('people_payroll_rd_people_preparation_task',[input.id,actor.companyId],database)).results[0];
  if(!task)throw new ApiError(404,"PEOPLE_SOURCE_NOT_FOUND","The original preparation task was not found in this Company.");
  const {clearancePermissions}=await import("@erpx/people-payroll-ui/lib/retirement");
  const permission=task.clearance_type?(input.action==="task.plan"&&hasPermission(actor,"people.manage")?"people.manage":clearancePermissions[task.clearance_type]??undefined):task.privileged||input.action==="task.plan"&&!hasPermission(actor,"organization.manage")?"iam.directory.manage":input.action==="task.plan"?"organization.manage":hasPermission(actor,"iam.directory.manage")?"iam.directory.manage":undefined;
  return withPeoplePurchasedCommand(actor,{key,operation:`calendar.${input.action}`,capability:task.case_id?"people.lifecycle":"foundation.identity",purpose:"settle-existing",permission,target:{kind:input.action==="task.plan"?"preparation-plan":"preparation-complete",id:input.id}},run,database);
 });
}
