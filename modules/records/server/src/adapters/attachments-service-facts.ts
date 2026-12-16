import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { nativeRecordsGuard } from './native-records-read';
import { recordsCallerUnitStatement, RECORDS_PLAN_ATTACHMENT_VERSION_STEP } from './native-caller-unit';
const allowedTargets = new Set<string>(["employee_request"]);
function ownerVersionGuard(db: SqlDatabase, commandId: string, targetType: string, targetId: string, actor: WorkContext, version: number, index: number) {
    if (!allowedTargets.has(targetType))
        return null;
    return nativeRecordsGuard(db, actor.companyId, 'records_guard_employee_request_owner_version', commandId, `attachment-owner-${index}`, [targetId, actor.companyId, version]);
}
function ownerVersionStep(db: SqlDatabase, targetType: string, targetId: string, expectedVersion: number, now: number) {
    if (!allowedTargets.has(targetType))
        return null;
    return recordsCallerUnitStatement(db, RECORDS_PLAN_ATTACHMENT_VERSION_STEP, [now, targetId, expectedVersion]);
}
export function attachmentServiceRecordsFacts(db: SqlDatabase) {
    return { versionGuard: (...args: Parameters<typeof ownerVersionGuard> extends [
            SqlDatabase,
            ...infer Rest
        ] ? Rest : never) => ownerVersionGuard(db, ...args),
        versionStep: (targetType: string, targetId: string, expectedVersion: number, now: number) => ownerVersionStep(db, targetType, targetId, expectedVersion, now) };
}
