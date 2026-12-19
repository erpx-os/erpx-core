import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import {nativePlanningGuard,nativePlanningWrite} from "./native-planning-read";
function ownerVersionGuard(db: SqlDatabase, commandId: string, targetType: string, targetId: string, actor: WorkContext, version: number, index: number) {
    if (targetType !== "planning_scenario")
        return null;
    return nativePlanningGuard(db, commandId, `attachment-owner-${index}`, "attachments.planning-scenario-version-guard", [targetId, actor.companyId, version]);
}
function ownerVersionStep(db: SqlDatabase, targetType: string, targetId: string, expectedVersion: number, now: number, companyId: string) {
    if (targetType !== "planning_scenario")
        return null;
    return nativePlanningWrite("attachments.planning-scenario-version-step", [now, targetId, companyId, expectedVersion], db);
}
export function attachmentServicePlanningFacts(db: SqlDatabase) {
    return { versionGuard: (...args: Parameters<typeof ownerVersionGuard> extends [
            SqlDatabase,
            ...infer Rest
        ] ? Rest : never) => ownerVersionGuard(db, ...args),
        versionStep: (targetType: string, targetId: string, expectedVersion: number, now: number, companyId: string) => ownerVersionStep(db, targetType, targetId, expectedVersion, now, companyId) };
}
