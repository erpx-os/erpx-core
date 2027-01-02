import 'server-only';
import { nativeClearCommandAssertions } from '@erpx/collaboration-server/public/native/native-command-assertions';
import {randomUUID} from 'node:crypto';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {iamMutationGuards} from '@erpx/identity-access-server/public/iam-store';
import {workContextGuards} from '@erpx/workflow-server/public/command-guards';
import {executeWithNativeEffects} from '@erpx/workflow-server/public/native-workflow-evidence';
import type {SqlDatabase,StoredFile} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import type {AttachmentComponentKind} from '@erpx/files-server/public/attachments/types';
import {nativeFilesRead} from './native-files-command';
import {FILES_LOCK_PRIVATE_READ_SOURCES,nativeFilesLock} from './native-files-lock';

/** A pool observation selects a fresh owned reader; it never authorizes bytes.
 * Draft sets and links are mutable, so every field must match after leases. */
export type AttachmentReadRoute={setId:string;targetType:string;targetId:string;purposeKey:string;componentKind:AttachmentComponentKind;componentRef:string|null};
export type AttachmentReadSource=AttachmentReadRoute&{witness:string};
export async function attachmentReadRoute(database:SqlDatabase,companyId:string,linkId:string,actor?:Pick<WorkContext,'userId'|'assignmentId'>):Promise<AttachmentReadRoute|null>{
 return nativeFilesRead<AttachmentReadRoute>('RD_FILES_PRIVATE_READ_ROUTE', [linkId, companyId], database, companyId, actor);
}
export async function attachmentReadSource(database:SqlDatabase,companyId:string,linkId:string,actor?:Pick<WorkContext,'userId'|'assignmentId'>):Promise<AttachmentReadSource|null>{
 return nativeFilesRead<AttachmentReadSource>('RD_FILES_PRIVATE_READ_SOURCE', [linkId, companyId], database, companyId, actor);
}
export function attachmentPrivateReadSourceLocks(database:SqlDatabase){
 // An access audit's deferred effects can write these relations. SRE avoids
 // cross-Company SHARE-to-writer upgrade deadlocks, without a data snapshot.
 return nativeFilesLock(FILES_LOCK_PRIVATE_READ_SOURCES,database);
}
export function attachmentReadChanged(){return new ApiError(409,'ATTACHMENT_FILE_READ_CHANGED','The private file routing, evidence or current authority changed while it was being read.');}
export function assertAttachmentReadRoute(selected:AttachmentReadRoute|null,actual:AttachmentReadRoute|null){
 if(!selected&&!actual)throw new ApiError(404,'ATTACHMENT_LINK_NOT_FOUND','File link not found.');
 if(!selected||!actual||(['setId','targetType','targetId','purposeKey','componentKind','componentRef'] as const).some(field=>selected[field]!==actual[field]))throw attachmentReadChanged();
}
export async function requirePrivateAttachmentReaderCurrent(database:SqlDatabase,actor:WorkContext){
 const key=`private-file-byte-read:${randomUUID()}`;
 try{
  // Workflow guards are native descriptors, not SQL statements; execute them
  // on the caller's open unit before batching the remaining owner SQL.
  await executeWithNativeEffects(database,
   [...workContextGuards(database,actor,key),...iamMutationGuards(database,actor,key),await nativeClearCommandAssertions(database, actor.companyId, key)],
   {db:database,companyId:actor.companyId,key,now:Date.now()},
  );
 }
 catch(error){let cause=error;for(let depth=0;depth<5&&cause&&typeof cause==='object';depth++){const item=cause as {code?:string;cause?:unknown};if(item.code==='23514')throw attachmentReadChanged();cause=item.cause;}throw error;}
}
/** Called only after a lazy FileStore object was consumed inside the owned
 * transaction and all original source/policy/audit checks have succeeded. */
export function bufferedAttachmentRead<Result extends {object:StoredFile}>(result:Result,bytes:ArrayBuffer):Result{
 // Spreading a StoredFile evaluates its lazy body getter and can open an
 // unused original filesystem stream. Copy its declared metadata only.
 const {key,size,etag,httpEtag,uploaded,httpMetadata,customMetadata,range}=result.object;
 const object:StoredFile={key,size,etag,httpEtag,uploaded,httpMetadata,customMetadata,...(range?{range}:{}),body:new ReadableStream<Uint8Array>({start(controller){controller.enqueue(new Uint8Array(bytes));controller.close();}}),arrayBuffer:async()=>bytes.slice(0),text:async()=>new TextDecoder().decode(bytes)};
 return {...result,object};
}
