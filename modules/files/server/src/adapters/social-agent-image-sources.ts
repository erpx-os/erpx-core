import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeFilesRead} from './native-files-command';
import {FILES_LOCK_SOCIAL_AGENT_IMAGE_SOURCES,nativeFilesLock} from './native-files-lock';
/** Closed original Social AI source association. Only native draft images
 * published on this exact post/comment may select a private storage key. */
export async function socialAgentImageSource(database:SqlDatabase,input:{id:string;companyId:string;postId:string;commentId:string|null}){
 return nativeFilesRead<{object_key:string;checksum_sha256:string;media_type:string;bytes:number;witness:string}>('RD_FILES_SOCIAL_AGENT_IMAGE',[input.id,input.companyId,input.postId,input.postId,input.postId,input.commentId],database,input.companyId);
}
export function socialAgentImageSourceReadLocks(database:SqlDatabase){
 // Native audit/deferred effects may write these metadata sources. A writer
 // lease avoids cross-Company SHARE upgrades while private bytes are buffered.
 return nativeFilesLock(FILES_LOCK_SOCIAL_AGENT_IMAGE_SOURCES,database);
}
