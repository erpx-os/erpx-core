import 'server-only';
import { nativeClearCommandAssertions } from '@erpx/collaboration-server/public/native/native-command-assertions';
import {randomUUID} from 'node:crypto';
import {hasModuleAccess} from '@erpx/platform-catalogue/module-access';
import type {EcommercePurchaseControls} from '@erpx/ecommerce-ui/lib/purchase-controls';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {requireQueuedCommandAuthority} from '@erpx/identity-access-server/public/queued-command-authority';
import {commerceOwnerTransaction,deferCommerceOwnerCheck} from '@erpx/commerce-server/public/purchase-boundary';
import {checkPurchasedCapability, readPurchasedAccesses, primePurchaseBoundary, runPurchaseBoundary} from '@erpx/commercial-server/public/purchase-boundary-client';
import {commercePackageEnforcementMode} from '@erpx/commercial-server/adapters/development-package-enforcement';
import { scheduledFeaturePredicate } from "@erpx/pms-server/public/feature-availability";
import {holdingResources} from '../../../../../platform/runtime/server/src/public/runtime';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {RD_PURCHASE_MODULE_ASSIGNMENT,RD_PURCHASE_RECEIPT,RD_PURCHASE_RELEASE,nativeEcommerceR33Read} from './attachments-operational-facts';
import {RD_SOURCE_CART,RD_SOURCE_CHANNEL,RD_SOURCE_LISTING,RD_SOURCE_CHECKOUT,ecommerceNativeRead} from './ecommerce-read-tail-r3-sources';
type Target={kind:'channel'|'listing'|'cart'|'checkout';id:string};
type Source={company_id:string;branch_id:string|null;department_id:string|null;version:number;identity:string;image:string};
export type EcommercePurchaseCommand={operation:string;key:string;id:string;purpose:'new-work'|'settle-existing';review?:boolean;before?:Target;after:Target};
/** Closed owner joins use actual stored identities, including the exact native
 * Sales order. A channel label or supplied product name grants no authority. */
async function source(database:SqlDatabase,actor:WorkContext,target:Target){
 const kind=target.kind==='channel'?RD_SOURCE_CHANNEL:target.kind==='listing'?RD_SOURCE_LISTING:target.kind==='checkout'?RD_SOURCE_CHECKOUT:RD_SOURCE_CART;
 const row=await ecommerceNativeRead(database,kind,[target.id]).first<Source>();
 if(!row||row.company_id!==actor.companyId||target.kind!=='channel'&&target.kind!=='listing'&&(actor.branchId&&row.branch_id!==actor.branchId||actor.departmentId&&row.department_id!==actor.departmentId))throw new ApiError(404,'ECOMMERCE_SOURCE_NOT_FOUND','The actual Ecommerce source is unavailable in this workspace.');
 return row;
}
async function current(database:SqlDatabase,actor:WorkContext,review=false,read=false){
 if(!hasModuleAccess(actor.modules,'ecommerce'))throw new ApiError(403,'MODULE_FORBIDDEN','Your current role cannot access E-commerce.');
 const bound=await requireQueuedCommandAuthority(database,actor,read?'commerce.read':'commerce.sales');
 if(review)await requireQueuedCommandAuthority(database,bound,'commerce.approve');
 const selected=await (await nativeEcommerceR33Read(database,RD_PURCHASE_MODULE_ASSIGNMENT,{},[actor.assignmentId,actor.companyId])).first();
 if(!selected)throw new ApiError(403,'ECOMMERCE_ACCESS_CHANGED','The selected assignment no longer permits Ecommerce.');
 if(!await (await nativeEcommerceR33Read(database,RD_PURCHASE_RELEASE,{featurePredicate:scheduledFeaturePredicate('ecommerce_release.company_id','ecommerce')},[actor.companyId])).first<boolean>('allowed'))throw new ApiError(403,'FEATURE_COMING_SOON','Ecommerce is not released for this Company.');
 return bound;
}
export async function requireEcommercePurchasedRead(database:SqlDatabase,actor:WorkContext,target?:Target){
 const mode=await commercePackageEnforcementMode();if(mode==='disabled')return;
 await current(database,actor,false,true);if(target)await source(database,actor,target);
 await checkPurchasedCapability(database,mode,{companyId:actor.companyId,capability:'sales.ecommerce',purpose:'history'});
}
export async function ecommercePurchaseControls(database:SqlDatabase,actor:WorkContext):Promise<EcommercePurchaseControls|undefined>{
 const mode=await commercePackageEnforcementMode();if(mode==='disabled')return undefined;await current(database,actor,false,true);const access=(await readPurchasedAccesses(database,mode,actor.companyId,['sales.ecommerce']))['sales.ecommerce'];
 const permitted=async(permission:string)=>requireQueuedCommandAuthority(database,actor,permission).then(()=>true).catch(error=>{if(error instanceof ApiError&&error.status===403)return false;throw error;}),write=await permitted('commerce.sales'),review=write&&await permitted('commerce.approve');
 return {newWork:access.newWork&&write,settleExisting:access.settleExisting&&write,history:access.history,revision:access.revision,canReview:review};
}
/** Only the original complete owner unit may encompass child Sales/Stock/
 * Finance commands. Supplied arbitrary transactions cannot defer our checks. */
export async function withEcommercePurchasedCommand<Result extends Record<string,unknown>>(actor:WorkContext,command:EcommercePurchaseCommand,run:(database:SqlDatabase)=>Promise<Result>,provided?:SqlDatabase){
 const mode=await commercePackageEnforcementMode(),owner=(await holdingResources(actor.holdingId)).write;
 if(mode==='disabled')return run(provided??owner);
 if(provided)throw new ApiError(503,'ECOMMERCE_COMPOSITION_REQUIRED','Ecommerce requires its complete owned Holding handoff.');
 return commerceOwnerTransaction(owner,actor,async database=>{
  const bound=await current(database,actor,command.review),prior=await (await nativeEcommerceR33Read(database,RD_PURCHASE_RECEIPT,{},[command.key,command.operation,command.id,actor.userId,actor.companyId])).first(),before=command.before?await source(database,actor,command.before):null;
  if(prior&&!command.before)await source(database,actor,command.after);
  const scope={companyId:actor.companyId,capability:'sales.ecommerce',purpose:prior?'history' as const:command.purpose},key=`ecommerce-purchase:${randomUUID()}`,boundary=(await primePurchaseBoundary(database,mode,key,scope))!;
  await checkPurchasedCapability(database,mode,scope);await runPurchaseBoundary(database,boundary.before);
  const result=await run(database),after=await source(database,actor,command.after);
  if(before&&command.before?.kind===command.after.kind&&before.identity!==after.identity||!prior&&(typeof result.version!=='number'||Number(after.version)!==result.version))throw new ApiError(409,'ECOMMERCE_SOURCE_CHANGED','The original Ecommerce handoff changed before commit.');
  deferCommerceOwnerCheck(database,actor,async()=>{
   await current(database,bound,command.review);
   const final=await source(database,actor,command.after);
   if(final.image!==after.image)throw new ApiError(409,'ECOMMERCE_SOURCE_CHANGED','The original Ecommerce source changed after its owner effects.');
   const observed=await runPurchaseBoundary(database,[...boundary.after,await nativeClearCommandAssertions(database, actor.companyId, key)]);boundary.observe?.(observed);
  });
  return result;
 });
}
