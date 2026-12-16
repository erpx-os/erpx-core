import { nativeCollaborationBackfill } from "@erpx/collaboration-server/adapters/native-collaboration-backfill";
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeOwnerReadAll} from './native-owner-read';
export function attachmentMigrationcollaboration(database:SqlDatabase){return {readBackfillSpecializedAttachmentsMessaging(){return nativeOwnerReadAll<Record<string,unknown>>(database,'system','attachment_migration_messaging_backfill');},
 stageBackfillSpecializedAttachmentsEffect10(setId:string,linkId:string,attachmentId:string,id:string,companyId:string){return nativeCollaborationBackfill(database,companyId).messagingAttachment(setId,linkId,attachmentId,id);}};}
