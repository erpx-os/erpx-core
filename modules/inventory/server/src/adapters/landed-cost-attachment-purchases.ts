import "server-only";
import {randomUUID} from "node:crypto";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {iamMutationGuards} from "@erpx/identity-access-server/public/iam-store";
import {workContextGuards} from '@erpx/workflow-server/public/command-guards';
import {checkPurchasedCapability, primePurchaseBoundary, observePurchaseResults, companyPurchaseReadLocks} from "@erpx/commercial-server/public/purchase-boundary-client";
import {commercePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import {financeDeferredEffectStatements} from "@erpx/finance-server/public/finance-transactions";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {CapabilityPurpose} from "@erpx/commercial-server/public/rules/packages";
import type {AttachmentOperation} from "@erpx/files-server/public/attachments/types";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {landedCostSourceReadLocks} from "@erpx/inventory-server/adapters/landed-cost-purchases";
import {clearWorkflowCommandAssertions} from "@erpx/workflow-server/public/command-assertion-effects";
import {nativeInventoryReadFirst,nativeInventoryGuard} from './native-inventory-read';
export type LandedCostAttachmentPurchase={companyId:string;capability:"supply.advanced-inventory";purpose:CapabilityPurpose;actor:WorkContext;targetId:string;witness:string};
export async function landedCostAttachmentPurchaseScope(database:SqlDatabase,actor:WorkContext,type:string,id:string,purpose:CapabilityPurpose="settle-existing"):Promise<LandedCostAttachmentPurchase|null>{
 if(type!=="landed_cost"||await commercePackageEnforcementMode()==="disabled")return null;const witness=(await nativeInventoryReadFirst<{image:string}>('inventory_rd_landed_attachment_image',[id,actor.companyId],database))?.image;if(!witness)throw new ApiError(404,"ATTACHMENT_TARGET_NOT_FOUND","The original landed-cost receipt is unavailable.");return {companyId:actor.companyId,capability:"supply.advanced-inventory",purpose,actor,targetId:id,witness};
}
export async function authorizeLandedCostAttachmentPurchase(database:SqlDatabase,actor:WorkContext,type:string,id:string,operation:AttachmentOperation){
 const scope=await landedCostAttachmentPurchaseScope(database,actor,type,id,operation==="read"?"history":"settle-existing");if(!scope)return;
 const permission=operation==="read"?"inventory.read":"inventory.prepare",current=await nativeInventoryReadFirst<Record<string,unknown>>('inventory_rd_landed_attachment_file_scope',[id,actor.companyId,actor.branchId,actor.branchId,actor.departmentId,actor.assignmentId,actor.userId,actor.role],database);if(!current)throw new ApiError(403,"LANDED_COST_ATTACHMENT_CHANGED","The original file assignment is unavailable.");if(!current)throw new ApiError(403,"LANDED_COST_ATTACHMENT_CHANGED","The original file assignment is unavailable.");
 for(const capability of ["supply.advanced-inventory","supply.receiving","supply.stock"])await checkPurchasedCapability(database,await commercePackageEnforcementMode(),{companyId:actor.companyId,capability,purpose:scope.purpose});
}
export async function landedCostAttachmentSourceReadLocks(database:SqlDatabase,scopes:readonly LandedCostAttachmentPurchase[]){
 if(!scopes.length||await commercePackageEnforcementMode()==="disabled")return [];
 const locks=[...new Set(scopes.map(scope=>scope.companyId))].sort().map(id=>companyPurchaseReadLocks(database,id));return [...locks.map(items=>items[0]),...landedCostSourceReadLocks(database),...locks.flatMap(items=>items.slice(1))];
}
export async function landedCostAttachmentCommandBoundary(database:SqlDatabase,scopes:readonly LandedCostAttachmentPurchase[]){
 const mode=await commercePackageEnforcementMode();if(mode==="disabled"||!scopes.length)return;const unique=[...new Map(scopes.map(scope=>[`${scope.companyId}:${scope.targetId}:${scope.purpose}`,scope])).values()];const boundaries=await Promise.all(unique.flatMap(scope=>["supply.advanced-inventory","supply.receiving","supply.stock"].map(async capability=>{const key=`landed-cost-file-purchase:${randomUUID()}`;return {key,boundary:(await primePurchaseBoundary(database,mode,key,{...scope,capability}))!};})));
 const guards=(phase:string)=>unique.flatMap(scope=>{const actor=scope.actor,key=`landed-cost-file-${phase}:${randomUUID()}`;return [...workContextGuards(database,actor,key),...iamMutationGuards(database,actor,key),nativeInventoryGuard('inventory_guard_landed_attachment_source',key,"landed-cost-file-source",[scope.targetId,scope.companyId,scope.witness,actor.branchId,actor.branchId,actor.departmentId,actor.assignmentId,actor.userId,actor.role,actor.assignmentId,actor.userId,actor.role]).withContext({db:database}),clearWorkflowCommandAssertions(database, key)];});
 return {before:[...boundaries.flatMap(item=>item.boundary.before),...guards("before")],after:[...financeDeferredEffectStatements(database),...guards("after"),...boundaries.flatMap(item=>item.boundary.after),...boundaries.map(item=>clearWorkflowCommandAssertions(database, item.key))],observe:mode==="shadow"?observePurchaseResults:undefined};
}
export function landedCostAttachmentFailure(error:unknown){let current=error;for(let depth=0;depth<5&&current&&typeof current==="object";depth++){const item=current as {code?:string;detail?:string;cause?:unknown};if(item.code==="23514"&&item.detail?.includes("landed-cost-file-"))return new ApiError(409,"LANDED_COST_ATTACHMENT_CHANGED","The original landed-cost receipt or current file authority changed.");current=item.cause;}return null;}
