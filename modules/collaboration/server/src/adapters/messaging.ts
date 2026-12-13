import{nativeMessagingReadRepository}from '@erpx/collaboration-server/adapters/messaging-read';
import { activeMessagingPeople } from '@erpx/identity-access-server/public/collaboration-messaging-authorization';
import 'server-only';
import { z } from 'zod';
import { roomSchema, teamSchema, channelSchema, messageSchema } from '@erpx/collaboration-server/domain/messaging';
import type { SqlDatabase, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import type { MessagingTeam } from "@erpx/collaboration-ui/lib/messaging";
import {replayCommand} from '@erpx/workflow-server/public/commands';
import { nativeCollaborationCommit } from '@erpx/collaboration-server/adapters/native-command-commit';
import { prepareAttachmentBinding } from '@erpx/files-server/public/attachments/service';
import { messagingAccountNames } from '@erpx/identity-access-server/public/collaboration-messaging-accounts';
import { runtimeEnv } from '../../../../../platform/runtime/server/src/public/runtime';
import { sha256 } from '@erpx/platform-runtime-server/public/crypto';
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { createMessagingApplication, type MessagingRepository } from '@erpx/collaboration-server/application/messaging';
import { nativeOwnerWrite } from '@erpx/collaboration-server/adapters/native-owner-write';
import {requireMessagingCurrentAccount,requireMessagingPurchase,withMessagingPurchasedCommand} from '@erpx/collaboration-server/adapters/messaging-purchases';
import {nativeCollaborationGuard,nativeOwnerReadAll,nativeOwnerReadFirst} from './native-owner-read';
async function inward<T>(action: () => Promise<T>) {
    try {
        return await action();
    }
    catch (error) {
        if (error instanceof ApiError)
            throw new BusinessRuleError(error.status, error.code, error.message);
        throw error;
    }
}
async function exposed<T>(action: () => Promise<T>) {
    try {
        return await action();
    }
    catch (error) {
        if (error instanceof BusinessRuleError)
            throw new ApiError(error.status, error.code, error.message);
        throw error;
    }
}
function application(db: SqlDatabase, actor: WorkContext) {
    const write = (kind: string, values: unknown[], key: string, fragments?: { target?: 'room' | 'team'; predicate?: string }) =>
        nativeOwnerWrite(db, actor, kind, values, key, Date.now(), fragments);
    const repository: MessagingRepository<SqlStatement> = { guardAccess(key: string, value: "messaging-access", roomId: string, companyId: string, value2: string[]) {
            return nativeCollaborationGuard(db, companyId, 'messaging_room_access_guard', key, value, [roomId, companyId, ...value2]);
        }, room(...args){return nativeMessagingReadRepository(db).room(...args);}, async team(id: string, companyId: string, userId: string, userId2: string) {
            return nativeOwnerReadFirst<MessagingTeam>(db, companyId, 'messaging_team_read', [id, companyId, userId, userId2]);
        }, async activePeople(companyId: string, now: number, now2: number, value: string[], teamId: string | undefined) { return activeMessagingPeople(db, companyId, now, now2, value, teamId); }, guardMember(key: string, value: string, companyId: string, id: string, value2: string[], teamId: string | undefined) {
            return nativeCollaborationGuard(db, companyId, teamId ? 'messaging_team_member_access_guard' : 'messaging_member_access_guard', key, value, [companyId, id, ...value2]);
        }, prepareRoom(id: string, companyId: string, kind: "direct" | "group", name: string, userId: string, directKey: string | null, now: number) {
            return write('msg_room_insert', [id, companyId, kind, name, userId, directKey, now], `msg-room:${id}`);
        }, guardTeamOwner(key: string, value: "team-owner", teamId: string, companyId: string, userId: string) {
            return nativeCollaborationGuard(db, companyId, 'messaging_team_owner_guard', key, value, [teamId, companyId, userId]);
        }, prepareChannel(id: string, companyId: string, name: string, userId: string, teamId: string, privateRoom: boolean, now: number) {
            return write('msg_channel_insert', [id, companyId, name, userId, teamId, privateRoom, now], `msg-channel:${id}`);
        }, async unboundFiles(roomId: string, userId: string, files: string[]) {
            return nativeOwnerReadAll<{
                id: string;
                attachment_set_id: string | null;
            }>(db, 'system', 'messaging_unbound_files', [roomId, userId, JSON.stringify(files)]);
        }, guardFile(key: string, value: string, file: string, roomId: string, userId: string) {
            return nativeCollaborationGuard(db, 'system', 'messaging_file_guard', key, value, [file, roomId, userId]);
        }, advanceRoom(roomId: string, hasBinding: boolean) {
            return write(hasBinding ? "msg_advance_room_versioned" : "msg_advance_room", [roomId], `room-advance:${roomId}`);
        }, prepareMessage(id: string, userId: string, name: string, body: string, now: number, roomId: string) {
            return write('msg_message_insert', [id, userId, name, body, now, roomId], `msg-message:${id}`);
        }, bindFile(id: string, file: string) {
            return write('msg_file_bind_message', [id, file], `msg-file-bind:${id}`);
        } };
    return createMessagingApplication({ repository, commands: { replay: (...args) => inward(() => replayCommand(db, ...args)), commit: (...args) => inward(() => nativeCollaborationCommit(db, ...args)) }, clock: { now: () => Date.now() }, digest: sha256, accountNames: async (ids) => messagingAccountNames((await runtimeEnv()).CONTROL_DB, ids), memberBinding(kind, id, user) { return write('msg_member_bind', [id, user], `msg-member:${kind}:${id}:${user}`, { target: kind }); }, prepareAttachmentBinding: (...args) => inward(() => prepareAttachmentBinding(db, ...args)) });
}
export function messagingGuard(db: SqlDatabase, actor: WorkContext, key: string, roomId: string) { return application(db, actor).messagingGuard(actor, key, roomId); }

/** This original active-account picker is also Calendar's independent account
 * foundation. Only a requested Messages team brings the add-on dependency. */
export async function messagingPeople(db:SqlDatabase,actor:WorkContext,query='',teamId?:string){await requireMessagingCurrentAccount(db,actor);if(teamId)await requireMessagingPurchase(db,actor,'history');return exposed(()=>application(db, actor).messagingPeople(actor,query,teamId));}
export async function createMessagingRoom(db:SqlDatabase,actor:WorkContext,input:z.infer<typeof roomSchema>,key:string){const members=[...new Set([actor.userId,...input.members])].sort(),id=input.kind==='direct'?`dm-${await sha256(actor.companyId+':'+JSON.stringify(members))}`:`room-${key}`;return withMessagingPurchasedCommand(db,actor,{key,operation:'messaging.create',id,purpose:'new-work'},tx=>exposed(()=>application(tx, actor).createMessagingRoom(actor,input,key)));}
export async function createMessagingChannel(db:SqlDatabase,actor:WorkContext,teamId:string,input:z.infer<typeof channelSchema>,key:string){return withMessagingPurchasedCommand(db,actor,{key,operation:'messaging.channel-create',id:`channel-${key}`,purpose:'new-work'},tx=>exposed(()=>application(tx, actor).createMessagingChannel(actor,teamId,input,key)));}
export async function sendMessagingMessage(db:SqlDatabase,actor:WorkContext,roomId:string,input:z.infer<typeof messageSchema>,key:string){return withMessagingPurchasedCommand(db,actor,{key,operation:'messaging.send',id:roomId,privateFiles:input.files.length>0,purpose:'new-work'},tx=>exposed(()=>application(tx, actor).sendMessagingMessage(actor,roomId,input,key)));}
export { roomSchema, teamSchema, channelSchema, manageSchema, messageSchema } from '@erpx/collaboration-server/domain/messaging';
