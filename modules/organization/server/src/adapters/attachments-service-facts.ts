import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import {nativeOrgGuard} from './native-organization-owner-write';
const allowedTargets = new Set<string>(["branch_brand", "company_storefront_brand", "holding_brand"]);
function ownerVersionGuard(db: SqlDatabase, commandId: string, targetType: string, targetId: string, actor: WorkContext, version: number, index: number) {
    if (!allowedTargets.has(targetType))
        return null;
    const companyId = actor.companyId;
    if (targetType === "holding_brand")
        return nativeOrgGuard('attachment_holding_brand_guard', commandId, `attachment-owner-${index}`, [version, companyId], db, companyId);
    if (targetType === "branch_brand")
        return nativeOrgGuard('attachment_branch_brand_guard', commandId, `attachment-owner-${index}`, [version, targetId, companyId], db, companyId);
    if (targetType === "company_storefront_brand")
        return nativeOrgGuard('attachment_company_storefront_brand_guard', commandId, `attachment-owner-${index}`, [version, targetId, companyId], db, companyId);
    throw new ApiError(422, "ATTACHMENT_TARGET_UNSUPPORTED", "This file target has no atomic version guard.");
}
function ownerVersionStep(targetType: string) {
    if (!allowedTargets.has(targetType))
        return null;
    throw new ApiError(422, "RECORD_ATTACHMENT_BIND_UNSUPPORTED", "This record does not support standalone document binding.");
}
export function attachmentServiceOrganizationFacts(db: SqlDatabase) {
    return { versionGuard: (...args: Parameters<typeof ownerVersionGuard> extends [
            SqlDatabase,
            ...infer Rest
        ] ? Rest : never) => ownerVersionGuard(db, ...args),
        versionStep: (targetType: string, _targetId: string, _expectedVersion: number, _now: number) => ownerVersionStep(targetType) };
}
