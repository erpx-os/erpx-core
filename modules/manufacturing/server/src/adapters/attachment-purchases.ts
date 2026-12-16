import "server-only";
import {randomUUID} from "node:crypto";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {iamMutationGuards} from "@erpx/identity-access-server/public/iam-store";
import {workContextGuards} from '@erpx/workflow-server/public/command-guards';
import {checkPurchasedCapability, primePurchaseBoundary, observePurchaseResults, companyPurchaseReadLocks} from "@erpx/commercial-server/public/purchase-boundary-client";
import {manufacturingPackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import {financeDeferredEffectStatements} from "@erpx/finance-server/public/finance-transactions";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {CapabilityPurpose} from "@erpx/commercial-server/public/rules/packages";
import type {AttachmentOperation} from "@erpx/files-server/public/attachments/types";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {manufacturingPurchaseSourceReadLocks,type ManufacturingPurchaseTarget} from "@erpx/manufacturing-server/adapters/purchases";
import {clearWorkflowCommandAssertions} from "@erpx/workflow-server/public/command-assertion-effects";
import {nativeManufacturingReadFirst,nativeManufacturingGuard,planLockEffects} from "./native-manufacturing-read";
export type ManufacturingAttachmentPurchase={companyId:string;capability:string;purpose:CapabilityPurpose;actor:WorkContext;targetId:string;kind:ManufacturingPurchaseTarget["kind"];advanced:boolean;witness:string};
function kind(type:string){return type==="manufacturing_spec"?"specification":type==="production_run"?"order":type==="planning_scenario"?"scenario":null;}
export async function manufacturingAttachmentPurchaseScope(database:SqlDatabase,actor:WorkContext,type:string,id:string,purpose:CapabilityPurpose="settle-existing"):Promise<ManufacturingAttachmentPurchase|null>{
 const target=kind(type);if(!target||await manufacturingPackageEnforcementMode()==="disabled")return null;
 const row=await nativeManufacturingReadFirst<{capability:string;advanced:boolean;witness:string}>("attachment-purchase-record",{id,companyId:actor.companyId,kind:target},database);if(!row)throw new ApiError(404,"ATTACHMENT_TARGET_NOT_FOUND","The original production source is unavailable.");return {companyId:actor.companyId,capability:row.capability,purpose,actor,targetId:id,kind:target,advanced:row.advanced,witness:row.witness};
}
function capabilities(scope:ManufacturingAttachmentPurchase){return [scope.capability,...(scope.advanced?["planning.advanced-mrp"]:[])];}
export async function authorizeManufacturingAttachmentPurchase(database:SqlDatabase,actor:WorkContext,type:string,id:string,operation:AttachmentOperation){
 const scope=await manufacturingAttachmentPurchaseScope(database,actor,type,id,operation==="read"?"history":"settle-existing");if(!scope)return;
 const current=await nativeManufacturingReadFirst<{allowed:boolean}>(operation==="read"?"attachment-purchase-allowed-read":"attachment-purchase-allowed-write",{departmentId:scope.actor.departmentId??undefined,id:scope.targetId,companyId:scope.companyId,kind:scope.kind,witness:scope.witness,branchId:scope.actor.branchId??undefined,assignmentId:scope.actor.assignmentId,userId:scope.actor.userId,role:scope.actor.role,modulesJson:JSON.stringify(scope.actor.modules)},database);if(!current?.allowed)throw new ApiError(403,"MANUFACTURING_ATTACHMENT_CHANGED","The original production file assignment is unavailable.");
 for(const capability of capabilities(scope))await checkPurchasedCapability(database,await manufacturingPackageEnforcementMode(),{companyId:actor.companyId,capability,purpose:scope.purpose});
}
export async function manufacturingAttachmentSourceReadLocks(database:SqlDatabase,scopes:readonly ManufacturingAttachmentPurchase[]){if(!scopes.length||await manufacturingPackageEnforcementMode()==="disabled")return [];const locks=[...new Set(scopes.map(scope=>scope.companyId))].sort().map(id=>companyPurchaseReadLocks(database,id));return [...locks.map(items=>items[0]),...await planLockEffects(manufacturingPurchaseSourceReadLocks(database,true)),...locks.flatMap(items=>items.slice(1))];}
export async function manufacturingAttachmentCommandBoundary(database:SqlDatabase,scopes:readonly ManufacturingAttachmentPurchase[]){
 const mode=await manufacturingPackageEnforcementMode();if(mode==="disabled"||!scopes.length)return;const unique=[...new Map(scopes.map(scope=>[`${scope.companyId}:${scope.kind}:${scope.targetId}:${scope.purpose}`,scope])).values()],boundaries=await Promise.all(unique.flatMap(scope=>capabilities(scope).map(async capability=>{const key=`manufacturing-file-purchase:${randomUUID()}`;return {key,companyId:scope.companyId,boundary:(await primePurchaseBoundary(database,mode,key,{...scope,capability}))!};})));
 const guards=async (phase:string)=>(await Promise.all(unique.map(async scope=>{const actor=scope.actor,key=`manufacturing-file-${phase}:${randomUUID()}`;return [...workContextGuards(database,actor,key),...iamMutationGuards(database,actor,key),nativeManufacturingGuard(database,key,"manufacturing-file-source","guard-attachment-purchase-source",{departmentId:scope.actor.departmentId??undefined,id:scope.targetId,companyId:scope.companyId,kind:scope.kind,witness:scope.witness,branchId:scope.actor.branchId??undefined,assignmentId:scope.actor.assignmentId,userId:scope.actor.userId,role:scope.actor.role,modulesJson:JSON.stringify(scope.actor.modules)}),clearWorkflowCommandAssertions(database,key)];}))).flat();
 return {before:[...boundaries.flatMap(item=>item.boundary.before),...await guards("before")],after:[...financeDeferredEffectStatements(database),...await guards("after"),...boundaries.flatMap(item=>item.boundary.after),...boundaries.map(item=>clearWorkflowCommandAssertions(database,item.key))],observe:mode==="shadow"?observePurchaseResults:undefined};
}
export function manufacturingAttachmentFailure(error:unknown){let current=error;for(let depth=0;depth<5&&current&&typeof current==="object";depth++){const item=current as {code?:string;detail?:string;cause?:unknown};if(item.code==="23514"&&item.detail?.includes("manufacturing-file-"))return new ApiError(409,"MANUFACTURING_ATTACHMENT_CHANGED","The original production source or current file authority changed.");current=item.cause;}return null;}
