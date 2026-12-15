import {PostgresDatabase} from '@erpx/platform-runtime-server/public/runtime/postgres';
import {serviceInitialPhysicalStockCountMarked,serviceCountPersistedMarker,serviceInitialPhysicalStockCapabilities,requireServiceInitialPhysicalStockHistory} from '@erpx/inventory-server/adapters/service-initial-physical-stock-count-source';
import {posInitialPhysicalStockCountMarked,posInitialPhysicalStockCapabilities,requirePosInitialPhysicalStockHistory,withPosInitialPhysicalStockCountUnit} from '@erpx/inventory-server/adapters/pos-initial-physical-stock-count-source';
import {manufacturingInitialPhysicalStockCountMarked,manufacturingInitialPhysicalStockCapabilities,requireManufacturingInitialPhysicalStockHistory,withManufacturingInitialPhysicalStockCountUnit} from '@erpx/inventory-server/adapters/manufacturing-initial-physical-stock-count-source';
import "server-only";
import {initialPhysicalStockCountMarked,initialPhysicalStockCapabilities,requireInitialPhysicalStockHistory,withInitialPhysicalStockCountUnit} from "@erpx/inventory-server/adapters/initial-physical-stock-count-source";
import {qualityDisposalCountSource} from "@erpx/inventory-server/adapters/quality-count-purchases";
import {purchaseReplayExists} from './native-replay-probe';
import {countStatus} from './native-count-status';
import {qualityPurchaseSourceReadLocks} from "@erpx/quality-server/public/purchase-sources";
import {randomUUID} from "node:crypto";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import type {FlowView} from "@erpx/platform-shared-ui/lib/flow";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {policyRead} from "@erpx/identity-access-server/public/iam-read-snapshot";
import {iamMutationGuards} from "@erpx/identity-access-server/public/iam-store";
import {workContextGuards,financialConstraintError} from '@erpx/workflow-server/public/command-guards';
import {checkPurchasedCapability, readPurchasedAccesses, companyPurchaseReadLocks, primePurchaseBoundary, runPurchaseBoundary, purchaseCommandFailure} from "@erpx/commercial-server/public/purchase-boundary-client";
import {commercePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import type {CapabilityPurpose} from "@erpx/commercial-server/public/rules/packages";
import {flushFinanceDeferredEffects} from "@erpx/finance-server/public/finance-transactions";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {isTransactionalSqlDatabase,type SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeInventoryReadFirst} from './native-inventory-read';
import {holdingResources} from "../../../../../platform/runtime/server/src/public/runtime";
import {clearWorkflowCommandAssertions} from "@erpx/workflow-server/public/command-assertion-effects";
import {executeWithNativeEffects} from '@erpx/workflow-server/public/native-workflow-evidence';

type Actor=Pick<WorkContext,"userId"|"assignmentId"|"role"|"companyId"|"branchId"|"departmentId"|"authority"|"iam">;
type Source={id:string;company_id:string;branch_id:string|null;warehouse_id:string};
async function source(database:SqlDatabase,actor:Actor,id:string){
 const row=await nativeInventoryReadFirst<Source>('inventory_rd_count_source_row',[id,actor.companyId,actor.branchId,actor.branchId],database);
 if(!row)throw new ApiError(404,"COUNT_NOT_FOUND","Stock count not found in this workspace.");
 return row;
}
async function current(database:SqlDatabase,actor:Actor,key:string,permission:string){
 if(actor.departmentId||!hasPermission(actor,permission))throw new ApiError(403,"COUNT_ACCESS_CHANGED","Choose a current inventory assignment.");
 const assignment=await nativeInventoryReadFirst<{allowed:boolean}>('inventory_rd_count_scope_allowed',[actor.assignmentId,actor.userId,actor.role,permission,actor.companyId,actor.branchId],database);
 if(!assignment?.allowed)throw new ApiError(403,"COUNT_ACCESS_CHANGED","Choose a current inventory assignment.");
 await executeWithNativeEffects(database,[...workContextGuards(database,actor,key),...iamMutationGuards(database,actor,key),clearWorkflowCommandAssertions(database, key)],{db:database,companyId:actor.companyId,key,now:Date.now()});
}

/** Count management is supply.counts; shared Stock posting/reservation facts
 * consumed by POS, Hotel, Sales or Manufacturing do not acquire this gate. */
export function countSourceAccess(database: SqlDatabase, actor: Actor, id?: string) {
  const key = JSON.stringify(["inventory-count-source-access", actor.companyId, actor.userId,
    actor.assignmentId, actor.role, actor.branchId, actor.departmentId,
    actor.authority?.revision, actor.authority?.assignmentVersion, id]);
  return policyRead(database, key, () => readCountSourceAccess(database, actor, id));
}

async function readCountSourceAccess(database:SqlDatabase,actor:Actor,id?:string){
 if(id&&await serviceInitialPhysicalStockCountMarked(database,id)){await requireServiceInitialPhysicalStockHistory(database,actor as WorkContext,id);const all=await readPurchasedAccesses(database,'enforced',actor.companyId,serviceInitialPhysicalStockCapabilities);return {newWork:serviceInitialPhysicalStockCapabilities.every(cap=>all[cap].newWork),settleExisting:serviceInitialPhysicalStockCapabilities.every(cap=>all[cap].settleExisting),history:true,revision:all[serviceInitialPhysicalStockCapabilities[0]].revision};}
 if(id&&await posInitialPhysicalStockCountMarked(database,id)){await requirePosInitialPhysicalStockHistory(database,actor as WorkContext,id);const all=await readPurchasedAccesses(database,'enforced',actor.companyId,posInitialPhysicalStockCapabilities);return {newWork:posInitialPhysicalStockCapabilities.every(cap=>all[cap].newWork),settleExisting:posInitialPhysicalStockCapabilities.every(cap=>all[cap].settleExisting),history:true,revision:all[posInitialPhysicalStockCapabilities[0]].revision};}
 if(id&&await manufacturingInitialPhysicalStockCountMarked(database,id)){
  await requireManufacturingInitialPhysicalStockHistory(database,actor as WorkContext,id);
  const all=await readPurchasedAccesses(database,'enforced',actor.companyId,manufacturingInitialPhysicalStockCapabilities);
  return {newWork:manufacturingInitialPhysicalStockCapabilities.every(cap=>all[cap].newWork),settleExisting:manufacturingInitialPhysicalStockCapabilities.every(cap=>all[cap].settleExisting),history:true,revision:all[manufacturingInitialPhysicalStockCapabilities[0]].revision};
 }

 if(id&&await initialPhysicalStockCountMarked(database,id)){
  await requireInitialPhysicalStockHistory(database,actor as WorkContext,id);
  const all=await readPurchasedAccesses(database,'enforced',actor.companyId,initialPhysicalStockCapabilities);
  return {newWork:initialPhysicalStockCapabilities.every(cap=>all[cap].newWork),settleExisting:initialPhysicalStockCapabilities.every(cap=>all[cap].settleExisting),history:true,revision:all[initialPhysicalStockCapabilities[0]].revision};
 }
 const mode=await commercePackageEnforcementMode();if(mode==="disabled")return undefined;
 await current(database,actor,`count-read:${randomUUID()}`,"inventory.read");
 const quality=id?await qualityDisposalCountSource(database,actor,id):null,all=await readPurchasedAccesses(database,mode,actor.companyId,["supply.counts",...(quality?.capabilities??[])]),access=all["supply.counts"];
 return {newWork:access.newWork,settleExisting:access.settleExisting||!!quality&&quality.capabilities.every(capability=>all[capability].settleExisting),history:access.history||!!quality&&quality.capabilities.every(capability=>all[capability].history),revision:access.revision};
}
export async function countPurchaseControls(actor:WorkContext,id?:string){return countSourceAccess((await holdingResources(actor.holdingId)).write,actor,id);}
export async function requireCountPurchasedRead(database:SqlDatabase,actor:Actor,id?:string){
 const access=await countSourceAccess(database,actor,id);
 if(access&&!access.history)throw new ApiError(403,"PACKAGE_REQUIRED","Stock counts require the Supply purchase or retained history.");
 if(access&&id)await source(database,actor,id);
 return access;
}
export async function countDocumentFlow(database:SqlDatabase,actor:Actor,view:FlowView){
 const access=await requireCountPurchasedRead(database,actor,view.recordId);
 const canAct=!access||(view.state==="draft"||view.state==="rejected"?access.newWork:access.settleExisting);
 return canAct?view:{...view,canAct:false,canManage:false};
}

/** The original count, evidence, quantity/valuation, independent review and
 * receipt effects remain inside their complete Holding transaction. */
export async function withCountPurchasedCommand<Result>(owner:SqlDatabase,actor:Actor,
 command:{key:string;operation:string;id:string;purpose:CapabilityPurpose;permission:string;financial?:boolean;existing?:boolean;flowStep?:string;saveDefault?:boolean},run:(database:SqlDatabase)=>Promise<Result>){
 const work=actor as WorkContext;
 if(!work.holdingId)throw new ApiError(503,'COUNT_TRANSACTION_REQUIRED','Stock counts require the owned Holding transaction.');
 const guardedRun=async(database:SqlDatabase)=>{
  const {write}=await holdingResources(work.holdingId);if(!(write instanceof PostgresDatabase))throw new ApiError(503,'COUNT_TRANSACTION_REQUIRED','Stock counts require the owned Holding transaction.');write.assertActiveTransaction(database);
  if(await serviceCountPersistedMarker(database,command.id))throw new ApiError(404,'COUNT_NOT_FOUND','Stock count not found in this workspace.');
  return run(database);
 };
 if(await serviceCountPersistedMarker(owner,command.id))throw new ApiError(404,'COUNT_NOT_FOUND','Stock count not found in this workspace.');
 if(await posInitialPhysicalStockCountMarked(owner,command.id))return withPosInitialPhysicalStockCountUnit(owner,actor as WorkContext,{...command,id:command.id},async database=>{if(['inventory.count.create','inventory.count.update'].includes(command.operation)||command.saveDefault)await checkPurchasedCapability(database,'enforced',{companyId:actor.companyId,capability:'supply.counts',purpose:'new-work'});return guardedRun(database);});
 if(await manufacturingInitialPhysicalStockCountMarked(owner,command.id))return withManufacturingInitialPhysicalStockCountUnit(owner,actor as WorkContext,{...command,id:command.id},async database=>{
  if(['inventory.count.create','inventory.count.update'].includes(command.operation)||command.saveDefault)await checkPurchasedCapability(database,'enforced',{companyId:actor.companyId,capability:'supply.counts',purpose:'new-work'});
  return guardedRun(database);
 });
 // Shape detection authorizes nothing. The strict original-source unit repeats
 // actual scope/current authority and native source after query-free leases.
 if(await initialPhysicalStockCountMarked(owner,command.id))return withInitialPhysicalStockCountUnit(owner,actor as WorkContext,{...command,id:command.id},async database=>{
  if(['inventory.count.create','inventory.count.update'].includes(command.operation)||command.saveDefault)await checkPurchasedCapability(database,'enforced',{companyId:actor.companyId,capability:'supply.counts',purpose:'new-work'});
  return guardedRun(database);
 });
 const mode=await commercePackageEnforcementMode();if(mode==="disabled")return isTransactionalSqlDatabase(owner)?owner.transaction(guardedRun):guardedRun(owner);
 if(!isTransactionalSqlDatabase(owner))throw new ApiError(503,"COUNT_TRANSACTION_REQUIRED","Stock counts require the owned Holding transaction.");
 try{return await owner.transaction(async database=>{
  const purchaseLocks=companyPurchaseReadLocks(database,actor.companyId);
  await database.batch(command.existing?[purchaseLocks[0],...(await qualityPurchaseSourceReadLocks(database)),...purchaseLocks.slice(1)]:purchaseLocks);
  const replay=await purchaseReplayExists(database,command.key,command.operation,command.id,actor.userId,actor.companyId);
  const before=command.existing||replay?await source(database,actor,command.id):null;
  const flow=command.flowStep?await countStatus(database,command.id,actor.companyId):null;
  const flowNewWork=command.flowStep&&(command.saveDefault||["draft","rejected"].includes(flow?.status??"")||command.flowStep==="draft");
  const purpose=replay?"history" as const:flowNewWork?"new-work" as const:command.purpose;
  const quality=before&&purpose!=="new-work"?await qualityDisposalCountSource(database,actor,command.id):null;
  const baseAccess=quality?await readPurchasedAccesses(database,mode,actor.companyId,["supply.counts"]):null;
  const included=quality&&baseAccess?.["supply.counts"].codes[purpose]!=="GRANTED"?quality:null;
  const scopes=[...(included?.capabilities??["supply.counts"]).map(capability=>({companyId:actor.companyId,capability,purpose})),...(command.financial?[{companyId:actor.companyId,capability:included?.financeCapability??"finance.inventory-valuation",purpose}]:[])];
  const key=`count-purchase:${randomUUID()}`,boundaries=await Promise.all(scopes.map(async (scope,index)=>({key:`${key}:${index}`,boundary:(await primePurchaseBoundary(database,mode,`${key}:${index}`,scope))!})));
  for(const scope of scopes)await checkPurchasedCapability(database,mode,scope);
  await current(database,actor,key,command.permission);
  await runPurchaseBoundary(database,boundaries.flatMap(item=>item.boundary.before));
  const result=await guardedRun(database);
  await flushFinanceDeferredEffects(database);
  const after=await source(database,actor,command.id);
  if(before&&Object.keys(before).some(field=>before[field as keyof Source]!==after[field as keyof Source]))throw new ApiError(409,"COUNT_SOURCE_CHANGED","The original count workspace or warehouse changed.");
  if(included&&(await qualityDisposalCountSource(database,actor,command.id))?.witness!==included.witness)throw new ApiError(409,"COUNT_SOURCE_CHANGED","The actual retained Quality disposal source changed.");
  await current(database,actor,key,command.permission);
  const observations=await runPurchaseBoundary(database,boundaries.flatMap(item=>[...item.boundary.after,clearWorkflowCommandAssertions(database, item.key)]));
  boundaries[0]?.boundary.observe?.(observations);return result;
 });}catch(error){throw purchaseCommandFailure(error)??financialConstraintError(error)??error;}
}
