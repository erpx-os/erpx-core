import "server-only";
import {randomUUID} from "node:crypto";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {AttachmentOperation,AttachmentPolicy} from "@erpx/files-server/public/attachments/types";
import type {CapabilityPurpose} from "@erpx/commercial-server/public/rules/packages";
import {checkPurchasedCapability, primePurchaseBoundary, observePurchaseResults, companyPurchaseReadLocks} from "@erpx/commercial-server/public/purchase-boundary-client";
import {commercePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import {iamMutationGuards} from "@erpx/identity-access-server/public/iam-store";
import {workContextGuards} from '@erpx/workflow-server/public/command-guards';
import {financeDeferredEffectStatements} from "@erpx/finance-server/public/finance-transactions";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {procurementSourcePredicate} from "@erpx/procurement-server/adapters/record-purchases";
import {supplierBillSourcePredicate} from "@erpx/procurement-server/adapters/record-purchases";
import {clearWorkflowCommandAssertions} from "@erpx/workflow-server/public/command-assertion-effects";
import {nativeProcurementGuard,nativeProcurementLock,nativeProcurementReadFirst} from './native-procurement-read';

export type ProcurementAttachmentPurchase={companyId:string;capability:"supply.purchasing";purpose:CapabilityPurpose;actor:WorkContext;targetId:string;targetType:"procurement_rfq"|"supplier_bill_match";witness:string};
/** The actual Files transaction takes these leases before its first source or
 * receipt snapshot; a pool preflight cannot hold a transaction source lease. */
export async function procurementAttachmentSourceReadLocks(database:SqlDatabase,scopes:readonly ProcurementAttachmentPurchase[]){
 if(!scopes.length||await commercePackageEnforcementMode()==="disabled")return [];
 const companies=[...new Set(scopes.map(scope=>scope.companyId))].sort().map(company=>companyPurchaseReadLocks(database,company));
 return [...companies.map(locks=>locks[0]),await nativeProcurementLock('procurement_lock_attachment_source_read',[],database),...companies.flatMap(locks=>locks.slice(1))];
}
export async function procurementAttachmentPurchaseScope(database:SqlDatabase,actor:WorkContext,policy:Pick<AttachmentPolicy,"targetType"|"purposeKey">,id:string,purpose:CapabilityPurpose="new-work"):Promise<ProcurementAttachmentPurchase|null>{
 if(!["procurement_rfq","supplier_bill_match"].includes(policy.targetType)||await commercePackageEnforcementMode()==="disabled")return null;
 const targetType=policy.targetType as ProcurementAttachmentPurchase["targetType"],bill=targetType==="supplier_bill_match",witness=await nativeProcurementReadFirst<string>(bill?'procurement_rd_attachment_purchase_bill_witness':'procurement_rd_attachment_purchase_rfq_witness',[id,actor.companyId],database);if(!witness)throw new ApiError(404,"ATTACHMENT_TARGET_NOT_FOUND","The original Procurement source is unavailable.");
 return {companyId:actor.companyId,capability:"supply.purchasing",purpose:bill&&purpose==="new-work"?"settle-existing":purpose,actor,targetId:id,targetType,witness};
}
export async function authorizeProcurementAttachmentPurchase(database:SqlDatabase,actor:WorkContext,policy:AttachmentPolicy,id:string,operation:AttachmentOperation){
 const scope=await procurementAttachmentPurchaseScope(database,actor,policy,id,operation==="read"?"history":"new-work");if(!scope)return;
 const bill=scope.targetType==="supplier_bill_match",authority=await (bill?supplierBillSourcePredicate:procurementSourcePredicate)(database,actor,"r",false);
 const kind=bill?(authority.args.length?'procurement_rd_record_bill_scoped':'procurement_rd_record_bill_denied'):(authority.args.length?'procurement_rd_record_rfq_scoped':'procurement_rd_record_rfq_denied');
 if(!await nativeProcurementReadFirst(kind,[id,...authority.args],database))throw new ApiError(404,"ATTACHMENT_TARGET_NOT_FOUND","The original Procurement source is unavailable.");
 await checkPurchasedCapability(database,await commercePackageEnforcementMode(),scope);
}
/** Files owns private bytes, Legal holds and its original policy/version. This
 * extra source/current-IAM fence runs after all original deferred effects. */
export async function procurementAttachmentCommandBoundary(database:SqlDatabase,scopes:readonly ProcurementAttachmentPurchase[]){
 const mode=await commercePackageEnforcementMode();if(mode==="disabled"||!scopes.length)return undefined;
 const unique=[...new Map(scopes.map(scope=>[`${scope.companyId}:${scope.targetType}:${scope.targetId}:${scope.purpose}`,scope])).values()],boundaries=await Promise.all(unique.map(async scope=>{const key=`rfq-file-purchase:${randomUUID()}`;return {key,boundary:(await primePurchaseBoundary(database,mode,key,scope))!};}));
 const guards=async(phase:string)=>(await Promise.all(unique.map(async scope=>{const key=`rfq-file-${phase}:${randomUUID()}`,a=scope.actor,bill=scope.targetType==="supplier_bill_match",name=bill?"bill-file":"rfq-file";return [
  await nativeProcurementLock(bill?'procurement_lock_attachment_bill_row':'procurement_lock_attachment_rfq_row',[scope.targetId,scope.companyId],database),await nativeProcurementLock('procurement_lock_assignment_row',[a.assignmentId,a.companyId],database),...workContextGuards(database,a,key),...iamMutationGuards(database,a,key),
  nativeProcurementGuard(database,key,`${name}-owner`,bill?'procurement_rd_attachment_purchase_bill_owner':'procurement_rd_attachment_purchase_rfq_owner',[scope.targetId,scope.companyId,scope.witness]),
  nativeProcurementGuard(database,key,`${name}-authority`,bill?'procurement_rd_attachment_purchase_bill_authority_guard':'procurement_rd_attachment_purchase_rfq_authority_guard',[scope.targetId,scope.companyId,a.branchId,a.branchId,a.departmentId,a.departmentId,a.assignmentId,a.userId,a.role]),
  clearWorkflowCommandAssertions(database, key)
 ];}))).flat();
 return {before:[...boundaries.flatMap(item=>item.boundary.before),...await guards("before")],after:[...financeDeferredEffectStatements(database),...await guards("after"),...boundaries.flatMap(item=>item.boundary.after),...boundaries.map(item=>clearWorkflowCommandAssertions(database, item.key))],observe:mode==="shadow"?observePurchaseResults:undefined};
}
export function procurementAttachmentFailure(error:unknown){
 let current=error;for(let depth=0;depth<5&&current&&typeof current==="object";depth++){const failure=current as {code?:string;detail?:string;cause?:unknown};if(failure.code==="23514"&&failure.detail?.includes("rfq-file-")){const result=new ApiError(409,"RFQ_ATTACHMENT_CHANGED","The RFQ file source or authority changed. Refresh before retrying.");result.cause=current;return result;}current=failure.cause;}return null;
}
