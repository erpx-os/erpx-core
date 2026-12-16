import { nativeBackfillAttachment } from "@erpx/collaboration-server/public/native/native-backfill-attachment";
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeLegalReadAll} from './native-legal-read';
export function attachmentMigrationlegal(database:SqlDatabase){return {readBackfillSpecializedAttachmentsDocuments(){return nativeLegalReadAll<Record<string,unknown>>('legal_rd_backfill_attachment_documents',[],database);},
readBackfillSpecializedAttachmentsExternal(){return nativeLegalReadAll<Record<string,unknown>>('legal_rd_backfill_attachment_external',[],database);},
stageBackfillSpecializedAttachmentsEffect11(linkId:string,attachmentId:string,id:string,companyId:string){return nativeBackfillAttachment(database,companyId).legalDocument(linkId,attachmentId,id);},
stageBackfillSpecializedAttachmentsEffect12(linkId:string,attachmentId:string,id:string,companyId:string){return nativeBackfillAttachment(database,companyId).legalExternal(linkId,attachmentId,id);}};}
