import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { nativeMarketingGuard } from "./native-marketing-guard";
import { nativeMarketingStatement } from "./native-marketing-read";
const allowedTargets = new Set<string>(["marketing_campaign"]);
function ownerVersionGuard(db: SqlDatabase, commandId: string, targetType: string, targetId: string, actor: WorkContext, version: number, index: number) {
    if (!allowedTargets.has(targetType))
        return null;
    const companyId = actor.companyId;
    const aliases: Record<string, {
        table: string;
        extra?: string;
    }> = { "marketing_campaign": { "table": "marketing_campaigns" } };
    const item = aliases[targetType];
    if (!item)
        throw new ApiError(422, "ATTACHMENT_TARGET_UNSUPPORTED", "This file target has no atomic version guard.");
    return nativeMarketingGuard(db, commandId, `attachment-owner-${index}`, "marketing_guard_attachment_campaign_version", [targetId, companyId, version]);
}
function ownerVersionStep(db: SqlDatabase, targetType: string, targetId: string, expectedVersion: number, now: number, companyId: string) {
    if (!allowedTargets.has(targetType))
        return null;
    if (!companyId)
        throw new ApiError(422, "ATTACHMENT_COMPANY_REQUIRED", "This file target requires a company scope.");
    void now;
    return nativeMarketingStatement(db, "marketing_attachment_campaign_version_step", [targetId, companyId, expectedVersion]);
}
export function attachmentServiceMarketingFacts(db: SqlDatabase) {
    return { versionGuard: (...args: Parameters<typeof ownerVersionGuard> extends [
            SqlDatabase,
            ...infer Rest
        ] ? Rest : never) => ownerVersionGuard(db, ...args),
        versionStep: (targetType: string, targetId: string, expectedVersion: number, now: number, companyId: string) => ownerVersionStep(db, targetType, targetId, expectedVersion, now, companyId) };
}
