import 'server-only';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {isInitiallyCurrent} from './attachment-current';
import {lockQueuedCommandAuthority} from '@erpx/identity-access-server/public/queued-command-authority';
import {privateFileDenialAuthoritySourceLocks,privateFileDenialAuthorityWitness} from '@erpx/identity-access-server/public/private-file-denial-authority';
import {lockScheduledFeatureSources} from '@erpx/pms-server/public/scheduled-feature-source-locks';
import {projectSocialAttachmentSourceReadLocks} from '@erpx/projects-server/public/social-purchase-sources';
import {socialPmsAttachmentSourceReadLocks} from '@erpx/pms-server/public/social-source-facts';
import {lockWorkOperationsSettlementSources} from '@erpx/operations-server/public/work-package-obligation-sources';
import {lockPackageSettlementSources} from '@erpx/commercial-server/public/package-locks';
import {companyPurchaseReadLocks} from '@erpx/commercial-server/public/purchase-command-boundary';
import {attachmentReadSource,attachmentPrivateReadSourceLocks,assertAttachmentReadRoute,requirePrivateAttachmentReaderCurrent,bufferedAttachmentRead,type AttachmentReadRoute,type AttachmentReadSource} from '@erpx/files-server/public/private-attachment-reads';
import {attachmentDeniedReadAudits} from '@erpx/files-server/public/attachment-denied-read-audits';
import {flushFinanceDeferredEffects} from '@erpx/finance-server/public/finance-transactions';
import {isTransactionalSqlDatabase,type SqlDatabase,type StoredFile} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {workSocialAttachmentSourceImage} from '@erpx/collaboration-server/adapters/work-social-purchases';
import {COLLABORATION_LOCK_MESSAGING_ATTACHMENT_AUDIENCE,COLLABORATION_LOCK_SOCIAL_ATTACHMENT_SOURCES,nativeCollaborationLock} from './native-collaboration-lock';
const identity=(actor:WorkContext)=>JSON.stringify([actor.holdingId,actor.companyId,actor.branchId,actor.departmentId,actor.userId,actor.email,actor.assignmentId,actor.role,actor.scope,actor.assignmentScope,actor.modules,actor.authority??null,actor.iam??null]);
function changed(){return new ApiError(409,'SOCIAL_FILE_READ_CHANGED','The private conversation file, its native source or current authority changed during its read.');}
export function isSocialAttachmentReadTarget(type:string):type is 'social_draft'|'social_post'{return type==='social_draft'||type==='social_post';}
async function leases(database:SqlDatabase,companyId:string){
 // Existing enabled command owners take a Company advisory before native
 // writes. The global settlement fence comes FIRST, excluding that lock cycle.
 await lockPackageSettlementSources(database);await lockWorkOperationsSettlementSources(database);
 const social=await nativeCollaborationLock(database,companyId,COLLABORATION_LOCK_SOCIAL_ATTACHMENT_SOURCES),audience=await nativeCollaborationLock(database,companyId,COLLABORATION_LOCK_MESSAGING_ATTACHMENT_AUDIENCE);
 await database.batch([social,audience,await projectSocialAttachmentSourceReadLocks(database),socialPmsAttachmentSourceReadLocks(database),attachmentPrivateReadSourceLocks(database),...privateFileDenialAuthoritySourceLocks(database)]);
 await lockQueuedCommandAuthority(database);await lockScheduledFeatureSources(database);await database.batch(companyPurchaseReadLocks(database,companyId).slice(1));
}
/** Fresh exact-owner read only. Original Files policy runs before any FileStore
 * access, and again after lazy bytes plus access-audit deferred effects. */
export async function withSocialAttachmentContentRead<Result extends {object:StoredFile}>(owner:SqlDatabase,actor:WorkContext,linkId:string,selected:AttachmentReadRoute,read:(database:SqlDatabase)=>Promise<Result>,authorize:(database:SqlDatabase,source:AttachmentReadSource)=>Promise<unknown>):Promise<Result>{
 if(!isSocialAttachmentReadTarget(selected.targetType))throw changed();
 if(!isTransactionalSqlDatabase(owner))throw new ApiError(503,'SOCIAL_FILE_READ_TRANSACTION_REQUIRED','Private conversation bytes require their fresh complete source-leased owner read.');
 const targetType=selected.targetType,context=identity(actor);type Outcome={kind:'read';result:Result}|{kind:'denied';error:unknown};
 const outcome=await owner.transaction<Outcome>(async database=>{
  await leases(database,actor.companyId);const source=await attachmentReadSource(database,actor.companyId,linkId);assertAttachmentReadRoute(selected,source);if(!source)throw changed();
  const before=await workSocialAttachmentSourceImage(database,actor.companyId,targetType,source.targetId);
  const initiallyCurrent=await isInitiallyCurrent(database,actor);
  const deniedAuthority=initiallyCurrent?null:await privateFileDenialAuthorityWitness(database,actor),checkpoint=new Set((await attachmentDeniedReadAudits(database,actor,linkId)).map(event=>event.id));
  const check=async(success:boolean)=>{
   if(identity(actor)!==context)throw changed();
   if(success||initiallyCurrent)await requirePrivateAttachmentReaderCurrent(database,actor);else if(await privateFileDenialAuthorityWitness(database,actor)!==deniedAuthority)throw changed();
   if(success)await authorize(database,source);
   const after=await attachmentReadSource(database,actor.companyId,linkId);assertAttachmentReadRoute(source,after);
   if(after?.witness!==source.witness||before!==await workSocialAttachmentSourceImage(database,actor.companyId,targetType,source.targetId))throw changed();
  };
  let result:Result;
  try{result=await read(database);}catch(error){
   if(!(error instanceof ApiError)||![403,404,423,503].includes(error.status))throw error;
   const denied=(await attachmentDeniedReadAudits(database,actor,linkId)).filter(event=>!checkpoint.has(event.id));if(denied.length!==1||denied[0].reason!==error.code)throw error;
   await flushFinanceDeferredEffects(database);await check(false);
   const retained=(await attachmentDeniedReadAudits(database,actor,linkId)).find(event=>event.id===denied[0].id);if(retained?.witness!==denied[0].witness)throw changed();return {kind:'denied',error};
  }
  const bytes=await result.object.arrayBuffer();await flushFinanceDeferredEffects(database);await check(true);return {kind:'read',result:bufferedAttachmentRead(result,bytes)};
 });
 if(outcome.kind==='denied')throw outcome.error;return outcome.result;
}
