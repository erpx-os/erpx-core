import "server-only";
import { nativeClearCommandAssertions } from '@erpx/collaboration-server/public/native/native-command-assertions';
import {randomUUID} from "node:crypto";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {assignmentReadSql} from "@erpx/identity-access-server/public/record-source-authority";
import {iamMutationGuards} from "@erpx/identity-access-server/public/iam-store";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import type {AttachmentOperation,AttachmentPolicy} from "@erpx/files-server/public/attachments/types";
import type {CapabilityPurpose} from "@erpx/commercial-server/public/rules/packages";
import {checkPurchasedCapability, purchaseCommandBoundary, observePurchaseResults, companyPurchaseReadLocks} from "@erpx/commercial-server/public/purchase-command-boundary";
import {commercePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import {workContextGuards} from '@erpx/workflow-server/public/command-guards';
import {financeDeferredEffectStatements} from "@erpx/finance-server/public/finance-transactions";
import {crmPurchaseSourceReadLocks,requireCRMCurrentAuthority} from "@erpx/crm-server/adapters/purchases";
import {nativeCrmReadFirst,nativeCrmGuard} from './native-crm-read';

type Target={kind:"account"|"opportunity";id:string};
export type CRMAttachmentPurchase={companyId:string;capability:"sales.crm";purpose:CapabilityPurpose;actor:WorkContext;target:Target;witness:string};
function sourceArgs(actor:WorkContext,target:Target){return target.kind==="account"?[target.id,actor.companyId,actor.branchId,actor.userId,actor.branchId,actor.departmentId,actor.departmentId]:[target.id,actor.companyId,actor.branchId,actor.branchId,actor.departmentId,actor.departmentId];}
export async function crmAttachmentPurchaseScope(database:SqlDatabase,actor:WorkContext,policy:Pick<AttachmentPolicy,"targetType"|"purposeKey">,id:string,purpose:CapabilityPurpose="settle-existing"):Promise<CRMAttachmentPurchase|null>{
 if(!["crm_account","crm_opportunity"].includes(policy.targetType)||await commercePackageEnforcementMode()==="disabled")return null;
 const target:Target={kind:policy.targetType==="crm_account"?"account":"opportunity",id},row=await nativeCrmReadFirst<{witness:string|null}>(target.kind==="account"?'crm_rd_attachment_account_source':'crm_rd_attachment_opportunity_source',sourceArgs(actor,target),database);
 if(!row?.witness)throw new ApiError(404,"ATTACHMENT_TARGET_NOT_FOUND","The original CRM file source is unavailable in this Company.");
 return {companyId:actor.companyId,capability:"sales.crm",purpose,actor,target,witness:row.witness};
}
export async function authorizeCRMAttachmentPurchase(database:SqlDatabase,actor:WorkContext,policy:AttachmentPolicy,id:string,operation:AttachmentOperation){
 const scope=await crmAttachmentPurchaseScope(database,actor,policy,id,operation==="read"?"history":"settle-existing");if(!scope)return;
 await requireCRMCurrentAuthority(database,actor,[operation==="read"?"commerce.read":"commerce.sales"],`crm-file-read:${randomUUID()}`);
 await checkPurchasedCapability(database,await commercePackageEnforcementMode(),scope);
}
export async function crmAttachmentSourceReadLocks(database:SqlDatabase,scopes:readonly CRMAttachmentPurchase[]){
 if(!scopes.length||await commercePackageEnforcementMode()==="disabled")return [];
 const locks=[...new Set(scopes.map(scope=>scope.companyId))].sort().map(companyId=>companyPurchaseReadLocks(database,companyId));
 return [...locks.map(items=>items[0]),...await crmPurchaseSourceReadLocks(database),...locks.flatMap(items=>items.slice(1))];
}
export async function crmAttachmentCommandBoundary(database:SqlDatabase,scopes:readonly CRMAttachmentPurchase[]){
 const mode=await commercePackageEnforcementMode();if(mode==="disabled"||!scopes.length)return undefined;
 const unique=[...new Map(scopes.map(scope=>[`${scope.companyId}:${scope.target.kind}:${scope.target.id}:${scope.purpose}`,scope])).values()],boundaries=unique.map(scope=>{const key=`crm-file-purchase:${randomUUID()}`;return {key,companyId:scope.companyId,boundary:purchaseCommandBoundary(database,mode,key,scope)!};});
 const guards=async (phase:string)=>(await Promise.all(unique.map(async scope=>{const actor=scope.actor,key=`crm-file-${phase}:${randomUUID()}`;return [...workContextGuards(database,actor,key),...iamMutationGuards(database,actor,key),nativeCrmGuard('crm_guard_attachment_file_authority',key,"crm-file-authority",[actor.assignmentId,actor.userId,actor.role,actor.companyId,actor.branchId,actor.departmentId],database,actor.companyId),nativeCrmGuard(scope.target.kind==="account"?'crm_guard_attachment_file_account_source':'crm_guard_attachment_file_opportunity_source',key,"crm-file-source",[...sourceArgs(actor,scope.target),scope.witness],database,actor.companyId),await nativeClearCommandAssertions(database, actor.companyId, key)];}))).flat();
 return {before:[...boundaries.flatMap(item=>item.boundary.before),...await guards("before")],after:[...financeDeferredEffectStatements(database),...await guards("after"),...boundaries.flatMap(item=>item.boundary.after),...await Promise.all(boundaries.map(item=>nativeClearCommandAssertions(database, item.companyId, item.key)))],observe:mode==="shadow"?observePurchaseResults:undefined};
}
export function crmAttachmentFailure(error:unknown){let cause=error;for(let depth=0;depth<5&&cause&&typeof cause==="object";depth++){const value=cause as {code?:string;detail?:string;cause?:unknown};if(value.code==="23514"&&value.detail?.includes("crm-file-")){const failure=new ApiError(409,"CRM_ATTACHMENT_CHANGED","The original CRM file source or authority changed. Refresh before retrying.");failure.cause=cause;return failure;}cause=value.cause;}return null;}
