import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import {assetCallerUnitAssertion,assetCallerUnitStatement,ASSET_PLAN_ATTACHMENT_VERSION_STEP} from "./native-caller-unit";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
/** Closed attachment targets this owner can guard. The table-specific guard and
 * CAS step are native contracts; the target type only selects the closed kind. */
const allowedTargets = new Set<string>(["asset"]);
function ownerVersionGuard(db: SqlDatabase, commandId: string, targetType: string, targetId: string, actor: WorkContext, version: number, index: number) {
    if (!allowedTargets.has(targetType))
        return null;
    if (targetType !== "asset")
        throw new ApiError(422, "ATTACHMENT_TARGET_UNSUPPORTED", "This file target has no atomic version guard.");
    return assetCallerUnitAssertion(db, commandId, `attachment-owner-${index}`, [targetId, actor.companyId, version]);
}
function ownerVersionStep(db: SqlDatabase, targetType: string, targetId: string, expectedVersion: number, now: number) {
    if (!allowedTargets.has(targetType))
        return null;
    if (targetType !== "asset")
        throw new ApiError(422, "RECORD_ATTACHMENT_BIND_UNSUPPORTED", "This record does not support standalone document binding.");
    return assetCallerUnitStatement(db, ASSET_PLAN_ATTACHMENT_VERSION_STEP, [now, targetId, expectedVersion]);
}
export function attachmentServiceAssetsFacts(db: SqlDatabase) {
    return { versionGuard: (...args: Parameters<typeof ownerVersionGuard> extends [
            SqlDatabase,
            ...infer Rest
        ] ? Rest : never) => ownerVersionGuard(db, ...args),
        versionStep: (targetType: string, targetId: string, expectedVersion: number, now: number) => ownerVersionStep(db, targetType, targetId, expectedVersion, now) };
}
