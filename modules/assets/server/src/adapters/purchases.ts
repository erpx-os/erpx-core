import {executeWithNativeEffects} from '@erpx/workflow-server/public/native-workflow-evidence';
import "server-only";
import { nativeClearCommandAssertions } from '@erpx/collaboration-server/public/native/native-command-assertions';
import {randomUUID} from "node:crypto";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {iamMutationGuards} from "@erpx/identity-access-server/public/iam-store";
import {assertionPlan} from "@erpx/workflow-server/public/command-assertions";
import {workContextGuards} from '@erpx/workflow-server/public/command-guards';
import {holdingResources} from "../../../../../platform/runtime/server/src/public/runtime";
import type {SqlDatabase,SqlStatement} from "@erpx/platform-runtime-server/public/runtime/types";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {checkPurchasedCapability, readPurchasedAccesses, companyPurchaseReadLocks} from "@erpx/commercial-server/public/purchase-command-boundary";
import {assetsPackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";

import {maintenancePurchaseSourceReadLocks} from "@erpx/maintenance-server/adapters/purchase-sources";
import {nativeAssetsGuard,nativeAssetsLock,nativeAssetsReadFirst} from "./native-assets-read";

type Capability="assets.register"|"assets.custody"|"assets.maintenance"|"assets.downtime"|"assets.preventive"|"assets.parts-costs";
type Target={kind:"asset"|"work"|"plan";id:string};
const ownerReadKind=(target:Target,file:boolean)=>target.kind==="asset"?(file?"asset-owner-file-source":"asset-owner-source"):target.kind==="plan"?(file?"maintenance-plan-owner-file-source":"maintenance-plan-owner-source"):(file?"maintenance-work-owner-file-source":"maintenance-work-owner-source");
const ownerGuardKind=(target:Target,file:boolean)=>target.kind==="asset"?(file?"asset-owner-file-source-guard":"asset-owner-source-guard"):target.kind==="plan"?(file?"maintenance-plan-owner-file-source-guard":"maintenance-plan-owner-source-guard"):(file?"maintenance-work-owner-file-source-guard":"maintenance-work-owner-source-guard");
export async function assetOwnerSourceImage(database:SqlDatabase,actor:WorkContext,target:Target,file=false){
 const row=await nativeAssetsReadFirst<{image:string}>(ownerReadKind(target,file),{targetId:target.id,companyId:actor.companyId,branchId:actor.branchId,departmentId:actor.departmentId},database);return row?.image??null;
}
export async function assetOwnerSourceGuards(database:SqlDatabase,actor:WorkContext,target:Target,key:string,witness:string,file=false){
 const plan=await nativeAssetsGuard(ownerGuardKind(target,file),{targetId:target.id,companyId:actor.companyId,branchId:actor.branchId,departmentId:actor.departmentId,witness});return [assertionPlan(database,key,file?"asset-file-owner":"assets-owner-source",plan), await nativeClearCommandAssertions(database, actor.companyId, key)];
}
/** Writer leases serialize before the source snapshot; SHARE followed by the
 * original Asset update can deadlock between unrelated Companies. */
export async function assetOwnerSourceReadLocks(database:SqlDatabase,companyId:string):Promise<SqlStatement[]>{
 const locks=companyPurchaseReadLocks(database,companyId);
 const [purchase,finance]=await Promise.all([nativeAssetsLock("asset-lock-purchase",{},database),nativeAssetsLock("asset-lock-finance-asset",{},database)]);
 return [locks[0],purchase,finance,...maintenancePurchaseSourceReadLocks(database),...locks.slice(1)];
}
export async function assetCurrentAuthority(database:SqlDatabase,actor:WorkContext,permissions:readonly string[],key:string){
 for(const permission of permissions){
  const kind=permission==="records.read"?"asset-purchase-permission-read":permission==="records.write"?"asset-purchase-permission-write":undefined;
  if(!kind)throw new ApiError(403,"ASSETS_ACCESS_CHANGED","Choose a current authorized Assets or Maintenance work role.");
  const allowed=await nativeAssetsReadFirst<{allowed:boolean}>(kind,{assignmentId:actor.assignmentId,userId:actor.userId,role:actor.role,companyId:actor.companyId,branchId:actor.branchId,departmentId:actor.departmentId},database);
  if(!allowed?.allowed)throw new ApiError(403,"ASSETS_ACCESS_CHANGED","Choose a current authorized Assets or Maintenance work role.");
 }
 await executeWithNativeEffects(database, [...workContextGuards(database,actor,key),...iamMutationGuards(database,actor,key),await nativeClearCommandAssertions(database, actor.companyId, key)], {db:database,companyId:actor.companyId,key,now:Date.now()});
}
const authority=assetCurrentAuthority;
export async function assetPurchaseControls(actor:WorkContext,capabilities:readonly Capability[]=["assets.register","assets.custody","assets.maintenance","assets.downtime","assets.preventive","assets.parts-costs"]){
 const mode=await assetsPackageEnforcementMode();if(mode==="disabled")return undefined;const database=(await holdingResources(actor.holdingId)).write;await authority(database,actor,["records.read"],`asset-controls:${randomUUID()}`);const access=await readPurchasedAccesses(database,mode,actor.companyId,capabilities);
 return Object.fromEntries(Object.entries(access).map(([capability,purchase])=>[capability,{newWork:purchase.newWork,settleExisting:purchase.settleExisting,history:purchase.history,revision:purchase.revision}]));
}
export async function withAssetPurchasedRead<Result>(actor:WorkContext,capability:Capability,run:(database?:SqlDatabase)=>Promise<Result>,provided?:SqlDatabase){
 const mode=await assetsPackageEnforcementMode();if(mode==="disabled")return run(provided);const database=provided??(await holdingResources(actor.holdingId)).write;await checkPurchasedCapability(database,mode,{companyId:actor.companyId,capability,purpose:"history"});await authority(database,actor,["records.read"],`asset-read:${randomUUID()}`);return run(database);
}
