import 'server-only';
import { nativeClearCommandAssertions } from '@erpx/collaboration-server/public/native/native-command-assertions';
import {randomUUID} from 'node:crypto';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {requireQueuedCommandAuthority} from '@erpx/identity-access-server/public/queued-command-authority';
import {iamMutationGuards} from '@erpx/identity-access-server/public/iam-store';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import type {AttachmentOperation,AttachmentPolicy} from '@erpx/files-server/public/attachments/types';
import type {CapabilityPurpose} from '@erpx/commercial-server/public/rules/packages';
import {companyPurchaseReadLocks, checkPurchasedCapability, primePurchaseBoundary, observePurchaseResults} from '@erpx/commercial-server/public/purchase-boundary-client';
import {commercePackageEnforcementMode} from '@erpx/commercial-server/adapters/development-package-enforcement';
import {workContextGuards} from '@erpx/workflow-server/public/command-guards';
import {commerceCompleteOwnerSourceReadLocks} from '@erpx/commerce-server/public/owner-source-locks';
import {portalReleaseAllowed} from './portal-release-gate';
import {nativeOwnerGuard,nativeOwnerReadFirst} from './native-owner-read';
import {customerPortalSourceReadLocks} from '@erpx/customer-authority-server/adapters/portal-source-locks';
import {financeDeferredEffectStatements} from '@erpx/finance-server/public/finance-transactions';
export type PortalAttachmentPurchase={companyId:string;capability:'sales.portal';purpose:CapabilityPurpose;actor:WorkContext;targetId:string;external:boolean;witness:string};
const sourceArgs=(scope:Pick<PortalAttachmentPurchase,'external'|'actor'|'targetId'|'companyId'>)=>scope.external?[scope.actor.userId,scope.actor.email.toLowerCase(),scope.targetId,scope.companyId,scope.actor.email.toLowerCase()]:[scope.targetId,scope.companyId,scope.actor.branchId,scope.actor.branchId,scope.actor.departmentId,scope.actor.departmentId];
const staffAuthorityArgs=(scope:PortalAttachmentPurchase)=>[scope.actor.assignmentId,scope.actor.userId,scope.actor.role,scope.actor.assignmentId,scope.actor.userId,scope.actor.role,scope.targetId,scope.companyId];
export async function portalAttachmentPurchaseScope(database:SqlDatabase,actor:WorkContext,policy:Pick<AttachmentPolicy,'targetType'|'purposeKey'>,id:string,operation?:AttachmentOperation):Promise<PortalAttachmentPurchase|null>{
 if(policy.targetType!=='customer_access_binding'||await commercePackageEnforcementMode()==='disabled')return null;
 const external=actor.role==='external_customer'&&actor.assignmentId===`customer-portal:${id}`,scope={companyId:actor.companyId,capability:'sales.portal' as const,purpose:operation==='read'||operation==='revoke-history'?'history' as const:'settle-existing' as const,actor,targetId:id,external},witness=await nativeOwnerReadFirst<string>(external?'customer_authority_rd_portal_purchase_witness_external':'customer_authority_rd_portal_purchase_witness_staff',sourceArgs(scope),database,actor.holdingSlug,'witness');
 if(!witness)throw new ApiError(404,'PORTAL_ATTACHMENT_TARGET_NOT_FOUND','The actual verified customer binding and document are unavailable.');return {...scope,witness};
}
export async function authorizePortalAttachmentPurchase(database:SqlDatabase,actor:WorkContext,policy:AttachmentPolicy,id:string,operation:AttachmentOperation){
 const scope=await portalAttachmentPurchaseScope(database,actor,policy,id,operation);if(!scope)return;
 if(!scope.external){if(operation!=='read')throw new ApiError(403,'PORTAL_ATTACHMENT_FORBIDDEN','Only the original verified customer may add evidence.');await requireQueuedCommandAuthority(database,actor,'commerce.read').catch(async error=>{if(error instanceof ApiError&&error.status===403)return requireQueuedCommandAuthority(database,actor,'support.read');throw error;});if(!await nativeOwnerReadFirst<boolean>('customer_authority_rd_portal_attachment_staff_authority',staffAuthorityArgs(scope),database,actor.holdingSlug,'allowed'))throw new ApiError(403,'PORTAL_ATTACHMENT_FORBIDDEN','Current staff authority does not permit this customer evidence.');}
 if(!await portalReleaseAllowed(database,scope.companyId,scope.actor.holdingSlug))throw new ApiError(403,'FEATURE_COMING_SOON','Customer access is not released for this Company.');
 await checkPurchasedCapability(database,await commercePackageEnforcementMode(),scope);
}
export async function portalAttachmentSourceReadLocks(database:SqlDatabase,scopes:readonly PortalAttachmentPurchase[]){
 if(!scopes.length||await commercePackageEnforcementMode()==='disabled')return [];
 const locks=[...new Set(scopes.map(scope=>scope.companyId))].sort().map(company=>companyPurchaseReadLocks(database,company));return [...locks.map(items=>items[0]),...(await commerceCompleteOwnerSourceReadLocks(database)),...customerPortalSourceReadLocks(database),...locks.flatMap(items=>items.slice(1))];
}
export async function portalAttachmentCommandBoundary(database:SqlDatabase,scopes:readonly PortalAttachmentPurchase[]){
 const mode=await commercePackageEnforcementMode();if(mode==='disabled'||!scopes.length)return undefined;
 const unique=[...new Map(scopes.map(scope=>[`${scope.companyId}:${scope.targetId}:${scope.purpose}:${scope.actor.userId}`,scope])).values()],boundaries=await Promise.all(unique.map(async scope=>{const key=`portal-file-purchase:${randomUUID()}`;return {key,companyId:scope.companyId,boundary:(await primePurchaseBoundary(database,mode,key,scope))!};}));
 const guards=async (phase:string)=>(await Promise.all(unique.map(async scope=>{const key=`portal-file-${phase}:${randomUUID()}`;return [await nativeOwnerGuard(scope.external?'customer_authority_gd_portal_file_source_external':'customer_authority_gd_portal_file_source_staff',key,'portal-file-source',[...sourceArgs(scope),scope.witness],database,scope.actor.holdingSlug),...(scope.external?[]:[...workContextGuards(database,scope.actor,key),...iamMutationGuards(database,scope.actor,key),await nativeOwnerGuard('customer_authority_gd_portal_file_staff_authority',key,'portal-file-staff',staffAuthorityArgs(scope),database,scope.actor.holdingSlug)]),await nativeOwnerGuard('customer_authority_gd_portal_file_release',key,'portal-file-release',[scope.companyId],database,scope.actor.holdingSlug),await nativeClearCommandAssertions(database, scope.companyId, key)];}))).flat();
 return {before:[...boundaries.flatMap(item=>item.boundary.before),...await guards('before')],after:[...financeDeferredEffectStatements(database),...await guards('after'),...boundaries.flatMap(item=>item.boundary.after),...await Promise.all(boundaries.map(item=>nativeClearCommandAssertions(database, item.companyId, item.key)))],observe:mode==='shadow'?observePurchaseResults:undefined};
}
export function portalAttachmentFailure(error:unknown){let cause=error;for(let depth=0;depth<5&&cause&&typeof cause==='object';depth++){const value=cause as {code?:string;detail?:string;cause?:unknown};if(value.code==='23514'&&value.detail?.includes('portal-file-'))return new ApiError(409,'PORTAL_ATTACHMENT_CHANGED','The original customer binding, document, account or package changed. Review before retrying.');cause=value.cause;}return null;}
