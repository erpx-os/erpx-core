import 'server-only';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {currentAssignmentReadScope} from '@erpx/identity-access-server/public/record-source-authority';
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
import {planLearningKind} from './native-learning-plan';
import {executeNativeFirst,nativeStatement} from '@erpx/platform-runtime-server/public/native-plan';

export function isLearningAttachmentReadTarget(target:string){return target==='learning_course'||target==='learning_assignment';}
const identity=(actor:WorkContext)=>JSON.stringify(actor);
function changed(){return new ApiError(409,'LEARNING_FILE_READ_CHANGED','The original course, learner evidence or current account changed during its private read.');}
async function image(database:SqlDatabase,companyId:string,type:string,id:string){
 return executeNativeFirst<string>(database,await planLearningKind('learning_rd_attachment_read_image',[type,id,companyId,type,id,type,id]));
}
/** Learners keep their original self/material access and certificate identity.
 * No full People package, HR module or extra document-manager role is added. */
export async function withLearningAttachmentContentRead<Result extends {object:StoredFile}>(owner:SqlDatabase,actor:WorkContext,linkId:string,selected:AttachmentReadRoute,read:(database:SqlDatabase)=>Promise<Result>,authorize:(database:SqlDatabase,source:AttachmentReadSource)=>Promise<unknown>):Promise<Result>{
 if(!isLearningAttachmentReadTarget(selected.targetType))throw changed();
 if(!isTransactionalSqlDatabase(owner))throw new ApiError(503,'LEARNING_FILE_READ_TRANSACTION_REQUIRED','Private learning bytes require their complete fresh source-leased read transaction.');
 const context=identity(actor);type Outcome={kind:'read';result:Result}|{kind:'denied';error:unknown};
 const outcome:Outcome=await owner.transaction(async database=>{
  const purchase=companyPurchaseReadLocks(database,actor.companyId);
  await lockPackageSettlementSources(database);
  await database.batch([nativeStatement(database,await planLearningKind('learning_lock_attachment_read_sources',[])),attachmentPrivateReadSourceLocks(database),...privateFileDenialAuthoritySourceLocks(database)]);
  await lockQueuedCommandAuthority(database);await lockScheduledFeatureSources(database);await database.batch(purchase.slice(1));
  const source=await attachmentReadSource(database,actor.companyId,linkId);assertAttachmentReadRoute(selected,source);if(!source)throw changed();
  const before=await image(database,actor.companyId,source.targetType,source.targetId),currentScope=await currentAssignmentReadScope(actor,'workforce_actor_scope'),hrCurrent=actor.iam?.hrAppointmentVersion!==undefined,currentKind=actor.authority?hrCurrent?'learning_rd_attachment_current_authority_hr':'learning_rd_attachment_current_authority':hrCurrent?'learning_rd_attachment_current_hr':'learning_rd_attachment_current_plain',initiallyCurrent=!!await executeNativeFirst(database,await planLearningKind(currentKind,[actor.companyId,actor.branchId,actor.departmentId,...currentScope.args]));
  const deniedAuthority=initiallyCurrent?null:await privateFileDenialAuthorityWitness(database,actor),checkpoint=new Set((await attachmentDeniedReadAudits(database,actor,linkId)).map(event=>event.id));
  const check=async(authorizeSource:boolean,denial=false)=>{
   if(identity(actor)!==context)throw changed();
   if(denial&&!initiallyCurrent){if(await privateFileDenialAuthorityWitness(database,actor)!==deniedAuthority)throw changed();}
   else try{await requirePrivateAttachmentReaderCurrent(database,actor);}catch(error){if(error instanceof ApiError&&error.code==='ATTACHMENT_FILE_READ_CHANGED')throw changed();throw error;}
   if(authorizeSource)await authorize(database,source);
   const after=await attachmentReadSource(database,actor.companyId,linkId);assertAttachmentReadRoute(source,after);
   if(after?.witness!==source.witness||await image(database,actor.companyId,source.targetType,source.targetId)!==before)throw changed();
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
