import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import type {AttachmentComponentKind} from '@erpx/files-server/public/attachments/types';
import {nativeFilesRead} from './native-files-command';
import {FILES_LOCK_TASK_PRIVATE_SOURCES,nativeFilesLock} from './native-files-lock';

/** A routing hint never authorizes a byte read. The task owner reloads this
 * exact link/set/source tuple inside its fresh, preleased transaction. */
export type TaskPrivateAttachmentSource={targetId:string;purposeKey:string;componentKind:AttachmentComponentKind;witness:string};
export async function taskPrivateAttachmentSource(database:SqlDatabase,companyId:string,linkId:string):Promise<TaskPrivateAttachmentSource|null>{
 return nativeFilesRead<TaskPrivateAttachmentSource>('RD_FILES_TASK_PRIVATE_SOURCE',[linkId,companyId],database,companyId);
}
