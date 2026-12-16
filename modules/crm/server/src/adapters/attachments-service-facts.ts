import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import {nativeCrmGuard,nativeCrmWriteStatement} from './native-crm-read';
const allowedTargets = new Set<string>(["crm_account", "crm_opportunity"]);
const recordVersionTables: Record<string, {
    table: string;
    extra?: string;
}> = { "crm_account": { "table": "crm_accounts" }, "crm_opportunity": { "table": "crm_opportunities" } };
function ownerVersionGuard(db: SqlDatabase, commandId: string, targetType: string, targetId: string, actor: WorkContext, version: number, index: number) {
    if (!allowedTargets.has(targetType))
        return null;
    const companyId = actor.companyId;
    if (targetType === "crm_opportunity")
        return nativeCrmGuard('crm_guard_attachment_opportunity_version', commandId, `attachment-owner-${index}`, [targetId, companyId, version, actor.userId, actor.branchId, actor.branchId, actor.departmentId, actor.departmentId], db, companyId);
    if (targetType === "crm_account")
        return nativeCrmGuard('crm_guard_attachment_account_version', commandId, `attachment-owner-${index}`, [targetId, companyId, version, actor.branchId, actor.userId, actor.branchId, actor.departmentId, actor.departmentId], db, companyId);
    throw new ApiError(422, "ATTACHMENT_TARGET_UNSUPPORTED", "This file target has no atomic version guard.");
}
const attachmentWriteKinds:Record<string,string>={"crm_accounts":'crm_write_attachment_account_version_step',"crm_opportunities":'crm_write_attachment_opportunity_version_step'};
function ownerVersionStep(db: SqlDatabase, targetType: string, targetId: string, expectedVersion: number, now: number) {
    if (!allowedTargets.has(targetType))
        return null;
    const descriptor = recordVersionTables[targetType];
    if (!descriptor || descriptor.extra)
        throw new ApiError(422, "RECORD_ATTACHMENT_BIND_UNSUPPORTED", "This record does not support standalone document binding.");
    const kind = attachmentWriteKinds[descriptor.table];
    if (!kind)
        throw new ApiError(422, "RECORD_ATTACHMENT_BIND_UNSUPPORTED", "This record does not support standalone document binding.");
    return nativeCrmWriteStatement(db, kind, [now, targetId, expectedVersion]);
}
export function attachmentServiceCrmFacts(db: SqlDatabase) {
    return { versionGuard: (...args: Parameters<typeof ownerVersionGuard> extends [
            SqlDatabase,
            ...infer Rest
        ] ? Rest : never) => ownerVersionGuard(db, ...args),
        versionStep: (targetType: string, targetId: string, expectedVersion: number, now: number) => ownerVersionStep(db, targetType, targetId, expectedVersion, now) };
}
