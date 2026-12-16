import { z } from 'zod';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import type { FileStore, SqlDatabase, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import {messagingRoom} from '@erpx/collaboration-server/public/messaging-read';
import {messagingGuard} from '@erpx/collaboration-server/public/messaging';
import { sha256 } from '@erpx/platform-runtime-server/public/crypto';
import { replayCommand } from '@erpx/workflow-server/public/commands';
import { nativeCollaborationCommit } from '@erpx/collaboration-server/adapters/native-command-commit';
import { attachmentsV2ReadOnly } from '@erpx/files-server/public/attachments/feature';
import { detectedAttachmentMediaType } from '@erpx/files-server/public/attachments/preview';
import { createAttachmentSet, reserveAttachmentFile, completeAttachmentUpload, scanAttachmentNow } from '@erpx/files-server/public/attachments/service';
import { collaborationMessageSource } from '@erpx/files-server/public/collaboration-message-sources';
import {withMessagingUploadRollback} from '@erpx/files-server/public/messaging-upload-rollback';
import { metadata } from '@erpx/collaboration-server/domain/messaging-files';
import {withMessagingPurchasedCommand} from '@erpx/collaboration-server/adapters/messaging-purchases';
import {appsPackageEnforcementMode} from '@erpx/commercial-server/adapters/development-package-enforcement';
import { createMessagingFileApplication,type MessagingFilePorts } from '@erpx/collaboration-server/application/messaging-files';
import { nativeOwnerWriteSystem } from '@erpx/collaboration-server/adapters/native-owner-write';
async function inward<T>(run: () => Promise<T>) { try {
    return await run();
}
catch (error) {
    if (error instanceof ApiError)
        throw new BusinessRuleError(error.status, error.code, error.message);
    throw error;
} }
export function validMessagingSignature(type: string, data: Uint8Array) { return detectedAttachmentMediaType(data, type) === type; }
export async function uploadMessagingFile(db: SqlDatabase, files: FileStore, actor: WorkContext, roomId: string, input: z.infer<typeof metadata>, request: Request) {
    const mode=await appsPackageEnforcementMode();
    const submit=async(uploadFiles:FileStore,rememberIntent:(id:string)=>void)=>{
    const portsFor=(db:SqlDatabase,owned=true):MessagingFilePorts<SqlStatement>=>({ clock: { now: () => Date.now() }, ...(owned&&mode!=='disabled'?{owned:<Result>(key:string,run:(unit:MessagingFilePorts<SqlStatement>)=>Promise<Result>)=>withMessagingPurchasedCommand(db,actor,{key,operation:'messaging.upload',id:roomId,privateFiles:true,purpose:'new-work'},tx=>run(portsFor(tx,false)))}:{}), commands: { replay: (...args) => inward(() => replayCommand(db, ...args)), commit: (...args) => inward(() => nativeCollaborationCommit(db, ...args)) }, repository: { bindFile: (...args) => nativeOwnerWriteSystem(db, actor.companyId, 'messaging_file_bind', args, `messaging-file-bind:${args[0]}`, Number(args[8]) || Date.now()) }, room: (...args) => inward(() => messagingRoom(db, ...args)), roomGuard: (...args) => messagingGuard(db, ...args), readOnly: attachmentsV2ReadOnly, contentLength: () => Number(request.headers.get('content-length')), openInput: () => request.body?.getReader(), validSignature: validMessagingSignature, sha256, files: { createSet: (...args) => inward(() => createAttachmentSet(db, ...args)), reserveFile: async (...args) => {const reservation=await inward(() => reserveAttachmentFile(db, ...args));rememberIntent(reservation.uploadIntentId);return reservation;}, completeUpload: (a, i, b, o) => inward(() => completeAttachmentUpload(db, uploadFiles, a, i, b, o)), scan: source => scanAttachmentNow(db, uploadFiles, source), source: (...args) => collaborationMessageSource(db, ...args) } });
    const app=createMessagingFileApplication(portsFor(db));
    return app.uploadMessagingFile(actor,roomId,input);
    };
    try {
        return mode==='disabled'?await submit(files,()=>undefined):await withMessagingUploadRollback(db,files,actor,({files:tracked,rememberIntent})=>submit(tracked,rememberIntent));
    }
    catch (error) {
        if (error instanceof BusinessRuleError)
            throw new ApiError(error.status, error.code, error.message);
        throw error;
    }
}

