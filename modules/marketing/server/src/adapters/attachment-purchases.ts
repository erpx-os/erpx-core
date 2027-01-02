import "server-only";
import contract from './marketing-select-head.json' with {type:'json'};
import { nativeClearCommandAssertions } from '@erpx/collaboration-server/public/native/native-command-assertions';
import {randomUUID} from "node:crypto";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {iamMutationGuards} from "@erpx/identity-access-server/public/iam-store";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import type {AttachmentOperation,AttachmentPolicy} from "@erpx/files-server/public/attachments/types";
import type {CapabilityPurpose} from "@erpx/commercial-server/public/rules/packages";
import {checkPurchasedCapability, primePurchaseBoundary, observePurchaseResults, companyPurchaseReadLocks} from "@erpx/commercial-server/public/purchase-boundary-client";
import {commercePackageEnforcementMode} from "@erpx/commercial-server/public/development-package-enforcement";
import {assertionPlan} from "@erpx/workflow-server/public/command-assertions";
import {workContextGuards} from '@erpx/workflow-server/public/command-guards';
import {financeDeferredEffectStatements} from "@erpx/finance-server/public/finance-transactions";
import {marketingPurchaseSourceReadLocks,requireMarketingCurrentAuthority} from "@erpx/marketing-server/adapters/purchases";
import {nativeMarketingPlan,nativeMarketingReadFirst} from "./native-marketing-read";
import {nativeMarketingGuard} from "./native-marketing-guard";

const fill = (template: string, values: Record<string, string>): string =>
 template.replace(/\{([A-Za-z]+)\}/g, (_match, key: string) => values[key] ?? _match);
type Target={kind:"asset"|"campaign";id:string};
export type MarketingAttachmentPurchase={companyId:string;capability:"sales.marketing";purpose:CapabilityPurpose;actor:WorkContext;target:Target;witness:string;approverRequired:boolean};
const sourceKind=(kind:Target["kind"])=>kind==="asset"?'marketing-attachment-source-asset':'marketing-attachment-source-campaign';
export async function marketingAttachmentPurchaseScope(database:SqlDatabase,actor:WorkContext,policy:Pick<AttachmentPolicy,"targetType"|"purposeKey">,id:string,operation?:AttachmentOperation):Promise<MarketingAttachmentPurchase|null>{
 if(!["marketing_asset","marketing_campaign"].includes(policy.targetType)||await commercePackageEnforcementMode()==="disabled")return null;
 const target:Target={kind:policy.targetType==="marketing_asset"?"asset":"campaign",id},row=await nativeMarketingReadFirst<{witness:string|null}>(sourceKind(target.kind),{recordId:id,companyId:actor.companyId},database);
 if(!row?.witness)throw new ApiError(404,"ATTACHMENT_TARGET_NOT_FOUND","The original Marketing file source is unavailable in this Company.");
 return {companyId:actor.companyId,capability:"sales.marketing",purpose:operation==="read"||operation==="revoke-history"?"history":operation==="withdraw"||operation==="revoke"?"settle-existing":(target.kind==="asset"||policy.purposeKey==="creative"?"new-work":"settle-existing"),actor,target,witness:row.witness,approverRequired:operation==="revoke"||operation==="revoke-history"};
}
export async function authorizeMarketingAttachmentPurchase(database:SqlDatabase,actor:WorkContext,policy:AttachmentPolicy,id:string,operation:AttachmentOperation){
 const scope=await marketingAttachmentPurchaseScope(database,actor,policy,id,operation);if(!scope)return;
 await requireMarketingCurrentAuthority(database,actor,[operation==="read"?"records.read":"records.write"],`marketing-file-read:${randomUUID()}`);
 if(scope.approverRequired){
  const current=await nativeMarketingReadFirst<{allowed:boolean}>('marketing-attachment-reviewer',{assignmentId:actor.assignmentId,userId:actor.userId,role:actor.role,companyId:actor.companyId,branchId:actor.branchId,departmentId:actor.departmentId},database);
  if(!current?.allowed)throw new ApiError(403,"PUBLICATION_APPROVER_REQUIRED","An authorized reviewer must revoke public media.");
 }
 await checkPurchasedCapability(database,await commercePackageEnforcementMode(),scope);
}
export async function marketingAttachmentSourceReadLocks(database:SqlDatabase,scopes:readonly MarketingAttachmentPurchase[]){
 if(!scopes.length||await commercePackageEnforcementMode()==="disabled")return [];
 const locks=[...new Set(scopes.map(scope=>scope.companyId))].sort().map(companyId=>companyPurchaseReadLocks(database,companyId));
 return [...locks.map(items=>items[0]),...await marketingPurchaseSourceReadLocks(database),...locks.flatMap(items=>items.slice(1))];
}
export async function marketingAttachmentCommandBoundary(database:SqlDatabase,scopes:readonly MarketingAttachmentPurchase[]){
 const mode=await commercePackageEnforcementMode();if(mode==="disabled"||!scopes.length)return undefined;
 const unique=[...new Map(scopes.map(scope=>[`${scope.companyId}:${scope.target.kind}:${scope.target.id}:${scope.purpose}:${scope.approverRequired}`,scope])).values()],boundaries=await Promise.all(unique.map(async scope=>{const key=`marketing-file-purchase:${randomUUID()}`;return {key,companyId:scope.companyId,boundary:(await primePurchaseBoundary(database,mode,key,scope))!};}));
 const guards=async (phase:string)=>(await Promise.all(unique.map(async scope=>{const actor=scope.actor,key=`marketing-file-${phase}:${randomUUID()}`,source=await nativeMarketingPlan(sourceKind(scope.target.kind),{recordId:scope.target.id,companyId:scope.companyId});return [...workContextGuards(database,actor,key),...iamMutationGuards(database,actor,key),nativeMarketingGuard(database,key,`marketing-file-${phase}-authority`,'marketing_guard_file_authority',[actor.assignmentId,actor.userId,actor.role,actor.companyId,actor.branchId,actor.departmentId]),...(scope.approverRequired?[nativeMarketingGuard(database,key,`marketing-file-${phase}-reviewer`,'marketing_guard_attachment_reviewer',[actor.assignmentId,actor.userId,actor.role,actor.assignmentId,actor.userId,actor.role,actor.companyId,actor.branchId,actor.departmentId])]:[]),nativeMarketingGuard(database,key,`marketing-file-${phase}-module`,'marketing_guard_module_member_exists',[actor.assignmentId]),assertionPlan(database,key,"marketing-file-source",{sql:fill(contract.nativePlanJsonbWitnessFrame,{plan:source.sql}),values:[...source.values,scope.witness]}),await nativeClearCommandAssertions(database, actor.companyId, key)];}))).flat();
 return {before:[...boundaries.flatMap(item=>item.boundary.before),...await guards("before")],after:[...financeDeferredEffectStatements(database),...await guards("after"),...boundaries.flatMap(item=>item.boundary.after),...await Promise.all(boundaries.map(item=>nativeClearCommandAssertions(database, item.companyId, item.key)))],observe:mode==="shadow"?observePurchaseResults:undefined};
}
export function marketingAttachmentFailure(error:unknown){let cause=error;for(let depth=0;depth<5&&cause&&typeof cause==="object";depth++){const value=cause as {code?:string;detail?:string;cause?:unknown};if(value.code==="23514"&&value.detail?.includes("marketing-file-")){const failure=new ApiError(409,"MARKETING_ATTACHMENT_CHANGED","The original Marketing file source or authority changed. Refresh before retrying.");failure.cause=cause;return failure;}cause=value.cause;}return null;}
