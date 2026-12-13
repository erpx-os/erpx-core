import { z } from 'zod';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import type { MessagingPerson, MessagingRoom, MessagingTeam } from "@erpx/collaboration-ui/lib/messaging";
import { BusinessRuleError, type Clock } from '@erpx/platform-shared-server/index';
import { roomSchema, channelSchema, messageSchema } from '@erpx/collaboration-server/domain/messaging';
import type { prepareAttachmentBinding } from '@erpx/files-server/public/attachments/service';
const accessArgs = (actor: WorkContext) => [actor.userId, actor.userId, actor.userId, actor.userId, actor.userId];
export interface MessagingRepository<Effect> {
    guardAccess(key: string, value: "messaging-access", roomId: string, companyId: string, value2: string[]): Effect;
    room(id: string, companyId: string, value: string[]): Promise<MessagingRoom | null>;
    team(id: string, companyId: string, userId: string, userId2: string): Promise<MessagingTeam | null>;
    activePeople(companyId: string, now: number, now2: number, value: string[], teamId: string | undefined): Promise<{
        results: {
            user_id: string;
        }[];
    }>;
    guardMember(key: string, value: string, companyId: string, id: string, value2: string[], teamId: string | undefined): Effect;
    prepareRoom(id: string, companyId: string, kind: "direct" | "group", name: string, userId: string, directKey: string | null, now: number): Promise<Effect>;
    guardTeamOwner(key: string, value: "team-owner", teamId: string, companyId: string, userId: string): Effect;
    prepareChannel(id: string, companyId: string, name: string, userId: string, teamId: string, privateRoom: boolean, now: number): Promise<Effect>;
    unboundFiles(roomId: string, userId: string, files: string[]): Promise<{
        results: {
            id: string;
            attachment_set_id: string | null;
        }[];
    }>;
    guardFile(key: string, value: string, file: string, roomId: string, userId: string): Effect;
    advanceRoom(roomId: string, hasBinding: boolean): Promise<Effect>;
    prepareMessage(id: string, userId: string, name: string, body: string, now: number, roomId: string): Promise<Effect>;
    bindFile(id: string, file: string): Promise<Effect>;
}
interface OwnerCommands<Effect> {
    replay<Result = Record<string, unknown>>(actor: WorkContext, key: string, operation: string, id: string, input: unknown): Promise<Result | null>;
    commit<Result>(actor: WorkContext, key: string, operation: string, input: unknown, id: string, version: number, result: Result, effects: Effect[], scope?: Pick<WorkContext, 'companyId' | 'branchId' | 'departmentId'>): Promise<Result>;
}
interface MessagingPorts<Effect> {
    repository: MessagingRepository<Effect>;
    commands: OwnerCommands<Effect>;
    clock: Clock;
    digest(value: string): Promise<string>;
    accountNames(ids: string[]): Promise<MessagingPerson[]>;
    memberBinding(kind: 'room' | 'team', id: string, user: string): Promise<Effect>;
    prepareAttachmentBinding(actor: WorkContext, input: Parameters<typeof prepareAttachmentBinding>[2], options: {
        compatibilityAdapter: true;
    }): Promise<{
        guards: Effect[];
        steps: Effect[];
    }>;
}
export function createMessagingApplication<Effect>(ports: MessagingPorts<Effect>) {
const{messagingRoom}=createMessagingRead(ports);
    const r = ports.repository;
    function messagingGuard(actor: WorkContext, key: string, roomId: string) {
        return r.guardAccess(key, "messaging-access", roomId, actor.companyId, accessArgs(actor));
    }
    function missing(): never {
        throw new BusinessRuleError(404, "CHAT_NOT_FOUND", "This conversation is unavailable.");
    }

    async function team(actor: WorkContext, id: string, owner = false) {
        const row = await r.team(id, actor.companyId, actor.userId, actor.userId);
        if (!row)
            missing();
        if (owner && (row.organization_managed || row.owner_id !== actor.userId))
            throw new BusinessRuleError(403, "OWNER_REQUIRED", "Only the owner can manage this team.");
        return row;
    }
    async function messagingPeople(actor: WorkContext, query = "", teamId?: string) {
        if (teamId)
            await team(actor, teamId);
        const ids = (await r.activePeople(actor.companyId, ports.clock.now(), ports.clock.now(), (teamId ? [teamId] : []), teamId)).results.map((r) => r.user_id);
        const people = await ports.accountNames(ids);
        return people
            .filter((p) => `${p.name} ${p.email}`.toLowerCase().includes(query.toLowerCase()))
            .slice(0, 100);
    }
    async function memberGuards(actor: WorkContext, key: string, ids: string[], teamId?: string) {
        if ((await ports.accountNames(ids)).length !== ids.length)
            throw new BusinessRuleError(422, "MEMBER_UNAVAILABLE", "Select active user accounts.");
        return ids.map((id, i) => r.guardMember(key, `member-${i}`, actor.companyId, id, (teamId ? [teamId, id] : []), teamId));
    }
    async function insertMembers(kind: 'room' | 'team', id: string, members: string[]) { return Promise.all(members.map(user => ports.memberBinding(kind, id, user))); }
    async function createMessagingRoom(actor: WorkContext, input: z.infer<typeof roomSchema>, key: string) {
        const members = [...new Set([actor.userId, ...input.members])].sort();
        if (input.kind === "direct" && members.length !== 2)
            throw new BusinessRuleError(422, "RECIPIENT_REQUIRED", "Select one other person.");
        if (input.kind === "group" && (!input.name || members.length < 2))
            throw new BusinessRuleError(422, "GROUP_REQUIRED", "Name the group and select at least one person.");
        const directKey = input.kind === "direct" ? JSON.stringify(members) : null;
        // Stable room IDs and a unique pair key resolve simultaneous first conversations.
        const id = directKey
            ? `dm-${await ports.digest(actor.companyId + ":" + directKey)}`
            : `room-${key}`;
        const steps = await memberGuards(actor, key, members);
        return ports.commands.commit(actor, key, "messaging.create", input, id, 1, { id }, [
            ...steps,
            await r.prepareRoom(id, actor.companyId, input.kind, input.name, actor.userId, directKey, ports.clock.now()),
            ...(await insertMembers("room", id, members)),
        ]);
    }
    async function createMessagingChannel(actor: WorkContext, teamId: string, input: z.infer<typeof channelSchema>, key: string) {
        await team(actor, teamId, true);
        const id = `channel-${key}`, members = [...new Set([actor.userId, ...input.members])];
        return ports.commands.commit(actor, key, "messaging.channel-create", input, id, 1, { id }, [
            r.guardTeamOwner(key, "team-owner", teamId, actor.companyId, actor.userId),
            ...(await memberGuards(actor, key, members, teamId)),
            await r.prepareChannel(id, actor.companyId, input.name, actor.userId, teamId, input.private, ports.clock.now()),
            ...(await insertMembers("room", id, input.private ? members : [])),
        ]);
    }
    async function sendMessagingMessage(actor: WorkContext, roomId: string, input: z.infer<typeof messageSchema>, key: string) {
        const room = await messagingRoom(actor, roomId);
        const id = `message-${key}`;
        const operation = "messaging.send";
        const prior = await ports.commands.replay<{
            id: string;
        }>(actor, key, operation, roomId, input);
        if (prior)
            return prior;
        let prepared: {
            guards: Effect[];
            steps: Effect[];
        } | null = null;
        if (input.files.length) {
            const mapped = (await r.unboundFiles(roomId, actor.userId, input.files)).results;
            if (mapped.length !== input.files.length ||
                mapped.some((file) => !file.attachment_set_id))
                throw new BusinessRuleError(409, "ATTACHMENT_SCAN_REQUIRED", "Every message file must use the current quarantine and malware scan lifecycle.");
            prepared = await ports.prepareAttachmentBinding(actor, {
                attachmentSetIds: mapped.map((file) => String(file.attachment_set_id)),
                bindingContract: {
                    targetType: "messaging_room",
                    bindingType: "message_attachment",
                    contexts: mapped.map((file) => ({ purposeKey: "message_attachment", componentKind: "message" as const, componentRef: file.id })),
                },
                targetId: roomId,
                expectedTargetVersion: Number(room.version),
                commandId: key,
                bindingId: id,
            }, { compatibilityAdapter: true });
        }
        const steps = [
            messagingGuard(actor, key, roomId),
            ...(prepared?.guards ?? []),
        ];
        input.files.forEach((file, i) => steps.push(r.guardFile(key, `file-${i}`, file, roomId, actor.userId)));
        steps.push(await r.advanceRoom(roomId, Boolean(prepared)), await r.prepareMessage(id, actor.userId, actor.name, input.body, ports.clock.now(), roomId));
        for (const file of input.files)
            steps.push(await r.bindFile(id, file));
        steps.push(...(prepared?.steps ?? []));
        return ports.commands.commit(actor, key, operation, input, roomId, Number(room.version) + (prepared ? 1 : 0), { id }, steps);
    }
    return { messagingGuard, messagingRoom, messagingPeople, createMessagingRoom, createMessagingChannel, sendMessagingMessage };
}

export type createMessagingReadPorts<Effect>=Pick<MessagingPorts<Effect>,never>&{repository:Pick<MessagingRepository<Effect>,"room">};
export function createMessagingRead<Effect>(ports:createMessagingReadPorts<Effect>){const r=ports.repository;function missing():never{throw new BusinessRuleError(404,'CHAT_NOT_FOUND','This conversation is unavailable.');}
async function messagingRoom(actor: WorkContext, id: string) {
        const room = await r.room(id, actor.companyId, accessArgs(actor));
        return room ?? missing();
    }return{messagingRoom};}
