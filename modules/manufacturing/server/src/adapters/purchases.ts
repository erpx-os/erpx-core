import "server-only";
import {randomUUID} from "node:crypto";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {iamMutationGuards} from "@erpx/identity-access-server/public/iam-store";
import {workContextGuards,financialConstraintError} from '@erpx/workflow-server/public/command-guards';
import {clearWorkflowCommandAssertions} from "@erpx/workflow-server/public/command-assertion-effects";
import {isNativeWorkflowWrite} from "@erpx/workflow-server/public/native-workflow-evidence";
import {readPurchasedAccesses, checkPurchasedCapability, companyPurchaseReadLocks, primePurchaseBoundary, purchaseCommandFailure} from "@erpx/commercial-server/public/purchase-boundary-client";
import {manufacturingPackageEnforcementMode} from "@erpx/commercial-server/public/development-package-enforcement";
import type {CapabilityPurpose} from "@erpx/commercial-server/public/rules/packages";
import {flushFinanceDeferredEffects} from "@erpx/finance-server/public/finance-transactions";
import {isTransactionalSqlDatabase,type SqlDatabase,type SqlResult,type SqlStatement} from "@erpx/platform-runtime-server/public/runtime/types";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {planningPurchaseSourceReadLocks} from "@erpx/planning-server/public/purchase-sources";
import {manufacturingCommerceSourceReadLocks} from "@erpx/commerce-server/public/manufacturing-purchase-sources";
import {manufacturingLockStatement,nativeManufacturingReadFirst,nativeManufacturingReadAll,planLockEffects} from "./native-manufacturing-read";
export type ManufacturingPurchaseControls={newWork:boolean;settleExisting:boolean;history:boolean;revision:string};
/** Execute one owner-unit effect list in order on the caller transaction.
 * Native assertion markers resolve through the typed Rust plan on this same
 * connection (never HTTP as an atomic-guard substitute), runnable owner
 * effects run in place, and only real statements share one batch. The fixed
 * lock order never reverses: receipt replay/lock, doc row lock, stock/lot,
 * quality hold, finance journal, outbox. */
async function runOwnerUnitEffects(database:SqlDatabase,companyId:string,key:string,effects:readonly SqlStatement[],actor?:Readonly<{userId:string;assignmentId:string}>):Promise<SqlResult[]>{
 const observed:SqlResult[]=[];
 let pending:SqlStatement[]=[];
 const flush=async()=>{if(!pending.length)return;const batch=pending;pending=[];observed.push(...await database.batch(batch));};
 for(const effect of effects){
 if(isNativeWorkflowWrite(effect)){await flush();await effect.withContext({db:database,companyId,userId:actor?.userId,assignmentId:actor?.assignmentId,key,now:Date.now()}).run();continue;}
 const candidate=effect as SqlStatement&{sql?:unknown};
 if(typeof candidate.run==="function"&&typeof candidate.sql!=="string"){await flush();observed.push(await candidate.run());continue;}
 pending.push(effect);
 }
 await flush();
 return observed;
}
export type ManufacturingPurchaseTarget={kind:"specification"|"scenario"|"recommendation"|"order"|"resource"|"accounting";id:string};
/** Owner source snapshot for one Manufacturing purchase check. Writer commands
 * hold ROW SHARE (never SHARE/SHARE ROW EXCLUSIVE): the same unit flushes
 * native owner writes (planning recommendation review + manufacturing order
 * create) on a separate binary connection, and a self-conflicting table lock
 * would block the native flush behind this transaction until it times out.
 * Row locks, serializable snapshots and the before/after witness assertions
 * still serialize concurrent commands. Planning tables are locked here with
 * ROW SHARE directly (rather than planningPurchaseSourceReadLocks(writer))
 * because the planning helper only offers SHARE/SHARE ROW EXCLUSIVE, both of
 * which conflict with the native ROW EXCLUSIVE and would reintroduce the
 * 10s MANUFACTURING_OWNER_WRITE_UNAVAILABLE timeout. */
export function manufacturingPurchaseSourceReadLocks(database:SqlDatabase,writer=false){if(!writer)return [...planningPurchaseSourceReadLocks(database,false),...manufacturingCommerceSourceReadLocks(database),manufacturingLockStatement("manufacturing_lock_sources",[],database)];return [manufacturingLockStatement("manufacturing_lock_planning_sources_row_share",[],database),...manufacturingCommerceSourceReadLocks(database),manufacturingLockStatement("manufacturing_lock_sources_row_share",[],database)];}
async function current(database:SqlDatabase,actor:WorkContext,key:string,permission:string,module?:"planning"|"manufacturing"){
 if(module&&!actor.modules.includes(module))throw new ApiError(403,"MANUFACTURING_ACCESS_CHANGED","Choose a current original production assignment.");
 for(const required of new Set([permission,...(module&&permission==="records.review"?["records.write"]:[])])){
 if(!hasPermission(actor,required))throw new ApiError(403,"MANUFACTURING_ACCESS_CHANGED","Choose a current original production assignment.");
 const kind=required==="records.read"?"purchase-assignment-read":required==="records.write"?"purchase-assignment-write":required==="records.review"?"purchase-assignment-review":null;if(!kind)throw new ApiError(503,"MANUFACTURING_READ_PLAN_INVALID","Review the Manufacturing owner read plan.");const row=await nativeManufacturingReadFirst<{allowed:boolean}>(kind,{assignmentId:actor.assignmentId,userId:actor.userId,role:actor.role,companyId:actor.companyId,branchId:actor.branchId??undefined,departmentId:actor.departmentId??undefined},database);
 if(!row?.allowed)throw new ApiError(403,"MANUFACTURING_ACCESS_CHANGED","The original production assignment is no longer current.");}
 if(module){const selection=await nativeManufacturingReadFirst<{allowed:boolean}>("production-module-current",{module,assignmentId:actor.assignmentId},database);if(!selection?.allowed)throw new ApiError(403,"MANUFACTURING_ACCESS_CHANGED","The current assignment no longer selects the original production module.");}
 await runOwnerUnitEffects(database,actor.companyId,key,[...workContextGuards(database,actor,key),...iamMutationGuards(database,actor,key),clearWorkflowCommandAssertions(database,key)],actor);
}
async function source(database:SqlDatabase,actor:WorkContext,target:ManufacturingPurchaseTarget){const kind=target.kind==="specification"?"purchase-source-specification":target.kind==="scenario"?"purchase-source-scenario":target.kind==="recommendation"?"purchase-source-recommendation":target.kind==="order"?"purchase-source-order":target.kind==="resource"?"purchase-source-resource":"purchase-source-accounting";const row=await nativeManufacturingReadFirst<{id:string;advanced:boolean;witness:string}>(kind,{id:target.id,companyId:actor.companyId,branchId:actor.branchId??undefined},database);if(!row)throw new ApiError(404,"PRODUCTION_SOURCE_NOT_FOUND","The original production source is unavailable in this workspace.");return row;}
function base(kind:ManufacturingPurchaseTarget["kind"]){return kind==="specification"?["manufacturing.bom"]:kind==="accounting"?["manufacturing.costs","finance.production-costing"]:kind==="order"?["manufacturing.execution"]:["planning.basic"];}
export async function manufacturingSourceAccess(database:SqlDatabase,actor:WorkContext,input:{target?:ManufacturingPurchaseTarget;capabilities?:readonly string[];module?:"planning"|"manufacturing"}={}):Promise<ManufacturingPurchaseControls|undefined>{
 const mode=await manufacturingPackageEnforcementMode();if(mode==="disabled")return undefined;
 await current(database,actor,`production-read:${randomUUID()}`,"records.read",input.module??(input.target?.kind==="order"||input.target?.kind==="specification"?"manufacturing":"planning"));
 // Read paths only need the source witness to decide the advanced-MRP scope.
 // A file bind bumps the owner record version inside its command transaction;
 // the derived source view can therefore drop the row for one freshness read
 // while the command guard remains authoritative. Never turn that transient
 // view miss into a 404 on a purchase read: fall back to the base capabilities
 // and let readPurchasedAccesses fail closed on the actual package grants. The
 // command path (withManufacturingPurchasedCommand) keeps source() strict.
 let actual:Awaited<ReturnType<typeof source>>|null=null;
 if(input.target){try{actual=await source(database,actor,input.target);}catch(error){if(!(error instanceof ApiError&&error.code==="PRODUCTION_SOURCE_NOT_FOUND"))throw error;}}
 const capabilities=[...new Set([...(input.capabilities??base(input.target?.kind??"order")),...(actual?.advanced?["planning.advanced-mrp"]:[])])],access=await readPurchasedAccesses(database,mode,actor.companyId,capabilities);
 return {newWork:capabilities.every(capability=>access[capability].newWork),settleExisting:capabilities.every(capability=>access[capability].settleExisting),history:capabilities.every(capability=>access[capability].history),revision:capabilities.map(capability=>access[capability].revision).join(":")};
}
export async function requireManufacturingPurchasedRead(database:SqlDatabase,actor:WorkContext,input:Parameters<typeof manufacturingSourceAccess>[2]={}){const access=await manufacturingSourceAccess(database,actor,input);if(access&&!access.history)throw new ApiError(403,"PACKAGE_REQUIRED","The original production capability or retained history is required.");return access;}
export async function withManufacturingPurchasedCommand<Result>(owner:SqlDatabase,actor:WorkContext,command:{key:string;operation:string;target:ManufacturingPurchaseTarget;purpose:CapabilityPurpose;permission:string;module?:"planning"|"manufacturing";capabilities?:readonly string[];existing?:boolean;sources?:readonly ManufacturingPurchaseTarget[];advanced?:boolean},run:(database:SqlDatabase)=>Promise<Result>){
 const mode=await manufacturingPackageEnforcementMode();if(mode==="disabled")return run(owner);if(!isTransactionalSqlDatabase(owner))throw new ApiError(503,"PRODUCTION_TRANSACTION_REQUIRED","Production requires its original owned Holding transaction.");
 try{return await owner.transaction(async database=>{
 const locks=companyPurchaseReadLocks(database,actor.companyId);await database.batch(await planLockEffects([locks[0],...manufacturingPurchaseSourceReadLocks(database,true),...locks.slice(1)]));const key=`production-purchase:${randomUUID()}`;await current(database,actor,key,command.permission,command.module);
 const replay=await nativeManufacturingReadFirst("command-receipt",{commandId:command.key,operation:command.operation,recordId:command.target.id,actorId:actor.userId,companyId:actor.companyId},database),purpose=replay?"history" as const:command.purpose,before=command.existing||replay?await source(database,actor,command.target):null;
 const sources=await Promise.all((command.sources??[]).map(async target=>({target,value:await source(database,actor,target)}))),advanced=before?.advanced||sources.some(item=>item.value.advanced)||command.advanced,
 capabilities=[...new Set([...(command.capabilities??base(command.target.kind)),...(advanced?["planning.advanced-mrp"]:[])])],scopes=capabilities.map(capability=>({companyId:actor.companyId,capability,purpose})),boundaries=await Promise.all(scopes.map(async (scope,index)=>({key:`${key}:${index}`,boundary:(await primePurchaseBoundary(database,mode,`${key}:${index}`,scope))!})));
 for(const scope of scopes)await checkPurchasedCapability(database,mode,scope);await runOwnerUnitEffects(database,actor.companyId,key,boundaries.flatMap(item=>item.boundary.before),actor);const result=await run(database);await flushFinanceDeferredEffects(database);
 if(!replay&&purpose==="new-work"&&(command.target.kind==="scenario"||command.target.kind==="recommendation")){const actual=await nativeManufacturingReadFirst(command.target.kind==="scenario"?"purchase-approved-scenario":"purchase-approved-recommendation",{id:command.target.id,companyId:actor.companyId},database);if(!actual)throw new ApiError(409,"PRODUCTION_SOURCE_CHANGED","The original approved specification changed before production release.");}
 const after=await source(database,actor,command.target);if(before&&after.witness!==before.witness||advanced&&!after.advanced&&command.target.kind!=="resource"&&command.target.kind!=="accounting")throw new ApiError(409,"PRODUCTION_SOURCE_CHANGED","The original production source changed before commit.");
 for(const item of sources){if((await source(database,actor,item.target)).witness!==item.value.witness)throw new ApiError(409,"PRODUCTION_SOURCE_CHANGED","The captured production source changed before commit.");}
 await current(database,actor,key,command.permission,command.module);const observed=await runOwnerUnitEffects(database,actor.companyId,key,boundaries.flatMap(item=>[...item.boundary.after,clearWorkflowCommandAssertions(database,item.key)]),actor);boundaries[0]?.boundary.observe?.(observed);return result;
 });}catch(error){throw purchaseCommandFailure(error)??financialConstraintError(error)??error;}
}

/** One current Company purchase snapshot and one native identity query serve an
 * entire owner landing/queue. The number of IAM/grant reads never grows with
 * the number of production rows. No source witness leaves this reader. */
export async function manufacturingWorkspacePurchases(database:SqlDatabase,actor:WorkContext,module:"planning"|"manufacturing"){
 const mode=await manufacturingPackageEnforcementMode();if(mode==="disabled")return undefined;
 await current(database,actor,`production-workspace-read:${randomUUID()}`,"records.read",module);
 const access=await readPurchasedAccesses(database,mode,actor.companyId,["manufacturing.bom","manufacturing.execution","planning.basic","planning.advanced-mrp"]);
 const controls=(capabilities:readonly string[]):ManufacturingPurchaseControls=>({newWork:capabilities.every(capability=>access[capability].newWork),settleExisting:capabilities.every(capability=>access[capability].settleExisting),history:capabilities.every(capability=>access[capability].history),revision:access[capabilities[0]].revision});
 const purchase=controls([module==="planning"?"planning.basic":"manufacturing.execution"]),advancedPurchase=controls(["planning.basic","planning.advanced-mrp"]),recordPurchases:Record<string,ManufacturingPurchaseControls>={};
 if(purchase.history){const native=await nativeManufacturingReadAll<{id:string;capability:string;advanced:boolean}>("purchase-workspace-records",{companyId:actor.companyId,branchId:actor.branchId??undefined},database);for(const row of native.results)recordPurchases[row.id]=controls([row.capability,...(row.advanced?["planning.advanced-mrp"]:[])]);}
 return {purchase,advancedPurchase,recordPurchases};
}
