import "server-only";
import {randomUUID} from "node:crypto";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {AttachmentOperation,AttachmentPolicy} from "@erpx/files-server/public/attachments/types";
import type {CapabilityPurpose} from "@erpx/commercial-server/public/rules/packages";
import {checkPurchasedCapability, primePurchaseBoundary, observePurchaseResults} from "@erpx/commercial-server/public/purchase-boundary-client";
import {commercePackageEnforcementMode} from "@erpx/commercial-server/public/development-package-enforcement";
import {iamMutationGuards} from "@erpx/identity-access-server/public/iam-store";
import {workContextGuards} from '@erpx/workflow-server/public/command-guards';
import {financeDeferredEffectStatements} from "@erpx/finance-server/public/finance-transactions";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {commerceKindCapability,commercePurchaseSource,requireCommerceCurrentAuthority} from "@erpx/commerce-server/adapters/purchase-boundary";
import {clearWorkflowCommandAssertions} from "@erpx/workflow-server/public/command-assertion-effects";
import {COMMERCE_LOCK_ASSIGNMENT_SHARE,COMMERCE_LOCK_FULFILLMENT_SHARE,COMMERCE_LOCK_ORDER_SHARE,COMMERCE_LOCK_ORDER_SOURCE_SHARE,COMMERCE_LOCK_RETURN_SHARE,nativeCommerceLock} from "./native-commerce-lock";
import {nativeCommerceGuard,nativeCommerceReadFirst} from "./native-commerce-read";

type Target={type:"order"|"fulfillment"|"return";id:string};
export type CommerceAttachmentPurchase={companyId:string;capability:string;purpose:CapabilityPurpose;actor:WorkContext;target:Target;source:{id:string;company_id:string;branch_id:string|null;department_id:string|null;kind:"quote"|"sales"|"purchase"};witness:string;permissions:readonly string[]};
function targetFor(type:string,id:string):Target|null{
 return ["commerce_order","commerce_order_delivery","purchase_order","purchase_receipt"].includes(type)?{type:"order",id}:type==="commerce_fulfillment"?{type:"fulfillment",id}:type==="commerce_return"?{type:"return",id}:null;
}
async function witness(database:SqlDatabase,target:Target,actor:WorkContext){
 const kind=target.type==="order"?'commerce_rd_attachment_witness_order':target.type==="fulfillment"?'commerce_rd_attachment_witness_fulfillment':'commerce_rd_attachment_witness_return';
 return (await nativeCommerceReadFirst<{witness:string}>(kind,[target.id],database,{userId:actor.userId,companyId:actor.companyId,assignmentId:actor.assignmentId}))?.witness??null;
}
function sourceGuard(database:SqlDatabase,key:string,target:Target,record:CommerceAttachmentPurchase["source"],witness:string){
 const kind=target.type==="order"?'commerce_rd_guard_attachment_source_order':target.type==="fulfillment"?'commerce_rd_guard_attachment_source_fulfillment':'commerce_rd_guard_attachment_source_return';
 return nativeCommerceGuard(database,key,"commerce-file-source",kind,[target.id,witness,record.id,record.company_id,record.kind,record.branch_id,record.department_id]);
}
function targetLock(database:SqlDatabase,target:Target){
 return target.type==="order"?nativeCommerceLock(COMMERCE_LOCK_ORDER_SOURCE_SHARE,database,[target.id]):target.type==="fulfillment"?nativeCommerceLock(COMMERCE_LOCK_FULFILLMENT_SHARE,database,[target.id]):nativeCommerceLock(COMMERCE_LOCK_RETURN_SHARE,database,[target.id]);
}
function permissions(policy:Pick<AttachmentPolicy,"targetType"|"purposeKey">,kind:string){
 if(policy.targetType==="commerce_order_delivery")return ["inventory.prepare"];
 if(policy.targetType==="purchase_receipt"||policy.targetType==="purchase_order"&&["delivery_note","packing_list","damage_photo"].includes(policy.purposeKey)||policy.targetType==="commerce_order"&&policy.purposeKey==="purchase_receipt")return ["inventory.prepare","commerce.purchase"];
 return [kind==="purchase"?"commerce.purchase":"commerce.sales"];
}
/** Original Files policy runs first. Only persisted Commerce targets resolve a
 * purchase: no product, warehouse, party, display label or caller source type. */
export async function commerceAttachmentPurchaseScope(database:SqlDatabase,actor:WorkContext,policy:Pick<AttachmentPolicy,"targetType"|"purposeKey">,targetId:string,purpose:CapabilityPurpose="settle-existing"):Promise<CommerceAttachmentPurchase|null>{
 const target=targetFor(policy.targetType,targetId);if(!target||await commercePackageEnforcementMode()==="disabled")return null;
 const source=await commercePurchaseSource(database,actor,target);if(!source)throw new ApiError(404,"ATTACHMENT_TARGET_NOT_FOUND","The original Commerce file source was not found.");
 const image=await witness(database,target,actor);
 if(!image)throw new ApiError(404,"ATTACHMENT_TARGET_NOT_FOUND","The original Commerce file source was not found.");
 return {companyId:source.company_id,capability:commerceKindCapability(source.kind),purpose,actor,target,source,witness:image,permissions:permissions(policy,source.kind)};
}
export async function authorizeCommerceAttachmentPurchase(database:SqlDatabase,actor:WorkContext,policy:AttachmentPolicy,targetId:string,operation:AttachmentOperation){
 const scope=await commerceAttachmentPurchaseScope(database,actor,policy,targetId,operation==="read"?"history":"settle-existing");if(!scope)return;
 await checkPurchasedCapability(database,await commercePackageEnforcementMode(),scope);
 if(operation==="read")await requireCommerceCurrentAuthority(database,actor,["commerce.read"],scope.source,`commerce-file-read:${randomUUID()}`);
}
/** File bytes/Legal holds/scanner/owner versions remain Files responsibilities.
 * Current assignment, exact source binding and purchases fence its same atomic
 * receipt/audit/outbox batch, after all deferred Finance owner effects. */
export async function commerceAttachmentCommandBoundary(database:SqlDatabase,scopes:readonly CommerceAttachmentPurchase[]){
 const mode=await commercePackageEnforcementMode();if(!scopes.length||mode==="disabled")return undefined;
 const unique=[...new Map(scopes.map(scope=>[`${scope.companyId}:${scope.target.type}:${scope.target.id}:${scope.capability}:${scope.purpose}`,scope])).values()];
 const boundaries=await Promise.all(unique.map(async scope=>{const key=`commerce-file-purchase:${randomUUID()}`;return {key,boundary:(await primePurchaseBoundary(database,mode,key,scope))!};}));
 const guards=(phase:string)=>unique.flatMap(scope=>{
  const key=`commerce-file-${phase}:${randomUUID()}`,actor=scope.actor,record=scope.source;
  const guardKind=scope.permissions.length===1&&scope.permissions[0]==="inventory.prepare"?'commerce_rd_guard_attachment_file_scope_inventory_prepare':scope.permissions.length===2&&scope.permissions[0]==="inventory.prepare"&&scope.permissions[1]==="commerce.purchase"?'commerce_rd_guard_attachment_file_scope_inventory_prepare_purchase':scope.permissions.length===1&&scope.permissions[0]==="commerce.purchase"?'commerce_rd_guard_attachment_file_scope_purchase':scope.permissions.length===1&&scope.permissions[0]==="commerce.sales"?'commerce_rd_guard_attachment_file_scope_sales':null;
  if(!guardKind)throw new ApiError(503,"COMMERCE_ATTACHMENT_GUARD_PLAN_INVALID","The native Commerce attachment guard plan is invalid.");
  return [nativeCommerceLock(COMMERCE_LOCK_ORDER_SHARE,database,[record.id,record.company_id]),targetLock(database,scope.target),nativeCommerceLock(COMMERCE_LOCK_ASSIGNMENT_SHARE,database,[actor.assignmentId,actor.companyId]),...workContextGuards(database,actor,key),...iamMutationGuards(database,actor,key),
   nativeCommerceGuard(database,key,"commerce-file-assignment",guardKind,[...scope.permissions.flatMap(()=>[actor.assignmentId,actor.userId,actor.role]),record.company_id,record.branch_id,record.department_id]),
   sourceGuard(database,key,scope.target,record,scope.witness),
   clearWorkflowCommandAssertions(database, key)];
 });
 return {before:[...boundaries.flatMap(item=>item.boundary.before),...guards("before")],after:[...financeDeferredEffectStatements(database),...guards("after"),...boundaries.flatMap(item=>item.boundary.after),...boundaries.map(item=>clearWorkflowCommandAssertions(database, item.key))],observe:mode==="shadow"?observePurchaseResults:undefined};
}
export function commerceAttachmentFailure(error:unknown){
 let current=error;
 for(let depth=0;depth<5&&current&&typeof current==="object";depth++){
  const failure=current as {code?:string;detail?:string;cause?:unknown};
  if(failure.code==="23514"&&failure.detail?.includes("commerce-file-"))return new ApiError(409,failure.detail.includes("commerce-file-source")?"COMMERCE_ATTACHMENT_SOURCE_CHANGED":"COMMERCE_ATTACHMENT_AUTHORITY_CHANGED","Commerce file authority or its actual source changed. Refresh and review before retrying.");
  current=failure.cause;
 }
 return null;
}
