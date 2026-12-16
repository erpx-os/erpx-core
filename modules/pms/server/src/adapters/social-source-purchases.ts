import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import type {StaffActor} from '@erpx/operations-server/public/staff-policy';
import {readPurchasedAccesses, checkPurchasedCapability} from '@erpx/commercial-server/public/purchase-boundary-client';
import {pmsPackageEnforcementMode} from '@erpx/commercial-server/adapters/development-package-enforcement';
import {nativeCommercialCapabilityPredicate} from '@erpx/commercial-server/public/purchased-capability-sql';
import type {CapabilityPurpose} from '@erpx/commercial-server/public/rules/packages';
import {scheduledFeaturePredicate} from '@erpx/pms-server/adapters/feature-availability';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {nativePmsReadAll, nativePmsReadFirst} from './native-pms-read';

const capabilities=['pms.reservations','pms.front-desk','pms.rooms','pms.housekeeping','pms.guest-accounts','pms.night-audit'] as const;
const capabilityByKind:Readonly<Record<string,typeof capabilities[number]>>={reservation:'pms.reservations',stay:'pms.front-desk',room:'pms.rooms',block:'pms.rooms',task:'pms.housekeeping',guest_account:'pms.guest-accounts',refund:'pms.guest-accounts',correction:'pms.guest-accounts',transfer:'pms.guest-accounts',shift:'pms.guest-accounts',night:'pms.night-audit'};
/** Closed aliases selected by the Social owner. A financial history fallback
 * is limited to actual guest accounts/transfers; it never licenses Hotel work. */
export async function pmsSocialSourcePurchasePredicate(purpose:CapabilityPurpose){
 const purchased=async(capability:string)=>await nativeCommercialCapabilityPredicate('social_pms_source.company_id',capability,purpose,'social_purchase_actor.now_ms');
 const financial=purpose==='history'?`social_pms_source.kind IN('guest_account','transfer') AND iam_role_allows(social_purchase_actor.role,social_pms_source.company_id,'finance.read') AND ${scheduledFeaturePredicate('social_pms_source.company_id','finance')} AND (${await purchased('finance.hotel-posting')} OR ${await purchased('finance.accounting')})`:'FALSE';
 let hotel='CASE social_pms_source.kind';
 for(const [kind,capability] of Object.entries(capabilityByKind))hotel+=` WHEN '${kind}' THEN ${await purchased(capability)}`;
 hotel+=' ELSE FALSE END';
 return `((${scheduledFeaturePredicate('social_pms_source.company_id','pms')} AND (${hotel})) OR (${financial}))`;
}
/** Resolve only native persisted same-Company sources. Original PMS source
 * IAM/participant policy is independently repeated by Social before effects. */
export async function pmsSocialSourcePurchaseScopes(database:SqlDatabase,actor:Pick<StaffActor,'companyId'|'role'>,ids:readonly string[],purpose:CapabilityPurpose){
 const mode=await pmsPackageEnforcementMode();if(mode==='disabled'||!ids.length)return [];
 const rows=(await nativePmsReadAll<{id:string;kind:string}>('pms_rd_social_purchase_sources',[actor.companyId,JSON.stringify(ids)],database)).results;
 if(rows.length!==new Set(ids).size)throw new ApiError(404,'POST_NOT_FOUND','This post is unavailable.');
 const access=await readPurchasedAccesses(database,mode,actor.companyId,[...capabilities,'finance.hotel-posting','finance.accounting']);
 const allowed=(capability:string)=>purpose==='new-work'?access[capability].newWork:purpose==='settle-existing'?access[capability].settleExisting:access[capability].history;
 const scopes=new Set<string>();
 for(const row of rows){let capability:string|undefined=capabilityByKind[row.kind];if(!capability)throw new ApiError(404,'POST_NOT_FOUND','This post is unavailable.');
  if(!allowed(capability)&&purpose==='history'&&['guest_account','transfer'].includes(row.kind)&&await nativePmsReadFirst('pms_rd_social_finance_read',[actor.role,actor.companyId],database))capability=['finance.hotel-posting','finance.accounting'].find(allowed)??capability;
  await checkPurchasedCapability(database,mode,{companyId:actor.companyId,capability,purpose});scopes.add(capability);
 }
 if(mode==='enforced'&&!await nativePmsReadFirst(process.env.NODE_ENV==='production'
   ? purpose==='new-work'?'pms_rd_social_source_release_prod_new':purpose==='settle-existing'?'pms_rd_social_source_release_prod_settle':'pms_rd_social_source_release_prod_history'
   : purpose==='new-work'?'pms_rd_social_source_release_new':purpose==='settle-existing'?'pms_rd_social_source_release_settle':'pms_rd_social_source_release_history',
   [actor.role,actor.companyId,JSON.stringify(ids)],database))throw new ApiError(403,'FEATURE_COMING_SOON','The original Hotel source is not currently released.');
 return [...scopes].map(capability=>({mode,companyId:actor.companyId,capability,purpose}));
}
