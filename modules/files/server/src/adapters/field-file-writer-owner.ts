import 'server-only';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {nativeFilesRead} from './native-files-command';
type FieldFileResource={kind:'set'|'upload'|'link'|'attachment';id:string};
type FieldActor=Pick<WorkContext,'companyId'|'userId'|'assignmentId'>;
const actorOf=(actor:FieldActor)=>({userId:actor.userId,assignmentId:actor.assignmentId});

/** Finance policy supplies persisted Field ownership; it grants no file access.
 * All consuming Rust operations recheck actual current Company/record lineage. */
async function financeFileOwnerInDatabase(db:SqlDatabase,actor:FieldActor,resource:FieldFileResource,kind:'payment'|'journal'):Promise<boolean>{
 if(!resource.id||resource.id.includes("\u0000"))throw new ApiError(404,'ATTACHMENT_NOT_FOUND','File evidence not found.');
 const prefix=kind==='payment'?'RD_FILES_FIELD_PAYMENT':'RD_FILES_FIELD_JOURNAL';
 const kindFor={set:`${prefix}_SET`,upload:`${prefix}_UPLOAD`,link:`${prefix}_LINK`,attachment:`${prefix}_ATTACHMENT`} as const;
 const values=resource.kind==='upload'?[resource.id,resource.id,resource.id,actor.companyId]:[resource.id,resource.id,actor.companyId];
 const row=await nativeFilesRead<{marker:boolean;scoped:boolean}>(kindFor[resource.kind],values,db,actor.companyId,actorOf(actor));
 if(!row||typeof row.marker!=='boolean'||typeof row.scoped!=='boolean')throw new ApiError(503,'ATTACHMENT_OWNER_UNAVAILABLE','File evidence ownership is unavailable.');
 if(!row.marker)return false;
 if(!row.scoped)throw new ApiError(404,'ATTACHMENT_NOT_FOUND','File evidence not found.');
 return true;
}
async function servicePaymentFileOwnerInDatabase(db:SqlDatabase,actor:FieldActor,resource:FieldFileResource){return financeFileOwnerInDatabase(db,actor,resource,'payment');}
async function fieldJournalFileOwnerInDatabase(db:SqlDatabase,actor:FieldActor,resource:FieldFileResource){return financeFileOwnerInDatabase(db,actor,resource,'journal');}
async function fieldJournalFilesTargetInDatabase(db:SqlDatabase,actor:FieldActor,targetId:string):Promise<boolean>{
 const row=await nativeFilesRead<{marker:boolean}>('RD_FILES_FINANCE_FIELD_JOURNAL_OWNED',[targetId],db,actor.companyId,actorOf(actor));
 if(!row||typeof row.marker!=='boolean')throw new ApiError(503,'ATTACHMENT_OWNER_UNAVAILABLE','File evidence ownership is unavailable.');
 return row.marker;
}
async function servicePaymentFilesTargetInDatabase(db:SqlDatabase,actor:FieldActor,targetId:string):Promise<boolean>{
 const row=await nativeFilesRead<{marker:boolean}>('RD_FILES_FINANCE_FIELD_PAYMENT_OWNED',[targetId],db,actor.companyId,actorOf(actor));
 if(!row||typeof row.marker!=='boolean')throw new ApiError(503,'ATTACHMENT_OWNER_UNAVAILABLE','File evidence ownership is unavailable.');
 return row.marker;
}

/** Persisted transport selection only. This never grants file access or replaces
 * the Rust owner's fresh source/Company/permission checks inside its transaction.
 * A foreign/corrupt Field marker must never become a legacy fallback. */
export async function fieldFileWriterOwnerInDatabase(db:SqlDatabase,actor:FieldActor,resource:FieldFileResource):Promise<'field'|'other'>{
 if(await servicePaymentFileOwnerInDatabase(db,actor,resource)||await fieldJournalFileOwnerInDatabase(db,actor,resource))return 'field';
 if(!resource.id||resource.id.includes("\u0000"))throw new ApiError(404,'ATTACHMENT_NOT_FOUND','File evidence not found.');
 const kindFor={set:'RD_FILES_FIELD_WRITER_SET',upload:'RD_FILES_FIELD_WRITER_UPLOAD',link:'RD_FILES_FIELD_WRITER_LINK',attachment:'RD_FILES_FIELD_WRITER_ATTACHMENT'} as const;
 const values=resource.kind==='upload'?[resource.id,resource.id,resource.id,actor.companyId]:[resource.id,resource.id,actor.companyId];
 const row=await nativeFilesRead<{marker:boolean;scoped:boolean}>(kindFor[resource.kind],values,db,actor.companyId,actorOf(actor));
 if(!row||typeof row.marker!=='boolean'||typeof row.scoped!=='boolean')throw new ApiError(503,'ATTACHMENT_OWNER_UNAVAILABLE','File evidence ownership is unavailable.');
 if(!row.marker)return 'other';
 if(!row.scoped)throw new ApiError(404,'ATTACHMENT_NOT_FOUND','File evidence not found.');
 return 'field';
}

/** Fail-closed metadata preflight for shared target-list callers. */
export async function fieldTargetHasNativeFilesInDatabase(db:SqlDatabase,actor:FieldActor,target:{targetType:string;targetId:string}):Promise<boolean>{
 if(target.targetType==='field_service_visit')return true;
 if(target.targetType==='finance_journal'&&await fieldJournalFilesTargetInDatabase(db,actor,target.targetId))return true;
 if(target.targetType==='finance_payment'&&await servicePaymentFilesTargetInDatabase(db,actor,target.targetId))return true;
 const row=await nativeFilesRead<{marker:boolean}>('RD_FILES_FIELD_TARGET_MARKER',[actor.companyId,target.targetType,target.targetId],db,actor.companyId,actorOf(actor));
 if(!row||typeof row.marker!=='boolean')throw new ApiError(503,'ATTACHMENT_OWNER_UNAVAILABLE','File evidence ownership is unavailable.');
 return row.marker;
}
