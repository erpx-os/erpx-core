import 'server-only';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {privateFileDenialAuthorityWitness,privateFileDenialAuthoritySourceLocks} from '@erpx/identity-access-server/public/private-file-denial-authority';
import {currentAssignmentReadScope} from '@erpx/identity-access-server/public/record-source-authority';
import {attachmentDeniedReadAudits} from '@erpx/files-server/public/attachment-denied-read-audits';
import {lockQueuedCommandAuthority} from '@erpx/identity-access-server/public/queued-command-authority';
import {lockScheduledFeatureSources} from '@erpx/pms-server/public/scheduled-feature-source-locks';
import {attachmentPrivateReadSourceLocks,attachmentReadSource,assertAttachmentReadRoute,attachmentReadChanged,requirePrivateAttachmentReaderCurrent,bufferedAttachmentRead,type AttachmentReadRoute,type AttachmentReadSource} from '@erpx/files-server/public/private-attachment-reads';
import {isTransactionalSqlDatabase,type SqlDatabase,type StoredFile} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {requireLegalAttachmentReadPreparation,deferLegalAttachmentReadCheck} from '@erpx/legal-server/public/attachment-read-parent';
import {denied} from '@erpx/legal-server/adapters/attachment-read-state';
import {inLegalCanonicalDocumentReadUnit,legalSourceWitness} from '@erpx/legal-server/adapters/purchases';
import {nativeLegalLock,LEGAL_LOCK_CANONICAL_ATTACHMENT} from './native-legal-lock';
import {nativeLegalReadAll,nativeLegalReadFirst} from './native-legal-read';

const identity=(actor:WorkContext)=>JSON.stringify([actor.holdingId,actor.companyId,actor.userId,actor.email,actor.assignmentId,actor.role,actor.branchId,actor.departmentId,actor.scope,actor.assignmentScope,actor.modules,actor.authority??null,actor.iam??null]);
const parents=new WeakMap<SqlDatabase,string>();
const deniedReadParents=new WeakMap<SqlDatabase,boolean>();
/** Only the standalone reader records this after observing the one actual
 * original Files denial. Complete mutation/read parents cannot inherit it. */
export function legalCanonicalDenialReadAuthority(database:SqlDatabase,actor:WorkContext){return parents.get(database)===identity(actor)&&deniedReadParents.has(database)?deniedReadParents.get(database)?'current':'unchanged-invalid':null;}
export async function prepareLegalCanonicalAttachmentParentRead(database:SqlDatabase,actor:WorkContext){
 requireLegalAttachmentReadPreparation(database,actor.companyId);
 await nativeLegalLock(database, LEGAL_LOCK_CANONICAL_ATTACHMENT).run();
 parents.set(database,identity(actor));
}
/** Finish every business owner lease before acquiring shared File/IAM leases. */
export async function prepareLegalCanonicalAttachmentSharedSources(database:SqlDatabase){await attachmentPrivateReadSourceLocks(database).run();await database.batch(privateFileDenialAuthoritySourceLocks(database));await lockQueuedCommandAuthority(database);await lockScheduledFeatureSources(database);}
async function image(database:SqlDatabase,actor:WorkContext,id:string){const original=await legalSourceWitness(database,actor,id);if(!original)return null;return (await nativeLegalReadAll<{image:string}>('legal_rd_canonical_attachment_image',[original,id,actor.companyId],database)).results[0]?.image??null;}
/** Stored text and legacy evidence can bypass FileStore. Their actual Legal
 * source still belongs to the same final whole-parent source check. */
export async function deferLegalCanonicalDocumentSourceRead(database:SqlDatabase,actor:WorkContext,itemId:string){
 if(parents.get(database)!==identity(actor))throw new ApiError(503,'LEGAL_CANONICAL_READ_PARENT_REQUIRED','Canonical Legal bytes require their original complete read parent.');
 const before=await image(database,actor,itemId);if(!before)throw new ApiError(404,'LEGAL_NOT_FOUND','The original Legal source is unavailable.');
 deferLegalAttachmentReadCheck(database,actor.companyId,async()=>{if(parents.get(database)!==identity(actor)||await image(database,actor,itemId)!==before)throw attachmentReadChanged();});
}
export async function withLegalCanonicalAttachmentContentRead<Result extends {object:StoredFile}>(owner:SqlDatabase,actor:WorkContext,linkId:string,selected:AttachmentReadRoute,
 read:(database:SqlDatabase)=>Promise<Result>,authorize:(database:SqlDatabase,source:AttachmentReadSource)=>Promise<unknown>):Promise<Result>{
 if(selected.targetType!=='legal_item')throw attachmentReadChanged();
 type Outcome={kind:'read';result:Result}|{kind:'denied';error:unknown};
 const execute=async(database:SqlDatabase,standalone=false):Promise<Outcome>=>{
  if(parents.get(database)!==identity(actor))throw new ApiError(503,'LEGAL_CANONICAL_READ_PARENT_REQUIRED','Canonical Legal bytes require their original complete read parent.');
  const before=await attachmentReadSource(database,actor.companyId,linkId);assertAttachmentReadRoute(selected,before);if(!before)throw attachmentReadChanged();const original=await image(database,actor,before.targetId);if(!original)throw new ApiError(404,'ATTACHMENT_TARGET_NOT_FOUND','The original Legal document is unavailable.');
  const current=await currentAssignmentReadScope(actor,'workforce_actor_scope'),scopeKind=['legal_rd_canonical_current_scope_base','legal_rd_canonical_current_scope_auth','legal_rd_canonical_current_scope_hr','legal_rd_canonical_current_scope_both'][(actor.authority?1:0)+(actor.iam?.hrAppointmentVersion!==undefined?2:0)],initiallyCurrent=standalone&&!!await nativeLegalReadFirst(scopeKind,[actor.companyId,actor.branchId,actor.departmentId,...current.args],database);
  const invalidAuthority=standalone&&!initiallyCurrent?await privateFileDenialAuthorityWitness(database,actor):null;
  const checkpoint=standalone?new Set((await attachmentDeniedReadAudits(database,actor,linkId)).map(event=>event.id)):null;let result:Result;
  try{result=await read(database);}catch(error){
   if(!checkpoint||!(error instanceof ApiError)||!([403,404].includes(error.status)||error.status===423&&error.code==='ATTACHMENT_NOT_AVAILABLE'||denied(error)))throw error;
   const added=(await attachmentDeniedReadAudits(database,actor,linkId)).filter(event=>!checkpoint.has(event.id));if(added.length!==1||added[0].reason!==error.code)throw error;
   deniedReadParents.set(database,initiallyCurrent);
   deferLegalAttachmentReadCheck(database,actor.companyId,async()=>{
    if(parents.get(database)!==identity(actor))throw attachmentReadChanged();if(initiallyCurrent)await requirePrivateAttachmentReaderCurrent(database,actor);else if(await privateFileDenialAuthorityWitness(database,actor)!==invalidAuthority)throw attachmentReadChanged();
    const after=await attachmentReadSource(database,actor.companyId,linkId);assertAttachmentReadRoute(before,after);if(after?.witness!==before.witness||await image(database,actor,before.targetId)!==original)throw attachmentReadChanged();
    const retained=(await attachmentDeniedReadAudits(database,actor,linkId)).find(event=>event.id===added[0].id);if(retained?.witness!==added[0].witness)throw attachmentReadChanged();
   });return {kind:'denied',error};
  }
  const bytes=await result.object.arrayBuffer();
  deferLegalAttachmentReadCheck(database,actor.companyId,async()=>{if(parents.get(database)!==identity(actor))throw attachmentReadChanged();await requirePrivateAttachmentReaderCurrent(database,actor);await authorize(database,before);const after=await attachmentReadSource(database,actor.companyId,linkId);assertAttachmentReadRoute(before,after);if(after?.witness!==before.witness||await image(database,actor,before.targetId)!==original)throw attachmentReadChanged();});
  return {kind:'read',result:bufferedAttachmentRead(result,bytes)};
 };
 const unwrap=(outcome:Outcome)=>{if(outcome.kind==='denied')throw outcome.error;return outcome.result;};
 if(parents.get(owner)===identity(actor))return unwrap(await execute(owner));
 if(!isTransactionalSqlDatabase(owner))throw new ApiError(503,'LEGAL_CANONICAL_READ_PARENT_REQUIRED','An arbitrary active snapshot cannot inherit canonical Legal bytes.');
 return unwrap(await inLegalCanonicalDocumentReadUnit(owner,actor,'legal.read',database=>execute(database,true)));
}
