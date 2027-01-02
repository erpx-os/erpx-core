import "server-only";
import {randomUUID} from "node:crypto";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {iamMutationGuards} from "@erpx/identity-access-server/public/iam-store";
import {workContextGuards} from '@erpx/workflow-server/public/command-guards';
import {primePurchaseBoundary, observePurchaseResults, checkPurchasedCapability} from "@erpx/commercial-server/public/purchase-boundary-client";
import {commercePackageEnforcementMode} from "@erpx/commercial-server/public/development-package-enforcement";
import type {CapabilityPurpose} from "@erpx/commercial-server/public/rules/packages";
import type {SqlDatabase,SqlStatement} from "@erpx/platform-runtime-server/public/runtime/types";
import type {AttachmentOperation,AttachmentPolicy} from "@erpx/files-server/public/attachments/types";
import {financeDeferredEffectStatements} from "@erpx/finance-server/public/finance-transactions";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {requireTransferPurchasedRead,type TransferPurchaseTarget} from "@erpx/inventory-server/adapters/transfer-purchases";
import {clearWorkflowCommandAssertions} from "@erpx/workflow-server/public/command-assertion-effects";
import {nativeInventoryGuard,nativeInventoryLock,nativeInventoryReadFirst} from './native-inventory-read';
export type TransferAttachmentPurchase={companyId:string;capability:"supply.transfers";purpose:CapabilityPurpose;actor:WorkContext;target:TransferPurchaseTarget;witness:string};
const kind=(type:string)=>type==="stock_transfer"||type==="inventory_transfer"?"transfer":type==="inventory_transit"?"transit":null;
const imageKind=(target:TransferPurchaseTarget)=>target.kind==="transfer"?'inventory_rd_transfer_attachment_image':'inventory_rd_transit_attachment_image';
const ownerGuard=(target:TransferPurchaseTarget)=>target.kind==="transfer"?'inventory_guard_transfer_file_owner':'inventory_guard_transit_file_owner';
const rowLock=(target:TransferPurchaseTarget)=>target.kind==="transfer"?'inventory_lock_transfer_attachment_transfer':'inventory_lock_transfer_attachment_transit';
const authorityGuard=(target:TransferPurchaseTarget)=>target.kind==="transfer"?'inventory_guard_transfer_authority':'inventory_guard_transit_authority';
export async function transferAttachmentPurchaseScope(database:SqlDatabase,actor:WorkContext,policy:Pick<AttachmentPolicy,"targetType"|"purposeKey">,id:string):Promise<TransferAttachmentPurchase|null>{
 const targetKind=kind(policy.targetType);if(!targetKind||await commercePackageEnforcementMode()==="disabled")return null;
 const target:TransferPurchaseTarget={kind:targetKind,id};
 const witness=(await nativeInventoryReadFirst<{image:string}>(imageKind(target),[id,actor.companyId],database))?.image??null;
 if(!witness)throw new ApiError(404,"ATTACHMENT_TARGET_NOT_FOUND","The original warehouse movement is unavailable.");
 return {companyId:actor.companyId,capability:"supply.transfers",purpose:policy.purposeKey==="dispatch_evidence"?"new-work":"settle-existing",actor,target,witness};
}
export async function authorizeTransferAttachmentPurchase(database:SqlDatabase,actor:WorkContext,policy:AttachmentPolicy,id:string,operation:AttachmentOperation){
 const targetKind=kind(policy.targetType),mode=await commercePackageEnforcementMode();if(!targetKind||mode==="disabled")return;
 await requireTransferPurchasedRead(database,actor,{kind:targetKind,id});
 await checkPurchasedCapability(database,mode,{companyId:actor.companyId,capability:"supply.transfers",purpose:operation==="read"?"history":policy.purposeKey==="dispatch_evidence"?"new-work":"settle-existing"});
}
export async function transferAttachmentCommandBoundary(database:SqlDatabase,scopes:readonly TransferAttachmentPurchase[]){
 const mode=await commercePackageEnforcementMode();if(mode==="disabled"||!scopes.length)return undefined;
 const unique=[...new Map(scopes.map(scope=>[`${scope.companyId}:${scope.target.kind}:${scope.target.id}:${scope.purpose}`,scope])).values()];
 const boundaries=await Promise.all(unique.map(async scope=>{const key=`transfer-file:${randomUUID()}`;return {key,boundary:(await primePurchaseBoundary(database,mode,key,scope))!};}));
 const guards=async(phase:string)=>{
  const statements:SqlStatement[]=[];
  for(const scope of unique){
   const key=`transfer-file-${phase}:${randomUUID()}`,actor=scope.actor;
   statements.push(
    ...(await nativeInventoryLock(rowLock(scope.target),[scope.target.id,scope.companyId],database,actor)),
    ...(await nativeInventoryLock('inventory_lock_assignment_row',[actor.assignmentId,scope.companyId],database,actor)),
    ...workContextGuards(database,actor,key),...iamMutationGuards(database,actor,key),
    nativeInventoryGuard(ownerGuard(scope.target),key,"transfer-file-owner",[scope.target.id,scope.companyId,scope.witness],actor),
    nativeInventoryGuard(authorityGuard(scope.target),key,"transfer-file-authority",[scope.target.id,scope.target.id,scope.companyId,actor.branchId,actor.branchId,actor.departmentId,...Array.from({length:4},()=>[actor.assignmentId,actor.userId,actor.role]).flat()],actor),clearWorkflowCommandAssertions(database, key),
   );
  }
  return statements;
 };
 const before=await guards("before"),after=await guards("after");
 return {before:[...boundaries.flatMap(item=>item.boundary.before),...before],after:[...financeDeferredEffectStatements(database),...after,...boundaries.flatMap(item=>item.boundary.after),...boundaries.map(item=>clearWorkflowCommandAssertions(database, item.key))],observe:mode==="shadow"?observePurchaseResults:undefined};
}
export function transferAttachmentFailure(error:unknown){let current=error;for(let depth=0;depth<5&&current&&typeof current==="object";depth++){const failure=current as {code?:string;detail?:string;cause?:unknown};if(failure.code==="23514"&&failure.detail?.includes("transfer-file-"))return new ApiError(409,"TRANSFER_ATTACHMENT_CHANGED","The warehouse movement or current file authority changed. Refresh before retrying.");current=failure.cause;}return null;}
