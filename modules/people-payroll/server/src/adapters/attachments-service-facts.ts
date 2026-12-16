import { nativePpGuard, nativePpStatement } from '@erpx/people-payroll-server/adapters/native-people-payroll-command';
import { PP_LOCK_LEAVE_REQUEST_ROW, ppLockFirst } from './pp-lock-tail-r68-native';
import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
const allowedTargets = new Set<string>(["expense_claim", "expense_payment", "leave_request"]);
const recordVersionKinds: Record<string, 'pp_attachments_record_version' | 'pp_attachments_payment_version'> = {
    "expense_claim": 'pp_attachments_record_version',
    "expense_payment": 'pp_attachments_payment_version',
};
function ownerVersionGuard(_db: SqlDatabase, commandId: string, targetType: string, targetId: string, actor: WorkContext, version: number, index: number) {
    if (!allowedTargets.has(targetType))
        return null;
    const companyId = actor.companyId;
    const guardKinds: Record<string, string> = { "leave_request": "pp_guard_attachment_owner_leave_request", "expense_claim": "pp_guard_attachment_owner_expense_claim", "expense_payment": "pp_guard_attachment_owner_expense_payment" };
    const kind = guardKinds[targetType];
    if (!kind)
        throw new ApiError(422, "ATTACHMENT_TARGET_UNSUPPORTED", "This file target has no atomic version guard.");
    return nativePpGuard(kind, commandId, `attachment-owner-${index}`, [targetId, companyId, version]);
}
function ownerVersionStep(_db: SqlDatabase, targetType: string, targetId: string, expectedVersion: number, now: number) {
    if (!allowedTargets.has(targetType))
        return null;
    if (targetType === "leave_request")
        return nativePpStatement('pp_attachments_leave_request').bind(now, targetId, expectedVersion);
    const kind = recordVersionKinds[targetType];
    if (!kind)
        throw new ApiError(422, "RECORD_ATTACHMENT_BIND_UNSUPPORTED", "This record does not support standalone document binding.");
    // The table is fixed by this allow-list; no SQL is assembled in TypeScript.
    return nativePpStatement(kind).bind(now, targetId, expectedVersion);
}
export function attachmentServicePeoplePayrollFacts(db: SqlDatabase) {
    return { versionGuard: (...args: Parameters<typeof ownerVersionGuard> extends [
            SqlDatabase,
            ...infer Rest
        ] ? Rest : never) => ownerVersionGuard(db, ...args),
        versionStep: (targetType: string, targetId: string, expectedVersion: number, now: number) => ownerVersionStep(db, targetType, targetId, expectedVersion, now),
        readLeaveRequests4: (facts: {
            targetId: string;
            companyId: string;
        }) => { return ppLockFirst<{
            id: string;
        }>(PP_LOCK_LEAVE_REQUEST_ROW, [facts.targetId, facts.companyId], db, facts.companyId); },
        readLeaveRequests132: (facts: {
            target_id: string;
            company_id: string;
        }) => { return ppLockFirst<{
            id: string;
        }>(PP_LOCK_LEAVE_REQUEST_ROW, [facts.target_id, facts.company_id], db, facts.company_id); } };
}
