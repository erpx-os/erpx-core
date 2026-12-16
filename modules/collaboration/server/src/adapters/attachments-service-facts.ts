import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { nativeOwnerWriteSystemUnscoped } from "@erpx/collaboration-server/adapters/native-owner-write";
import { nativeCollaborationGuard } from './native-owner-read';
const allowedTargets = new Set<string>(["messaging_room", "social_draft"]);
const recordVersionTables: Record<string, {
    table: string;
    extra?: string;
}> = { "social_draft": { "table": "social_post_drafts" } };
function ownerVersionGuard(db: SqlDatabase, commandId: string, targetType: string, targetId: string, actor: WorkContext, version: number, index: number) {
    if (!allowedTargets.has(targetType))
        return null;
    const companyId = actor.companyId;
    const kinds: Record<string, string> = { "social_draft": "attachment_social_draft_version_guard", "messaging_room": "attachment_messaging_room_version_guard" };
    const kind = kinds[targetType];
    if (!kind)
        throw new ApiError(422, "ATTACHMENT_TARGET_UNSUPPORTED", "This file target has no atomic version guard.");
    return nativeCollaborationGuard(db, actor.companyId, kind, commandId, `attachment-owner-${index}`, [targetId, companyId, version]);
}
function ownerVersionStep(db: SqlDatabase, targetType: string, targetId: string, expectedVersion: number, now: number) {
    if (!allowedTargets.has(targetType))
        return null;
    const descriptor = recordVersionTables[targetType];
    if (!descriptor)
        throw new ApiError(422, "RECORD_ATTACHMENT_BIND_UNSUPPORTED", "This record does not support standalone document binding.");
    return nativeOwnerWriteSystemUnscoped(db, 'attachment_service_version_step', [now, targetId, expectedVersion], `attachment-service-version:${targetId}`, now, { target: descriptor.table === 'social_post_drafts' ? 'social_draft' : undefined });
}
export function attachmentServiceCollaborationFacts(db: SqlDatabase) {
    return { versionGuard: (...args: Parameters<typeof ownerVersionGuard> extends [
            SqlDatabase,
            ...infer Rest
        ] ? Rest : never) => ownerVersionGuard(db, ...args),
        versionStep: (targetType: string, targetId: string, expectedVersion: number, now: number) => ownerVersionStep(db, targetType, targetId, expectedVersion, now) };
}
