import 'server-only';
import {executeWithNativeEffects} from "@erpx/workflow-server/public/native-workflow-evidence";
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {privateFileDenialAuthorityWitness,privateFileDenialAuthoritySourceLocks} from '@erpx/identity-access-server/public/private-file-denial-authority';
import {lockQueuedCommandAuthority} from '@erpx/identity-access-server/public/queued-command-authority';
import {lockScheduledFeatureSources} from '@erpx/pms-server/public/scheduled-feature-source-locks';
import {companyPurchaseReadLocks} from '@erpx/commercial-server/public/purchase-command-boundary';
import {lockPackageSettlementSources} from '@erpx/commercial-server/public/package-locks';
import {flushFinanceDeferredEffects} from '@erpx/finance-server/public/finance-transactions';
import {assetsSettlementFinancialAssetReadLocks} from '@erpx/finance-server/public/assets-settlement-sources';
import {maintenancePurchaseSourceReadLocks} from '@erpx/maintenance-server/adapters/purchase-sources';
import {maintenanceAttachmentReadSourceImage} from '@erpx/maintenance-server/adapters/attachment-read-sources';
import {isTransactionalSqlDatabase,type SqlDatabase,type StoredFile} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {attachmentDeniedReadAudits} from '@erpx/files-server/public/attachment-denied-read-audits';
import {attachmentReadSource,attachmentPrivateReadSourceLocks,assertAttachmentReadRoute,requirePrivateAttachmentReaderCurrent,bufferedAttachmentRead,type AttachmentReadRoute,type AttachmentReadSource} from '@erpx/files-server/public/private-attachment-reads';
import {assetOwnerSourceImage} from '@erpx/assets-server/adapters/purchases';
import {nativeAssetsLock,nativeAssetsReadFirst} from './native-assets-read';

export function isAssetAttachmentReadTarget(target:string){return target==='asset'||target==='maintenance_work';}
const identity=(actor:WorkContext)=>JSON.stringify(actor);
function changed(){return new ApiError(409,'ASSET_FILE_READ_CHANGED','The original Asset or Maintenance evidence source changed during its private read.');}
function image(database:SqlDatabase,actor:WorkContext,source:AttachmentReadRoute){
 return source.targetType==='asset'?assetOwnerSourceImage(database,actor,{kind:'asset',id:source.targetId}):maintenanceAttachmentReadSourceImage(database,actor.companyId,source.targetId);
}
/** Preserve original module/record/source scope, including Assets-only Finance
 * lineage. Neither a purchase nor a physical custody role grants File access. */
export async function withAssetAttachmentContentRead<Result extends {object:StoredFile}>(owner:SqlDatabase,actor:WorkContext,linkId:string,selected:AttachmentReadRoute,read:(database:SqlDatabase)=>Promise<Result>,authorize:(database:SqlDatabase,source:AttachmentReadSource)=>Promise<unknown>):Promise<Result>{
 if(!isAssetAttachmentReadTarget(selected.targetType))throw changed();
 if(!isTransactionalSqlDatabase(owner))throw new ApiError(503,'ASSET_FILE_READ_TRANSACTION_REQUIRED','Private Asset and Maintenance bytes require their complete fresh source-leased read transaction.');
 const context=identity(actor);type Outcome={kind:'read';result:Result}|{kind:'denied';error:unknown};
 const outcome:Outcome=await owner.transaction(async database=>{
  const purchase=companyPurchaseReadLocks(database,actor.companyId);
  await lockPackageSettlementSources(database);
  await executeWithNativeEffects(database,[await nativeAssetsLock('asset-lock-attachment-read',{},database),...maintenancePurchaseSourceReadLocks(database),...(selected.targetType==='asset'?assetsSettlementFinancialAssetReadLocks(database):[]),attachmentPrivateReadSourceLocks(database),...privateFileDenialAuthoritySourceLocks(database)],{db:database,companyId:actor.companyId});
  await lockQueuedCommandAuthority(database);await lockScheduledFeatureSources(database);await database.batch(purchase.slice(1));
  const source=await attachmentReadSource(database,actor.companyId,linkId);assertAttachmentReadRoute(selected,source);if(!source)throw changed();
  const before=await image(database,actor,source),iam=actor.iam,authority=actor.authority,hasHr=iam?.hrAppointmentVersion!==undefined;
  const actorKind=authority?(hasHr?'asset-attachment-actor-current-authority-hr':'asset-attachment-actor-current-authority'):(hasHr?'asset-attachment-actor-current-hr':'asset-attachment-actor-current-base');
  const initiallyCurrent=!!await nativeAssetsReadFirst(actorKind,{companyId:actor.companyId,branchId:actor.branchId??undefined,departmentId:actor.departmentId??undefined,assignmentId:actor.assignmentId,userId:actor.userId,role:actor.role,assignmentVersion:authority?.assignmentVersion??iam?.queuedAssignmentVersion??undefined,roleRevision:iam?.roleRevision??undefined,sessionId:authority?.sessionId??undefined,identityVersion:iam?.identityVersion??undefined,emergencyUntil:iam?.emergencyUntil??undefined,...(authority?{revision:authority.revision}:{}),...(hasHr?{hrAppointmentVersion:iam?.hrAppointmentVersion}:{})},database);
  const deniedAuthority=initiallyCurrent?null:await privateFileDenialAuthorityWitness(database,actor),checkpoint=new Set((await attachmentDeniedReadAudits(database,actor,linkId)).map(event=>event.id));
  const check=async(authorizeSource:boolean,denial=false)=>{
   if(identity(actor)!==context)throw changed();
   if(denial&&!initiallyCurrent){if(await privateFileDenialAuthorityWitness(database,actor)!==deniedAuthority)throw changed();}
   else try{await requirePrivateAttachmentReaderCurrent(database,actor);}catch(error){if(error instanceof ApiError&&error.code==='ATTACHMENT_FILE_READ_CHANGED')throw changed();throw error;}
   if(authorizeSource)await authorize(database,source);
   const after=await attachmentReadSource(database,actor.companyId,linkId);assertAttachmentReadRoute(source,after);
   if(after?.witness!==source.witness||await image(database,actor,source)!==before)throw changed();
  };
  let result:Result;
  try{result=await read(database);}catch(error){
   if(!(error instanceof ApiError)||!([403,404].includes(error.status)||(error.status===423&&error.code==='ATTACHMENT_NOT_AVAILABLE')||(error.status===503&&error.code==='FILE_UNAVAILABLE')))throw error;
   const denied=(await attachmentDeniedReadAudits(database,actor,linkId)).filter(event=>!checkpoint.has(event.id));
   if(denied.length!==1||denied[0].reason!==error.code)throw error;
   await flushFinanceDeferredEffects(database);await check(false,true);
   if((await attachmentDeniedReadAudits(database,actor,linkId)).find(event=>event.id===denied[0].id)?.witness!==denied[0].witness)throw changed();
   return {kind:'denied',error};
  }
  if(!before)throw changed();
  const bytes=await result.object.arrayBuffer();await flushFinanceDeferredEffects(database);await check(true);return {kind:'read',result:bufferedAttachmentRead(result,bytes)};
 });
 if(outcome.kind==='denied')throw outcome.error;return outcome.result;
}
