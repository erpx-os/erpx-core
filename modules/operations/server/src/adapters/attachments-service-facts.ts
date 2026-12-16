import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import {nativeOperationsGuard} from './native-operations-read';
import {nativeOperationsWrite,OPERATIONS_WRITE_STAFF_TASK_VERSION_STEP} from './native-operations-plan';
const allowedTargets = new Set<string>(["staff_task"]);
const recordVersionTables: Record<string, {
    table: string;
    extra?: string;
}> = { "staff_task": { "table": "staff_tasks" } };
function ownerVersionGuard(db: SqlDatabase, commandId: string, targetType: string, targetId: string, actor: WorkContext, version: number, index: number) {
    if (!allowedTargets.has(targetType))
        return null;
    const item = recordVersionTables[targetType];
    if (!item)
        throw new ApiError(422, "ATTACHMENT_TARGET_UNSUPPORTED", "This file target has no atomic version guard.");
    return nativeOperationsGuard(db, commandId, `attachment-owner-${index}`, 'operations_rd_guard_staff_task_version', [targetId, actor.companyId, version]);
}
function ownerVersionStep(db: SqlDatabase, targetType: string, targetId: string, expectedVersion: number, now: number) {
    if (!allowedTargets.has(targetType))
        return null;
    const descriptor = recordVersionTables[targetType];
    if (!descriptor)
        throw new ApiError(422, "RECORD_ATTACHMENT_BIND_UNSUPPORTED", "This record does not support standalone document binding.");
    return nativeOperationsWrite(OPERATIONS_WRITE_STAFF_TASK_VERSION_STEP, db, [now, targetId, expectedVersion]);
}
export function attachmentServiceOperationsFacts(db: SqlDatabase) {
    return { versionGuard: (...args: Parameters<typeof ownerVersionGuard> extends [
            SqlDatabase,
            ...infer Rest
        ] ? Rest : never) => ownerVersionGuard(db, ...args),
        versionStep: (targetType: string, targetId: string, expectedVersion: number, now: number) => ownerVersionStep(db, targetType, targetId, expectedVersion, now) };
}
