import 'server-only';
import {executeWithNativeEffects} from '@erpx/workflow-server/public/native-workflow-evidence';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {currentAssignmentReadScope} from '@erpx/identity-access-server/public/record-source-authority';
import {lockQueuedCommandAuthority} from '@erpx/identity-access-server/public/queued-command-authority';
import {privateFileDenialAuthorityWitness,privateFileDenialAuthoritySourceLocks} from '@erpx/identity-access-server/public/private-file-denial-authority';
import {companyPurchaseReadLocks} from '@erpx/commercial-server/public/purchase-boundary-client';
import {lockPackageSettlementSources} from '@erpx/commercial-server/public/package-locks';
import {lockScheduledFeatureSources} from '@erpx/pms-server/public/scheduled-feature-source-locks';
import {crmAttachmentCustomerSourceLocks,crmAttachmentCustomerSourceImage} from '@erpx/finance-server/public/crm-attachment-sources';
import {crmAttachmentOrderSourceLocks,crmAttachmentOrderSourceImage} from '@erpx/commerce-server/public/crm-attachment-sources';
import {crmAttachmentHotelSourceLocks,crmAttachmentHotelSourceImage} from '@erpx/pms-server/public/crm-attachment-sources';
import {flushFinanceDeferredEffects} from '@erpx/finance-server/public/finance-transactions';
import {attachmentDeniedReadAudits} from '@erpx/files-server/public/attachment-denied-read-audits';
import {attachmentReadSource,attachmentPrivateReadSourceLocks,assertAttachmentReadRoute,requirePrivateAttachmentReaderCurrent,bufferedAttachmentRead,type AttachmentReadRoute,type AttachmentReadSource} from '@erpx/files-server/public/private-attachment-reads';
import {isTransactionalSqlDatabase,type SqlDatabase,type StoredFile} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {crmPurchaseSourceReadLocks} from '@erpx/crm-server/adapters/purchases';
import {nativeCrmReadFirst} from './native-crm-read';

type Target='crm_account'|'crm_opportunity';
export function isCRMAttachmentReadTarget(target:string):target is Target{return target==='crm_account'||target==='crm_opportunity';}
type Source={image:string;customer_id:string|null;quote_id:string|null;sales_id:string|null;reservation_id:string|null};
async function image(database:SqlDatabase,companyId:string,target:Target,id:string){
 const row=await nativeCrmReadFirst<Source>(target==='crm_account'?'crm_rd_attachment_account_image':'crm_rd_attachment_opportunity_image',[id,companyId],database);
 if(!row)return null;
 return JSON.stringify([row.image,row.customer_id?await crmAttachmentCustomerSourceImage(database,companyId,row.customer_id):null,row.quote_id?await crmAttachmentOrderSourceImage(database,companyId,row.quote_id):null,row.sales_id?await crmAttachmentOrderSourceImage(database,companyId,row.sales_id):null,row.reservation_id?await crmAttachmentHotelSourceImage(database,companyId,row.reservation_id):null]);
}
function changed(){return new ApiError(409,'CRM_FILE_READ_CHANGED','The actual CRM identity, linked customer document, private evidence or selected authority changed during its read.');}
/** The complete original Files policy decides both CRM source ownership and
 * purchased purpose. Raw native images stay private and cannot grant access. */
export async function withCRMAttachmentContentRead<Result extends {object:StoredFile}>(owner:SqlDatabase,actor:WorkContext,linkId:string,selected:AttachmentReadRoute,read:(database:SqlDatabase)=>Promise<Result>,authorize:(database:SqlDatabase,source:AttachmentReadSource)=>Promise<unknown>):Promise<Result>{
 if(!isCRMAttachmentReadTarget(selected.targetType))throw changed();const target=selected.targetType;
 if(!isTransactionalSqlDatabase(owner))throw new ApiError(503,'CRM_FILE_READ_TRANSACTION_REQUIRED','Private CRM bytes require their complete fresh owned read transaction.');
 const context=JSON.stringify(actor);type Outcome={kind:'read';result:Result}|{kind:'denied';error:unknown};
 const outcome:Outcome=await owner.transaction(async database=>{
  await lockPackageSettlementSources(database);
  await executeWithNativeEffects(database,[crmAttachmentCustomerSourceLocks(database),crmAttachmentOrderSourceLocks(database),crmAttachmentHotelSourceLocks(database),...await crmPurchaseSourceReadLocks(database),attachmentPrivateReadSourceLocks(database),...privateFileDenialAuthoritySourceLocks(database)],{db:database,companyId:actor.companyId,userId:actor.userId,assignmentId:actor.assignmentId,now:Date.now()});
  await lockQueuedCommandAuthority(database);await lockScheduledFeatureSources(database);await database.batch(companyPurchaseReadLocks(database,actor.companyId).slice(1));
  const source=await attachmentReadSource(database,actor.companyId,linkId,actor);assertAttachmentReadRoute(selected,source);if(!source)throw changed();const before=await image(database,actor.companyId,target,source.targetId);
  const current=await currentAssignmentReadScope(actor,'workforce_actor_scope'),hrCurrent=actor.iam?.hrAppointmentVersion!==undefined,currentKind=actor.authority?hrCurrent?'crm_rd_attachment_current_authority_hr':'crm_rd_attachment_current_authority':hrCurrent?'crm_rd_attachment_current_hr':'crm_rd_attachment_current_plain',initiallyCurrent=!!await nativeCrmReadFirst(currentKind,[actor.companyId,actor.branchId,actor.departmentId,...current.args],database),deniedAuthority=initiallyCurrent?null:await privateFileDenialAuthorityWitness(database,actor),checkpoint=new Set((await attachmentDeniedReadAudits(database,actor,linkId)).map(event=>event.id));
  const check=async(authorizeSource:boolean,denial=false)=>{if(JSON.stringify(actor)!==context)throw changed();if(denial&&!initiallyCurrent){if(await privateFileDenialAuthorityWitness(database,actor)!==deniedAuthority)throw changed();}else await requirePrivateAttachmentReaderCurrent(database,actor);if(authorizeSource){if(!before)throw changed();await authorize(database,source);}const after=await attachmentReadSource(database,actor.companyId,linkId,actor);assertAttachmentReadRoute(source,after);if(after?.witness!==source.witness||await image(database,actor.companyId,target,source.targetId)!==before)throw changed();};
  let result:Result;try{result=await read(database);}catch(error){if(!(error instanceof ApiError)||!([403,404].includes(error.status)||error.status===423&&error.code==='ATTACHMENT_NOT_AVAILABLE'||error.status===503&&error.code==='FILE_UNAVAILABLE'))throw error;const denied=(await attachmentDeniedReadAudits(database,actor,linkId)).filter(event=>!checkpoint.has(event.id));if(denied.length!==1||denied[0].reason!==error.code)throw error;await flushFinanceDeferredEffects(database);await check(false,true);if((await attachmentDeniedReadAudits(database,actor,linkId)).find(event=>event.id===denied[0].id)?.witness!==denied[0].witness)throw changed();return {kind:'denied',error};}
  const bytes=await result.object.arrayBuffer();await flushFinanceDeferredEffects(database);await check(true);return {kind:'read',result:bufferedAttachmentRead(result,bytes)};
 });if(outcome.kind==='denied')throw outcome.error;return outcome.result;
}
