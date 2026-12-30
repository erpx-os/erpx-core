import 'server-only';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {currentAssignmentReadScope} from '@erpx/identity-access-server/public/record-source-authority';
import {lockQueuedCommandAuthority} from '@erpx/identity-access-server/public/queued-command-authority';
import {privateFileDenialAuthorityWitness,privateFileDenialAuthoritySourceLocks} from '@erpx/identity-access-server/public/private-file-denial-authority';
import {companyPurchaseReadLocks} from '@erpx/commercial-server/public/purchase-boundary-client';
import {lockPackageSettlementSources} from '@erpx/commercial-server/public/package-locks';
import {lockScheduledFeatureSources} from '@erpx/pms-server/public/scheduled-feature-source-locks';
import {flushFinanceDeferredEffects} from '@erpx/finance-server/public/finance-transactions';
import {executeWithNativeEffects} from '@erpx/workflow-server/public/native-workflow-evidence';
import {attachmentDeniedReadAudits} from '@erpx/files-server/public/attachment-denied-read-audits';
import {attachmentReadSource,attachmentPrivateReadSourceLocks,assertAttachmentReadRoute,requirePrivateAttachmentReaderCurrent,bufferedAttachmentRead,type AttachmentReadRoute,type AttachmentReadSource} from '@erpx/files-server/public/private-attachment-reads';
import {isTransactionalSqlDatabase,type SqlDatabase,type StoredFile} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {nativeCommerceReadFirst} from './native-commerce-read';

import {isCommerceAttachmentReadTarget,commerceAttachmentReadSourceLocks,commerceAttachmentReadSourceImage} from '@erpx/commerce-server/adapters/attachment-read-sources';
function changed(){return new ApiError(409,'COMMERCE_FILE_READ_CHANGED','The actual Commerce identity, original order or shipment, private evidence or selected authority changed during its read.');}
/** The complete original Files policy decides both Commerce source ownership and
 * purchased purpose. Raw native images stay private and cannot grant access. */
export async function withCommerceAttachmentContentRead<Result extends {object:StoredFile}>(owner:SqlDatabase,actor:WorkContext,linkId:string,selected:AttachmentReadRoute,read:(database:SqlDatabase)=>Promise<Result>,authorize:(database:SqlDatabase,source:AttachmentReadSource)=>Promise<unknown>):Promise<Result>{
 if(!isCommerceAttachmentReadTarget(selected.targetType))throw changed();const target=selected.targetType;
 if(!isTransactionalSqlDatabase(owner))throw new ApiError(503,'COMMERCE_FILE_READ_TRANSACTION_REQUIRED','Private Commerce bytes require their complete fresh owned read transaction.');
 const context=JSON.stringify(actor);type Outcome={kind:'read';result:Result}|{kind:'denied';error:unknown};
 const outcome:Outcome=await owner.transaction(async database=>{
  await lockPackageSettlementSources(database);
  await executeWithNativeEffects(database,[...commerceAttachmentReadSourceLocks(database),attachmentPrivateReadSourceLocks(database),...privateFileDenialAuthoritySourceLocks(database)],{db:database,companyId:actor.companyId});
  await lockQueuedCommandAuthority(database);await lockScheduledFeatureSources(database);await database.batch(companyPurchaseReadLocks(database,actor.companyId).slice(1));
  const source=await attachmentReadSource(database,actor.companyId,linkId);assertAttachmentReadRoute(selected,source);if(!source)throw changed();const before=await commerceAttachmentReadSourceImage(database,actor,target,source.targetId);
  const current=await currentAssignmentReadScope(actor,'workforce_actor_scope');const scopeKind=actor.authority?(actor.iam?.hrAppointmentVersion!==undefined?'commerce_rd_attachment_current_scope_authority_hr':'commerce_rd_attachment_current_scope_authority'):(actor.iam?.hrAppointmentVersion!==undefined?'commerce_rd_attachment_current_scope_hr':'commerce_rd_attachment_current_scope_base'),scopeBinds=actor.authority?(actor.iam?.hrAppointmentVersion!==undefined?29:25):(actor.iam?.hrAppointmentVersion!==undefined?23:19);if(3+current.args.length!==scopeBinds)throw new ApiError(503,'COMMERCE_FILE_READ_PLAN_INVALID','The native Commerce file-read scope plan is invalid.');const initiallyCurrent=!!await nativeCommerceReadFirst<Record<string,unknown>>(scopeKind,[actor.companyId,actor.branchId,actor.departmentId,...current.args],database,{userId:actor.userId,companyId:actor.companyId,assignmentId:actor.assignmentId}),deniedAuthority=initiallyCurrent?null:await privateFileDenialAuthorityWitness(database,actor),checkpoint=new Set((await attachmentDeniedReadAudits(database,actor,linkId)).map(event=>event.id));
  const check=async(authorizeSource:boolean,denial=false)=>{if(JSON.stringify(actor)!==context)throw changed();if(denial&&!initiallyCurrent){if(await privateFileDenialAuthorityWitness(database,actor)!==deniedAuthority)throw changed();}else await requirePrivateAttachmentReaderCurrent(database,actor);if(authorizeSource){if(!before)throw changed();await authorize(database,source);}const after=await attachmentReadSource(database,actor.companyId,linkId);assertAttachmentReadRoute(source,after);if(after?.witness!==source.witness||await commerceAttachmentReadSourceImage(database,actor,target,source.targetId)!==before)throw changed();};
  let result:Result;try{result=await read(database);}catch(error){if(!(error instanceof ApiError)||!([403,404].includes(error.status)||error.status===423&&error.code==='ATTACHMENT_NOT_AVAILABLE'||error.status===503&&error.code==='FILE_UNAVAILABLE'))throw error;const denied=(await attachmentDeniedReadAudits(database,actor,linkId)).filter(event=>!checkpoint.has(event.id));if(denied.length!==1||denied[0].reason!==error.code)throw error;await flushFinanceDeferredEffects(database);await check(false,true);if((await attachmentDeniedReadAudits(database,actor,linkId)).find(event=>event.id===denied[0].id)?.witness!==denied[0].witness)throw changed();return {kind:'denied',error};}
  const bytes=await result.object.arrayBuffer();await flushFinanceDeferredEffects(database);await check(true);return {kind:'read',result:bufferedAttachmentRead(result,bytes)};
 });if(outcome.kind==='denied')throw outcome.error;return outcome.result;
}
