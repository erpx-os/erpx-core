import 'server-only';
import {executeNativeFirst} from '@erpx/platform-runtime-server/public/native-plan';
import {manufacturingPurchaseSourceReadLocks} from '@erpx/manufacturing-server/adapters/purchases';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {privateFileDenialAuthorityWitness,privateFileDenialAuthoritySourceLocks} from '@erpx/identity-access-server/public/private-file-denial-authority';
import {lockQueuedCommandAuthority} from '@erpx/identity-access-server/public/queued-command-authority';
import {lockScheduledFeatureSources} from '@erpx/pms-server/public/scheduled-feature-source-locks';
import {companyPurchaseReadLocks} from '@erpx/commercial-server/public/purchase-command-boundary';
import {lockPackageSettlementSources} from '@erpx/commercial-server/public/package-locks';
import {flushFinanceDeferredEffects} from '@erpx/finance-server/public/finance-transactions';
import {isTransactionalSqlDatabase,type SqlDatabase,type StoredFile} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {attachmentDeniedReadAudits} from '@erpx/files-server/public/attachment-denied-read-audits';
import {attachmentReadSource,attachmentPrivateReadSourceLocks,assertAttachmentReadRoute,requirePrivateAttachmentReaderCurrent,bufferedAttachmentRead,type AttachmentReadRoute,type AttachmentReadSource} from '@erpx/files-server/public/private-attachment-reads';
import {nativeManufacturingLock,nativeManufacturingPlan,nativeManufacturingReadFirst,planLockEffects} from './native-manufacturing-read';

export function isManufacturingAttachmentReadTarget(target:string){return target==='manufacturing_spec'||target==='production_run'||target==='planning_scenario';}
/** Each target plans one exact registered native image statement on the owner
 * route (binds [id, companyId]) on the caller's open unit, keeping the
 * `.first<string>('image')` column semantics. */
async function manufacturingAttachmentReadSourceImage(database:SqlDatabase,companyId:string,target:string,id:string){
 if(!isManufacturingAttachmentReadTarget(target))throw new Error('MANUFACTURING_FILE_SOURCE_TARGET_REQUIRED');
 const kind=target==='manufacturing_spec'?'attachment-specification-image':target==='planning_scenario'?'attachment-scenario-image':'attachment-order-image';
 return executeNativeFirst<string>(database,await nativeManufacturingPlan(kind,{id,companyId}),'image');
}
const identity=(actor:WorkContext)=>JSON.stringify(actor);
function changed(){return new ApiError(409,'MANUFACTURING_FILE_READ_CHANGED','The original production evidence, planning lineage or current account changed during its private read.');}
/** Native Manufacturing/Planning records retain their full original File
 * authority, included foundations and private document identity. */
export async function withManufacturingAttachmentContentRead<Result extends {object:StoredFile}>(owner:SqlDatabase,actor:WorkContext,linkId:string,selected:AttachmentReadRoute,read:(database:SqlDatabase)=>Promise<Result>,authorize:(database:SqlDatabase,source:AttachmentReadSource)=>Promise<unknown>):Promise<Result>{
 if(!isManufacturingAttachmentReadTarget(selected.targetType))throw changed();
 if(!isTransactionalSqlDatabase(owner))throw new ApiError(503,'MANUFACTURING_FILE_READ_TRANSACTION_REQUIRED','Private production bytes require their complete fresh source-leased read transaction.');
 const context=identity(actor);type Outcome={kind:'read';result:Result}|{kind:'denied';error:unknown};
 const outcome:Outcome=await owner.transaction(async database=>{
  const purchase=companyPurchaseReadLocks(database,actor.companyId);
  await lockPackageSettlementSources(database);
  await database.batch(await planLockEffects([...manufacturingPurchaseSourceReadLocks(database,true),...await nativeManufacturingLock('manufacturing_lock_attachment_sources',[],database),attachmentPrivateReadSourceLocks(database),...privateFileDenialAuthoritySourceLocks(database)]));
  await lockQueuedCommandAuthority(database);await lockScheduledFeatureSources(database);await database.batch(purchase.slice(1));
  const source=await attachmentReadSource(database,actor.companyId,linkId);assertAttachmentReadRoute(selected,source);if(!source)throw changed();
   const before=await manufacturingAttachmentReadSourceImage(database,actor.companyId,source.targetType,source.targetId),iam=actor.iam,authority=actor.authority,hasHr=iam?.hrAppointmentVersion!==undefined;
   const actorKind=authority?(hasHr?'attachment-actor-current-authority-hr':'attachment-actor-current-authority'):(hasHr?'attachment-actor-current-hr':'attachment-actor-current-base');
   const initiallyCurrent=!!await nativeManufacturingReadFirst(actorKind,{companyId:actor.companyId,branchId:actor.branchId??undefined,departmentId:actor.departmentId??undefined,assignmentId:actor.assignmentId,userId:actor.userId,role:actor.role,assignmentVersion:authority?.assignmentVersion??iam?.queuedAssignmentVersion??undefined,roleRevision:iam?.roleRevision??undefined,sessionId:authority?.sessionId??undefined,identityVersion:iam?.identityVersion??undefined,emergencyUntil:iam?.emergencyUntil??undefined,...(authority?{revision:authority.revision}:{}),...(hasHr?{hrAppointmentVersion:iam?.hrAppointmentVersion}:{})},database);
  const deniedAuthority=initiallyCurrent?null:await privateFileDenialAuthorityWitness(database,actor),checkpoint=new Set((await attachmentDeniedReadAudits(database,actor,linkId)).map(event=>event.id));
  const check=async(authorizeSource:boolean,denial=false)=>{
   if(identity(actor)!==context)throw changed();
   if(denial&&!initiallyCurrent){if(await privateFileDenialAuthorityWitness(database,actor)!==deniedAuthority)throw changed();}
   else try{await requirePrivateAttachmentReaderCurrent(database,actor);}catch(error){if(error instanceof ApiError&&error.code==='ATTACHMENT_FILE_READ_CHANGED')throw changed();throw error;}
   if(authorizeSource)await authorize(database,source);
   const after=await attachmentReadSource(database,actor.companyId,linkId);assertAttachmentReadRoute(source,after);
   if(after?.witness!==source.witness||await manufacturingAttachmentReadSourceImage(database,actor.companyId,source.targetType,source.targetId)!==before)throw changed();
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
