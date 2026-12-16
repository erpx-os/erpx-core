import "server-only";
import {randomUUID} from "node:crypto";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {iamMutationGuards} from "@erpx/identity-access-server/public/iam-store";
import {workContextGuards} from '@erpx/workflow-server/public/command-guards';
import {checkPurchasedCapability, primePurchaseBoundary, observePurchaseResults, companyPurchaseReadLocks} from "@erpx/commercial-server/public/purchase-boundary-client";
import {commercePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import type {CapabilityPurpose} from "@erpx/commercial-server/public/rules/packages";
import {financeDeferredEffectStatements} from "@erpx/finance-server/public/finance-transactions";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import type {AttachmentOperation,AttachmentPolicy} from "@erpx/files-server/public/attachments/types";
import {qualityPurchaseSourceReadLocks} from "@erpx/quality-server/adapters/purchase-sources";
import {nativeQualityGuardAssertion,nativeQualityPlanFirst,nativeQualityLock} from "./native-quality-read";
import {QUALITY_LOCK_ATTACHMENT_SPECS} from "./native-quality-lock";
import {requireQualityPurchasedRead} from "@erpx/quality-server/adapters/purchases";
import {clearWorkflowCommandAssertions} from "@erpx/workflow-server/public/command-assertion-effects";
export type QualityAttachmentPurchase={companyId:string;capabilities:readonly string[];purpose:CapabilityPurpose;actor:WorkContext;kind:"hold"|"spec";targetId:string;witness:string;permission:string};
const kind=(type:string)=>["quality_hold","inventory_quality_hold"].includes(type)?"hold":type==="inventory_quality_spec"?"spec":null;
export async function qualityAttachmentPurchaseScope(database:SqlDatabase,actor:WorkContext,policy:Pick<AttachmentPolicy,"targetType"|"purposeKey">,targetId:string):Promise<QualityAttachmentPurchase|null>{
 const target=kind(policy.targetType);if(!target||await commercePackageEnforcementMode()==="disabled")return null;
 const row=await nativeQualityPlanFirst<{image:string;kind:string}>(target==="hold"?"quality_rd_attachment_purchase_hold_source":"quality_rd_attachment_purchase_spec_source",[targetId,actor.companyId],database);if(!row)throw new ApiError(404,"ATTACHMENT_TARGET_NOT_FOUND","The original Quality file source is unavailable.");
 const permission=target==="spec"?"quality.release":["quality_inspection_evidence","inspection_evidence"].includes(policy.purposeKey)?"quality.inspect":policy.purposeKey==="disposition_evidence"?"quality.release":"quality.hold";
 return {companyId:actor.companyId,capabilities:row.kind==="receipt"?["supply.receiving","supply.stock"]:row.kind==="customer-return"?["sales.orders","inventory.stock-core"]:["supply.quality"],purpose:target==="spec"?"new-work":"settle-existing",actor,kind:target,targetId,witness:row.image,permission};
}
export async function authorizeQualityAttachmentPurchase(database:SqlDatabase,actor:WorkContext,policy:AttachmentPolicy,id:string,operation:AttachmentOperation){
 const scope=await qualityAttachmentPurchaseScope(database,actor,policy,id);if(!scope)return;
 await requireQualityPurchasedRead(database,actor,scope.kind==="hold"?id:undefined);
 for(const capability of scope.capabilities)await checkPurchasedCapability(database,await commercePackageEnforcementMode(),{companyId:actor.companyId,capability,purpose:operation==="read"?"history":scope.purpose});
}
/** Acquire relation leases before the first Files source snapshot, including
 * absent origin/allocation/disposition relations. No shared Stock gate. */
export async function qualityAttachmentSourceReadLocks(database:SqlDatabase,scopes:readonly QualityAttachmentPurchase[]){
 if(!scopes.length||await commercePackageEnforcementMode()==="disabled")return [];
 const companies=[...new Set(scopes.map(scope=>scope.companyId))].sort(),locks=companies.map(id=>companyPurchaseReadLocks(database,id));
 return [...locks.map(items=>items[0]),...await qualityPurchaseSourceReadLocks(database),...(await nativeQualityLock(QUALITY_LOCK_ATTACHMENT_SPECS,database)),...locks.flatMap(items=>items.slice(1))];
}
export async function qualityAttachmentCommandBoundary(database:SqlDatabase,scopes:readonly QualityAttachmentPurchase[]){
 const mode=await commercePackageEnforcementMode();if(mode==="disabled"||!scopes.length)return;
 const unique=[...new Map(scopes.map(scope=>[`${scope.companyId}:${scope.kind}:${scope.targetId}:${scope.permission}:${scope.purpose}`,scope])).values()];
 const boundaries=await Promise.all(unique.flatMap(scope=>scope.capabilities.map(async capability=>{const key=`quality-file-purchase:${randomUUID()}`;return {key,boundary:(await primePurchaseBoundary(database,mode,key,{companyId:scope.companyId,capability,purpose:scope.purpose}))!};})));
 const guards=(phase:string)=>unique.flatMap(scope=>{const actor=scope.actor,key=`quality-file-${phase}:${randomUUID()}`;
 return [...workContextGuards(database,actor,key),...iamMutationGuards(database,actor,key),nativeQualityGuardAssertion(database,key,"quality-file-source",scope.kind==="spec"?"quality_rd_attachment_purchase_guard_spec_release":scope.permission==="quality.inspect"?"quality_rd_attachment_purchase_guard_hold_inspect":scope.permission==="quality.release"?"quality_rd_attachment_purchase_guard_hold_release":"quality_rd_attachment_purchase_guard_hold_hold",[scope.targetId,scope.companyId,scope.witness,actor.branchId,actor.branchId,actor.departmentId,actor.assignmentId,actor.userId,actor.role,actor.assignmentId,actor.userId,actor.role]),clearWorkflowCommandAssertions(database, key)];});
 return {before:[...boundaries.flatMap(item=>item.boundary.before),...guards("before")],after:[...financeDeferredEffectStatements(database),...guards("after"),...boundaries.flatMap(item=>item.boundary.after),...boundaries.map(item=>clearWorkflowCommandAssertions(database, item.key))],observe:mode==="shadow"?observePurchaseResults:undefined};
}
export function qualityAttachmentFailure(error:unknown){let current=error;for(let depth=0;depth<5&&current&&typeof current==="object";depth++){const item=current as {code?:string;detail?:string;cause?:unknown};if(item.code==="23514"&&item.detail?.includes("quality-file-"))return new ApiError(409,"QUALITY_ATTACHMENT_CHANGED","The original Quality file source or current authority changed.");current=item.cause;}return null;}
