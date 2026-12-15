import 'server-only';
import { nativeClearCommandAssertions } from '@erpx/collaboration-server/public/native/native-command-assertions';
import {randomUUID} from 'node:crypto';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {assignmentReadSql} from '@erpx/identity-access-server/public/record-source-authority';
import {requireQueuedCommandAuthority} from '@erpx/identity-access-server/public/queued-command-authority';
import {iamMutationGuards} from '@erpx/identity-access-server/public/iam-store';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import type {AttachmentOperation,AttachmentPolicy} from '@erpx/files-server/public/attachments/types';
import type {CapabilityPurpose} from '@erpx/commercial-server/public/rules/packages';
import {checkPurchasedCapability, primePurchaseBoundary, observePurchaseResults, companyPurchaseReadLocks} from '@erpx/commercial-server/public/purchase-boundary-client';
import {commercePackageEnforcementMode} from '@erpx/commercial-server/adapters/development-package-enforcement';
import {workContextGuards} from '@erpx/workflow-server/public/command-guards';
import {financeDeferredEffectStatements} from '@erpx/finance-server/public/finance-transactions';
import { scheduledFeaturePredicate } from "@erpx/pms-server/public/feature-availability";
import {hasModuleAccess} from '@erpx/platform-catalogue/module-access';
import {ecommerceCommerceSourceReadLocks} from '@erpx/ecommerce-server/adapters/commerce-source-locks';
import {LOCK_COMMERCE_PRODUCTS,ecommerceNativeLock} from './ecommerce-read-tail-r3-sources';
import {nativeEcommercePlan,nativeEcommerceReadFirst,nativeEcommerceR33Read,nativeEcommerceR33Guard,RD_FILE_ALLOWED,RD_FILE_REVIEWER,GD_FILE_AUTHORITY,GD_FILE_REVIEW,GD_FILE_MODULE} from './attachments-operational-facts';
import {assertionPlan} from '@erpx/workflow-server/public/command-assertions';

export type EcommerceAttachmentPurchase={companyId:string;capability:'sales.ecommerce';purpose:CapabilityPurpose;actor:WorkContext;id:string;witness:string;approverRequired:boolean};
export async function ecommerceAttachmentPurchaseScope(database:SqlDatabase,actor:WorkContext,policy:Pick<AttachmentPolicy,'targetType'|'purposeKey'>,id:string,operation?:AttachmentOperation):Promise<EcommerceAttachmentPurchase|null>{
 if(policy.targetType!=='ecommerce_listing'||await commercePackageEnforcementMode()==='disabled')return null;
 const row=await nativeEcommerceReadFirst<{witness:string}>(database,'ecommerce_rd_listing_witness',[id,actor.companyId]),witness=row?.witness;if(!witness)throw new ApiError(404,'ATTACHMENT_TARGET_NOT_FOUND','The actual Ecommerce listing file source is unavailable in this Company.');
 return {companyId:actor.companyId,capability:'sales.ecommerce',purpose:operation==='read'||operation==='revoke-history'?'history':operation==='withdraw'||operation==='revoke'||policy.purposeKey!=='listing_media'?'settle-existing':'new-work',actor,id,witness,approverRequired:operation==='revoke'||operation==='revoke-history'};
}
export async function authorizeEcommerceAttachmentPurchase(database:SqlDatabase,actor:WorkContext,policy:AttachmentPolicy,id:string,operation:AttachmentOperation){
 const scope=await ecommerceAttachmentPurchaseScope(database,actor,policy,id,operation);if(!scope)return;
 if(!hasModuleAccess(actor.modules,'ecommerce'))throw new ApiError(403,'MODULE_FORBIDDEN','The original selected assignment cannot access Ecommerce.');
 await requireQueuedCommandAuthority(database,actor,operation==='read'?'commerce.read':'commerce.sales');
 const allowed=await (await nativeEcommerceR33Read(database,RD_FILE_ALLOWED,{featurePredicate:await scheduledFeaturePredicate('ecommerce_file.company_id','ecommerce')},[actor.assignmentId,actor.companyId,actor.companyId])).first<boolean>('allowed');if(!allowed)throw new ApiError(403,'ECOMMERCE_ACCESS_CHANGED','The original Ecommerce module or release is unavailable.');
 if(scope.approverRequired){const review=await (await nativeEcommerceR33Read(database,RD_FILE_REVIEWER,{assignmentRecordsReview:await assignmentReadSql('ecommerce_file_review','records.review'),assignmentCommerceApprove:await assignmentReadSql('ecommerce_file_review','commerce.approve')},[actor.assignmentId,actor.userId,actor.role,actor.assignmentId,actor.userId,actor.role,actor.companyId,actor.branchId,actor.departmentId])).first<boolean>('allowed');if(!review)throw new ApiError(403,'PUBLICATION_APPROVER_REQUIRED','An authorized reviewer must revoke public media.');}
 await checkPurchasedCapability(database,await commercePackageEnforcementMode(),scope);
}
/** Lightweight local leases: no Files service or complete Ecommerce application
 * import can create a policy initialization cycle. Listing bind is a writer. */
export async function ecommerceAttachmentSourceReadLocks(database:SqlDatabase,scopes:readonly EcommerceAttachmentPurchase[]){
 if(!scopes.length||await commercePackageEnforcementMode()==='disabled')return [];
 const locks=[...new Set(scopes.map(scope=>scope.companyId))].sort().map(company=>companyPurchaseReadLocks(database,company));return [...locks.map(items=>items[0]),...ecommerceCommerceSourceReadLocks(database),ecommerceNativeLock(database,LOCK_COMMERCE_PRODUCTS),...locks.flatMap(items=>items.slice(1))];
}
export async function ecommerceAttachmentCommandBoundary(database:SqlDatabase,scopes:readonly EcommerceAttachmentPurchase[]){
 const mode=await commercePackageEnforcementMode();if(mode==='disabled'||!scopes.length)return undefined;
 const unique=[...new Map(scopes.map(scope=>[`${scope.companyId}:${scope.id}:${scope.purpose}:${scope.approverRequired}`,scope])).values()],boundaries=await Promise.all(unique.map(async scope=>{const key=`ecommerce-file-purchase:${randomUUID()}`;return {key,companyId:scope.companyId,boundary:(await primePurchaseBoundary(database,mode,key,scope))!};}));
 const guards=async (phase:string)=>(await Promise.all(unique.map(async scope=>{const actor=scope.actor,key=`ecommerce-file-${phase}:${randomUUID()}`,witnessPlan=await nativeEcommercePlan('ecommerce_rd_listing_witness',[scope.id,scope.companyId]);return [...workContextGuards(database,actor,key),...iamMutationGuards(database,actor,key),nativeEcommerceR33Guard(database,key,'ecommerce-file-authority',GD_FILE_AUTHORITY,{assignmentCommerceSales:await assignmentReadSql('ecommerce_file_scope','commerce.sales')},[actor.assignmentId,actor.userId,actor.role,actor.companyId,actor.branchId,actor.departmentId]),...(scope.approverRequired?[nativeEcommerceR33Guard(database,key,'ecommerce-file-review',GD_FILE_REVIEW,{assignmentRecordsReview:await assignmentReadSql('ecommerce_file_review','records.review'),assignmentCommerceApprove:await assignmentReadSql('ecommerce_file_review','commerce.approve')},[actor.assignmentId,actor.userId,actor.role,actor.assignmentId,actor.userId,actor.role,actor.companyId,actor.branchId,actor.departmentId])]:[]),nativeEcommerceR33Guard(database,key,'ecommerce-file-module',GD_FILE_MODULE,{featurePredicate:await scheduledFeaturePredicate('ecommerce_file_release.company_id','ecommerce')},[actor.assignmentId,scope.companyId,scope.companyId]),assertionPlan(database,key,'ecommerce-file-source',{sql:`(${witnessPlan.sql})::jsonb=?::jsonb`,values:[scope.id,scope.companyId,scope.witness]}),await nativeClearCommandAssertions(database, actor.companyId, key)];}))).flat();
 return {before:[...boundaries.flatMap(item=>item.boundary.before),...await guards('before')],after:[...financeDeferredEffectStatements(database),...await guards('after'),...boundaries.flatMap(item=>item.boundary.after),...await Promise.all(boundaries.map(item=>nativeClearCommandAssertions(database, item.companyId, item.key)))],observe:mode==='shadow'?observePurchaseResults:undefined};
}
export function ecommerceAttachmentFailure(error:unknown){let cause=error;for(let depth=0;depth<5&&cause&&typeof cause==='object';depth++){const value=cause as {code?:string;detail?:string;cause?:unknown};if(value.code==='23514'&&value.detail?.includes('ecommerce-file-')){const failure=new ApiError(409,'ECOMMERCE_ATTACHMENT_CHANGED','The actual Ecommerce listing file source or current authority changed. Refresh before retrying.');failure.cause=cause;return failure;}cause=value.cause;}return null;}
