import 'server-only';
import { nativeClearCommandAssertions } from '@erpx/collaboration-server/public/native/native-command-assertions';
import {randomUUID} from 'node:crypto';
import {isTransactionalSqlDatabase,type SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import type {PortalActor} from '@erpx/legal-server/domain/portal';
import type {LegalKind} from '@erpx/legal-server/domain/model';
import {legalKindCapability} from '@erpx/legal-server/domain/purchases';
import {legalItemPurchasePredicate,inLegalOwnerUnit,deferLegalOwnerCheck,legalSourceWitness} from '@erpx/legal-server/adapters/purchases';
import {checkPurchasedCapability, primePurchaseBoundary, runPurchaseBoundary} from '@erpx/commercial-server/public/purchase-boundary-client';
import {legalPackageEnforcementMode} from '@erpx/commercial-server/adapters/development-package-enforcement';
import {nativeCommercialCapabilityPredicate} from '@erpx/commercial-server/public/purchased-capability-sql';
import {legalPurchaseClockExistsSql} from './legal-read-tail-r29-sources';
import { scheduledFeaturePredicate } from "@erpx/pms-server/public/feature-availability";
import {engineeringVerificationPredicate,engineeringVerificationContext} from "@erpx/platform-administration-server/public/engineering-verification";
import {lockScheduledFeatureSources} from '@erpx/pms-server/public/scheduled-feature-source-locks';
import {attachmentPrivateReadSourceLocks} from '@erpx/files-server/public/private-attachment-reads';
import {nativeLegalLock,LEGAL_LOCK_PORTAL_PURCHASE} from './native-legal-lock';
import {nativeLegalReadFirst} from './native-legal-read';
export async function legalPortalPurchasePredicate(alias='i',strictHistory=false){
 if(!strictHistory&&await legalPackageEnforcementMode()!=='enforced')return 'TRUE';
 const clock='legal_portal_purchase_clock.now_ms';return legalPurchaseClockExistsSql('legal_portal_purchase_clock',`${await legalItemPurchasePredicate(alias,'history',clock)} AND ${await nativeCommercialCapabilityPredicate(`${alias}.company_id`,'legal.documents','history',clock)} AND ${await nativeCommercialCapabilityPredicate(`${alias}.company_id`,'legal.access','history',clock)} AND ${scheduledFeaturePredicate(`${alias}.company_id`,'legal')}`);
}
/* retire.legal.next-read-family-15: one gate owns the enrollment share and
   continuation dispatch formerly copied in both callers; unmatched shapes
   return null and the caller fails closed. */
export async function legalEnrollmentReadPlan(kinds:{open:string;enf:string;prod:string;eng:string}){const purchase=await legalPortalPurchasePredicate('i'),scheduled=scheduledFeaturePredicate('i.company_id','legal'),engContext=engineeringVerificationContext();let kind:string|null=null;let extra:string[]=[];if(purchase==='TRUE')kind=kinds.open;else if(scheduled==='TRUE')kind=kinds.enf;else if(process.env.NODE_ENV==='production'&&engineeringVerificationPredicate('engineering_subject.company_id')==='FALSE'&&scheduled.startsWith('EXISTS(')&&scheduled.includes("FROM company_feature_rollouts f WHERE f.company_id=i.company_id AND f.module_id='legal'")&&purchase.endsWith(`${scheduled})`))kind=kinds.prod;else if(engContext&&scheduled.includes('engineering_verification_contexts')&&purchase.endsWith(`${scheduled})`)){kind=kinds.eng;extra=['enf',scheduled];}return kind?{kind,extra}:null;}
export async function legalPortalSnapshotSourceImage(database:SqlDatabase,actor:PortalActor,id?:string){
 /* retire.legal.next-read-family-13: the enforced kind splices the scheduled
    segment legalPortalPurchasePredicate rendered inline as a trailing
    validated+stripped bind; both planners validate+strip it. */
 const enforced=await legalPackageEnforcementMode()==='enforced',kind=enforced?'legal_rd_portal_snapshot_image_enforced':'legal_rd_portal_snapshot_image_open';
 const row=await nativeLegalReadFirst<{image:string}>(kind,[actor.userId,actor.userId,actor.email,actor.userId,id??null,id??null,...(enforced?[scheduledFeaturePredicate('i.company_id','legal')]:[])],database);
 if(!row)throw new ApiError(503,'LEGAL_PORTAL_READ_UNAVAILABLE','The shared Legal collection could not be read.');
 return row.image;
}

async function share(database:SqlDatabase,actor:PortalActor,id:string){return nativeLegalReadFirst<{id:string;item_id:string;document_id:string;version:number;company_id:string;kind:LegalKind}>('legal_rd_portal_share_source',[id,actor.email,actor.userId],database);}
/** The external actor is authenticated by the normal verified-email Portal
 * context. Its actual share/token/source is revalidated inside the complete
 * existing owner unit; no Company assignment is fabricated for this user. */
export async function withLegalPortalPurchasedCommand<Result>(owner:SqlDatabase,actor:PortalActor,target:{shareId:string;key:string},run:(database:SqlDatabase)=>Promise<Result>,assertCurrent?:()=>Promise<void>){
 const mode=await legalPackageEnforcementMode();if(mode==='disabled'&&!assertCurrent)return run(owner);
 if(assertCurrent&&!isTransactionalSqlDatabase(owner))throw new ApiError(503,'LEGAL_PORTAL_TRANSACTION_REQUIRED','The current shared Legal command requires its original owned transaction.');
 const identified=await share(owner,actor,target.shareId);if(!identified)throw new ApiError(404,'LEGAL_SHARE_UNAVAILABLE','This share expired or is unavailable.');
 return inLegalOwnerUnit(owner,identified.company_id,async database=>{
  const before=await share(database,actor,target.shareId);if(!before||before.company_id!==identified.company_id||before.item_id!==identified.item_id||before.document_id!==identified.document_id)throw new ApiError(409,'LEGAL_SHARE_CHANGED','The actual shared Legal source changed.');
  const replay=!!await nativeLegalReadFirst('legal_rd_portal_receipt_owner',[target.key,actor.userId],database),purpose=replay?'history' as const:'settle-existing' as const,scopes=[legalKindCapability(before.kind),'legal.documents','legal.access'].map(capability=>({companyId:before.company_id,capability,purpose}));
  const boundaries=(await Promise.all(scopes.map(async scope=>{const key=`legal-portal-purchase:${randomUUID()}`,boundary=await primePurchaseBoundary(database,mode,key,scope);return boundary?[{key,boundary}]:[];}))).flat();for(const scope of scopes)await checkPurchasedCapability(database,mode,scope);await runPurchaseBoundary(database,boundaries.flatMap(item=>item.boundary.before));
  if(assertCurrent)await assertCurrent();
  const result=await run(database),expected=await legalSourceWitness(database,{companyId:before.company_id},before.item_id),expectedToken=await share(database,actor,target.shareId),expectedPortal=assertCurrent?await legalPortalSnapshotSourceImage(database,actor,target.shareId):null;if(!expectedToken)throw new ApiError(409,'LEGAL_SHARE_CHANGED','The current shared Legal source became unavailable.');
  deferLegalOwnerCheck(database,before.company_id,async()=>{const final=await share(database,actor,target.shareId);if(!final||final.company_id!==before.company_id||final.item_id!==before.item_id||final.document_id!==before.document_id||JSON.stringify(final)!==JSON.stringify(expectedToken)||expected!==await legalSourceWitness(database,{companyId:before.company_id},before.item_id))throw new ApiError(409,'LEGAL_SHARE_CHANGED','The shared Legal source or current token changed during its owner effects.');if(mode!=='disabled'&&!await nativeLegalReadFirst('legal_rd_portal_release_probe',[before.company_id],database))throw new ApiError(403,'LEGAL_SHARE_UNAVAILABLE','Legal is unavailable for this Company.');await runPurchaseBoundary(database,[...(await Promise.all(boundaries.map(async item=>[...item.boundary.after, await nativeClearCommandAssertions(database, before.company_id, item.key)]))).flat()]);if(assertCurrent){if(expectedPortal!==await legalPortalSnapshotSourceImage(database,actor,target.shareId))throw new ApiError(409,'LEGAL_SHARE_CHANGED','The completed shared Legal command source changed.');await assertCurrent();}});return result;
 },assertCurrent?async database=>{await database.batch([nativeLegalLock(database, LEGAL_LOCK_PORTAL_PURCHASE),attachmentPrivateReadSourceLocks(database)]);await lockScheduledFeatureSources(database);}:undefined);
}
export async function legalPortalPurchaseControls(database:SqlDatabase,actor:PortalActor,id:string){const mode=await legalPackageEnforcementMode();if(mode==='disabled')return;const source=await share(database,actor,id);if(!source)throw new ApiError(404,'LEGAL_SHARE_UNAVAILABLE','This share expired or is unavailable.');const {readPurchasedAccesses}=await import('@erpx/commercial-server/public/purchase-boundary-client'),codes=[legalKindCapability(source.kind),'legal.documents','legal.access'],access=await readPurchasedAccesses(database,mode,source.company_id,codes);return {settleExisting:codes.every(code=>access[code].settleExisting),history:codes.every(code=>access[code].history),revision:access[codes[0]].revision};}
