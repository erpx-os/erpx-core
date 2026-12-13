import 'server-only';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {requireQueuedCommandAuthority} from '@erpx/identity-access-server/public/queued-command-authority';
import {checkPurchasedCapability, readPurchasedAccesses} from '@erpx/commercial-server/public/purchase-command-boundary';
import {commercePackageEnforcementMode} from '@erpx/commercial-server/adapters/development-package-enforcement';
import {portalReleaseAllowed} from './portal-release-gate';
import {nativeOwnerReadFirst} from './native-owner-read';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
type BindingSource={id:string;company_id:string;branch_id:string;department_id:string|null;created_by:string;version:number;source_state:string;identity:string;image:string};
async function source(database:SqlDatabase,actor:WorkContext,id:string){
 const row=await nativeOwnerReadFirst<BindingSource>('customer_authority_rd_portal_purchase_source',[id,actor.companyId,actor.branchId,actor.branchId,actor.departmentId,actor.departmentId],database,actor.holdingSlug);
 if(!row)throw new ApiError(404,'CUSTOMER_ACCESS_NOT_FOUND','Customer access request not found in this scope.');return row;
}
async function current(database:SqlDatabase,actor:WorkContext,review=false){
 const bound=await requireQueuedCommandAuthority(database,actor,'commerce.read');await requireQueuedCommandAuthority(database,bound,'commerce.sales');if(review)await requireQueuedCommandAuthority(database,bound,'commerce.approve');
 if(!await portalReleaseAllowed(database,actor.companyId,actor.holdingSlug))throw new ApiError(403,'FEATURE_COMING_SOON','Customer access is not released for this Company.');return bound;
}
export async function customerAccessPurchaseControls(database:SqlDatabase,actor:WorkContext){
 const mode=await commercePackageEnforcementMode();if(mode==='disabled')return undefined;await current(database,actor);const access=(await readPurchasedAccesses(database,mode,actor.companyId,['sales.portal']))['sales.portal'];return {newWork:access.newWork,settleExisting:access.settleExisting,history:access.history,revision:access.revision};
}
export async function requireCustomerAccessPurchasedRead(database:SqlDatabase,actor:WorkContext,id?:string){
 const mode=await commercePackageEnforcementMode();if(mode==='disabled')return;await current(database,actor);if(id)await source(database,actor,id);await checkPurchasedCapability(database,mode,{companyId:actor.companyId,capability:'sales.portal',purpose:'history'});
}
