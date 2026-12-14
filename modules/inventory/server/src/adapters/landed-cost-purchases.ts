import {executeWithNativeEffects} from '@erpx/workflow-server/public/native-workflow-evidence';
import "server-only";
import {childJsonAggSql,childJoinJsonAggSql} from './read-tail-sql';
import contract from "./read-tail-sql.json" with { type: "json" };
const seg = contract as { readonly landedCostPurchaseSourceRows: readonly string[] };
import {nativeInventoryReadFirst} from './native-inventory-read';
import {randomUUID} from "node:crypto";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {iamMutationGuards} from "@erpx/identity-access-server/public/iam-store";
import {workContextGuards} from '@erpx/workflow-server/public/command-guards';
import {readPurchasedAccesses} from "@erpx/commercial-server/public/purchase-command-boundary";
import {commercePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {holdingResources} from "../../../../../platform/runtime/server/src/public/runtime";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {commerceLandedCostReceiptSourcesAsync,commerceLandedCostSourceReadLocks} from "@erpx/commerce-server/public/landed-cost-purchase-sources";
import {clearWorkflowCommandAssertions} from "@erpx/workflow-server/public/command-assertion-effects";
import {INVENTORY_LOCK_LANDED_COST_SOURCES,nativeInventoryLockContract} from './native-inventory-lock';
const capabilities=["supply.advanced-inventory","supply.receiving","supply.stock"] as const;
type LandedCostPurchaseControls={newWork:boolean;settleExisting:boolean;history:boolean;revision:string};
let purchaseRowsCache: Promise<string> | undefined;
export function landedCostPurchaseSourceRowsSql(): Promise<string> {
 if (!purchaseRowsCache) {
  purchaseRowsCache = commerceLandedCostReceiptSourcesAsync().then(receipt => `${seg.landedCostPurchaseSourceRows[0]}${childJsonAggSql('inventory_landed_cost_lines','line','line.landed_cost_id=c.id')}${seg.landedCostPurchaseSourceRows[1]}${childJoinJsonAggSql('inventory_landed_cost_lots','lot','inventory_landed_cost_lines line ON line.id=lot.landed_cost_line_id','line.landed_cost_id=c.id')}${seg.landedCostPurchaseSourceRows[2]}${receipt}${seg.landedCostPurchaseSourceRows[3]}`);
  purchaseRowsCache.catch(() => { purchaseRowsCache = undefined; });
 }
 return purchaseRowsCache;
}
export function landedCostSourceReadLocks(database:SqlDatabase){return [...commerceLandedCostSourceReadLocks(database),...nativeInventoryLockContract(INVENTORY_LOCK_LANDED_COST_SOURCES,database)];}
async function current(database:SqlDatabase,actor:WorkContext,key:string,permission="finance.read"){
 if(actor.departmentId||!hasPermission(actor,permission)||!hasPermission(actor,"finance.read"))throw new ApiError(403,"LANDED_COST_ACCESS_CHANGED","Choose a current original Finance assignment for landed cost.");
 for(const required of new Set(["finance.read",permission])){
 const row=await nativeInventoryReadFirst<{allowed:boolean}>('inventory_rd_landed_cost_scope_allowed',[actor.assignmentId,actor.userId,actor.role,required,actor.companyId,actor.branchId],database);if(!row?.allowed)throw new ApiError(403,"LANDED_COST_ACCESS_CHANGED","The original landed-cost assignment is no longer current.");}
 await executeWithNativeEffects(database, [...workContextGuards(database,actor,key),...iamMutationGuards(database,actor,key),clearWorkflowCommandAssertions(database, key)], {db:database,companyId:actor.companyId,key,now:Date.now()});
}
async function source(database:SqlDatabase,actor:WorkContext,id:string){const row=await nativeInventoryReadFirst<{id:string;fulfillment_id:string;witness:string}>('inventory_rd_landed_source',[id,actor.companyId,actor.branchId,actor.branchId],database);if(!row)throw new ApiError(404,"LANDED_COST_NOT_FOUND","The original landed-cost receipt is unavailable in this workspace.");return row;}
async function landedCostSourceAccess(database:SqlDatabase,actor:WorkContext,id?:string):Promise<LandedCostPurchaseControls|undefined>{
 const mode=await commercePackageEnforcementMode();if(mode==="disabled")return undefined;await current(database,actor,`landed-cost-read:${randomUUID()}`);if(id)await source(database,actor,id);
 const access=await readPurchasedAccesses(database,mode,actor.companyId,capabilities);return {newWork:capabilities.every(capability=>access[capability].newWork),settleExisting:capabilities.every(capability=>access[capability].settleExisting),history:capabilities.every(capability=>access[capability].history),revision:access["supply.advanced-inventory"].revision};
}
export async function landedCostPurchaseControls(actor:WorkContext,id?:string){return landedCostSourceAccess((await holdingResources(actor.holdingId)).write,actor,id);}
export async function requireLandedCostPurchasedRead(database:SqlDatabase,actor:WorkContext,id?:string){const access=await landedCostSourceAccess(database,actor,id);if(access&&!access.history)throw new ApiError(403,"PACKAGE_REQUIRED","The original advanced inventory addon or retained history is required.");return access;}
