import {executeWithNativeEffects} from '@erpx/workflow-server/public/native-workflow-evidence';
import "server-only";
import {nativeInventoryReadFirst} from './native-inventory-read';
import {purchaseReplayExists} from './native-replay-probe';
import {transferStatus} from './native-scoped-field';
import {randomUUID} from "node:crypto";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import type {FlowView} from "@erpx/platform-shared-ui/lib/flow";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {iamMutationGuards} from "@erpx/identity-access-server/public/iam-store";
import {workContextGuards,financialConstraintError} from '@erpx/workflow-server/public/command-guards';
import {checkPurchasedCapability, readPurchasedAccesses, companyPurchaseReadLocks, primePurchaseBoundary, runPurchaseBoundary, purchaseCommandFailure} from "@erpx/commercial-server/public/purchase-boundary-client";
import {commercePackageEnforcementMode} from "@erpx/commercial-server/public/development-package-enforcement";
import type {CapabilityPurpose} from "@erpx/commercial-server/public/rules/packages";
import {flushFinanceDeferredEffects} from "@erpx/finance-server/public/finance-transactions";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {isTransactionalSqlDatabase,type SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {holdingResources} from "../../../../../platform/runtime/server/src/public/runtime";
import {inventoryTransferSources} from "@erpx/commerce-server/public/inventory-transfers-sources";
import {inventoryTransitSources} from "@erpx/commerce-server/public/inventory-transit-sources";
import {clearWorkflowCommandAssertions} from "@erpx/workflow-server/public/command-assertion-effects";

type Actor=Pick<WorkContext,"userId"|"assignmentId"|"role"|"companyId"|"branchId"|"departmentId"|"authority"|"iam">;
export type TransferPurchaseTarget={kind:"transfer"|"transit";id:string};
type Source={id:string;company_id:string;source_branch_id:string;target_branch_id:string;source_warehouse_id:string;target_warehouse_id:string;transfer_id?:string;chart_id?:string;inventory_account_id?:string;currency?:string;source_warehouse_version?:number;target_warehouse_version?:number};
async function transferPurchaseSource(database:SqlDatabase,actor:Actor,target:TransferPurchaseTarget){
 const kind=target.kind==="transfer"?'inventory_rd_transfer_purchase_source':'inventory_rd_transit_purchase_source';
 const row=await nativeInventoryReadFirst<Source>(kind,[target.id,actor.companyId,actor.branchId,actor.branchId,actor.branchId],database);
 if(!row)throw new ApiError(404,target.kind==="transfer"?"TRANSFER_NOT_FOUND":"TRANSIT_NOT_FOUND","This warehouse movement is unavailable in the current workspace.");
 return row;
}
async function current(database:SqlDatabase,actor:Actor,key:string,permissions:readonly string[]){
 if(actor.departmentId)throw new ApiError(403,"TRANSFER_ACCESS_CHANGED","Choose a current inventory assignment.");
 for(const permission of new Set(["inventory.read",...permissions])){
  if(!hasPermission(actor,permission))throw new ApiError(403,"TRANSFER_ACCESS_CHANGED","Choose a current authorized warehouse assignment.");
  const assignment=await nativeInventoryReadFirst<{allowed:boolean}>('inventory_rd_transfer_scope_allowed',[actor.assignmentId,actor.userId,actor.role,permission,actor.companyId,actor.branchId],database,actor);
  if(!assignment?.allowed)throw new ApiError(403,"TRANSFER_ACCESS_CHANGED","The original warehouse assignment is no longer current.");
 }
 await executeWithNativeEffects(database, [...workContextGuards(database,actor,key),...iamMutationGuards(database,actor,key),clearWorkflowCommandAssertions(database, key)], {db:database,companyId:actor.companyId,key,now:Date.now()});
}
/** Supply management only. Shared stock facts used by POS, Hotel, Sales and
 * Manufacturing retain their named owner contracts. */
export async function transferSourceAccess(database:SqlDatabase,actor:Actor){
 const mode=await commercePackageEnforcementMode();if(mode==="disabled")return undefined;
 await current(database,actor,`transfer-read:${randomUUID()}`,[]);
 const access=await readPurchasedAccesses(database,mode,actor.companyId,["supply.transfers","finance.inventory-valuation"]),owner=access["supply.transfers"];
 return {newWork:owner.newWork,settleExisting:owner.settleExisting,history:owner.history,revision:owner.revision,lossSettleExisting:owner.settleExisting&&access["finance.inventory-valuation"].settleExisting};
}
export async function transferPurchaseControls(actor:WorkContext){return transferSourceAccess((await holdingResources(actor.holdingId)).write,actor);}
export async function requireTransferPurchasedRead(database:SqlDatabase,actor:Actor,target?:TransferPurchaseTarget){
 const access=await transferSourceAccess(database,actor);
 if(access&&!access.history)throw new ApiError(403,"PACKAGE_REQUIRED","Warehouse transfers require the Supply purchase or retained history.");
 if(access&&target)await transferPurchaseSource(database,actor,target);
 return access;
}
export async function transferDocumentFlow(database:SqlDatabase,actor:Actor,view:FlowView){
 const access=await requireTransferPurchasedRead(database,actor,{kind:"transfer",id:view.recordId});
 const canAct=!access||(["draft","rejected"].includes(view.state)?access.newWork:access.settleExisting);
 return canAct?view:{...view,canAct:false,canManage:false};
}
/** The original full owner reads, stock/evidence/journal effects and receipt
 * commit run inside one Holding transaction; final deferred effects are fenced. */
export async function withTransferPurchasedCommand<Result>(owner:SqlDatabase,actor:Actor,command:{key:string;operation:string;target:TransferPurchaseTarget;purpose:CapabilityPurpose;permissions:readonly string[];existing?:boolean;financial?:boolean;flowStep?:string;saveDefault?:boolean;warehousePolicy?:"both"|"source"|"target";refreshRoute?:boolean},run:(database:SqlDatabase)=>Promise<Result>){
 const mode=await commercePackageEnforcementMode();if(mode==="disabled")return run(owner);
 if(!isTransactionalSqlDatabase(owner))throw new ApiError(503,"TRANSFER_TRANSACTION_REQUIRED","Warehouse movement requires the original owned Holding transaction.");
 try{return await owner.transaction(async database=>{
  await database.batch(companyPurchaseReadLocks(database,actor.companyId));
  const replay=await purchaseReplayExists(database,command.key,command.operation,command.target.id,actor.userId,actor.companyId);
  const before=command.existing||replay?await transferPurchaseSource(database,actor,command.target):null;
  const flow=command.flowStep?await transferStatus(database,command.target.id,actor.companyId):null;
  const flowNew=command.flowStep&&(command.saveDefault||["draft","rejected"].includes(flow?.status??"")||command.flowStep==="draft");
  const purpose=replay?"history" as const:flowNew?"new-work" as const:command.purpose;
  const scopes=[{companyId:actor.companyId,capability:"supply.transfers",purpose},...(command.financial?[{companyId:actor.companyId,capability:"finance.inventory-valuation",purpose}]:[])];
  const key=`transfer-purchase:${randomUUID()}`,boundaries=await Promise.all(scopes.map(async (scope,index)=>({key:`${key}:${index}`,boundary:(await primePurchaseBoundary(database,mode,`${key}:${index}`,scope))!})));
  for(const scope of scopes)await checkPurchasedCapability(database,mode,scope);
  await current(database,actor,key,command.permissions);
  await runPurchaseBoundary(database,boundaries.flatMap(item=>item.boundary.before));
  const result=await run(database);
  await flushFinanceDeferredEffects(database);
  const after=await transferPurchaseSource(database,actor,command.target);
  if(before&&Object.keys(before).filter(field=>!field.endsWith("_warehouse_version") && !(command.refreshRoute && ["source_branch_id","target_branch_id"].includes(field))).some(field=>before[field as keyof Source]!==after[field as keyof Source]))throw new ApiError(409,"TRANSFER_SOURCE_CHANGED","The original source, target or custody ownership changed.");
  await current(database,actor,key,command.permissions);
  const locations=command.warehousePolicy==="both"?["source","target"] as const:command.warehousePolicy?[command.warehousePolicy]:[];
  const warehouseGuards=replay?[]:await Promise.all(locations.map(side=>command.target.kind==="transfer"
   ?inventoryTransferSources(database).guardWarehouseVersion(key,`final-${side}-warehouse`,after[`${side}_warehouse_id` as keyof Source]??null,actor.companyId,after[`${side}_branch_id` as keyof Source]??null,after[`${side}_warehouse_version` as keyof Source]??null)
   :inventoryTransitSources(database).guardActiveLocation(key,`final-${side}-warehouse`,after[`${side}_warehouse_id` as keyof Source]??null,actor.companyId,after[`${side}_branch_id` as keyof Source]??null)));
  const observations=await runPurchaseBoundary(database,[...warehouseGuards,...boundaries.flatMap(item=>[...item.boundary.after,clearWorkflowCommandAssertions(database, item.key)]),clearWorkflowCommandAssertions(database, key)]);
  boundaries[0]?.boundary.observe?.(observations);return result;
 });}catch(error){throw purchaseCommandFailure(error)??financialConstraintError(error)??error;}
}
