import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import {nativeInventoryGuard,nativeInventoryWriteStatement} from './native-inventory-read';
const attachmentOwnerKinds:Record<string,string>={"inventory_counts":'inventory_guard_attachment_owner_counts',"inventory_transfers":'inventory_guard_attachment_owner_transfers',"inventory_transit":'inventory_guard_attachment_owner_transit',"inventory_lots":'inventory_guard_attachment_owner_lots',"inventory_landed_costs":'inventory_guard_attachment_owner_landed_costs'};
const allowedTargets = new Set<string>(["inventory_lot", "inventory_stock_count", "inventory_transfer", "inventory_transit", "landed_cost", "stock_count", "stock_transfer"]);
const recordVersionTables: Record<string, {
    table: string;
    extra?: string;
}> = { "landed_cost": { "table": "inventory_landed_costs" }, "stock_count": { "table": "inventory_counts" }, "inventory_stock_count": { "table": "inventory_counts" }, "stock_transfer": { "table": "inventory_transfers" }, "inventory_transfer": { "table": "inventory_transfers" }, "inventory_lot": { "table": "inventory_lots" }, "inventory_transit": { "table": "inventory_transit" } };
function ownerVersionGuard(db: SqlDatabase, commandId: string, targetType: string, targetId: string, actor: WorkContext, version: number, index: number, linkedTransitId?: string, linkedTransitVersion?: number) {
    if (!allowedTargets.has(targetType))
        return null;
    const companyId = actor.companyId;
    const aliases: Record<string, {
        table: string;
        extra?: string;
    }> = { "landed_cost": { "table": "inventory_landed_costs" }, "stock_count": { "table": "inventory_counts" }, "inventory_stock_count": { "table": "inventory_counts" }, "stock_transfer": { "table": "inventory_transfers" }, "inventory_transfer": { "table": "inventory_transfers" }, "inventory_transit": { "table": "inventory_transit" }, "inventory_lot": { "table": "inventory_lots" } };
    const item = aliases[targetType];
    if (!item)
        throw new ApiError(422, "ATTACHMENT_TARGET_UNSUPPORTED", "This file target has no atomic version guard.");
    const kind = attachmentOwnerKinds[item.table];
    if (!kind || item.extra)
        throw new ApiError(422, "ATTACHMENT_TARGET_UNSUPPORTED", "This file target has no fixed native version guard.");
    const transitParent = item.table === "inventory_transfers" && linkedTransitId && linkedTransitVersion !== undefined && Number.isSafeInteger(linkedTransitVersion) && linkedTransitVersion >= 1;
    return nativeInventoryGuard(transitParent ? 'inventory_guard_attachment_owner_transfers_transit_parent' : kind, commandId, `attachment-owner-${index}`, item.table === "inventory_transit" ? [targetId, companyId, version, actor.assignmentId, actor.userId, actor.role, actor.authority?.assignmentVersion] : [targetId, companyId, version], actor, transitParent ? linkedTransitId : undefined, transitParent ? linkedTransitVersion : undefined);
}
const attachmentWriteKinds:Record<string,string>={"inventory_counts":'inventory_write_attachment_version_counts',"inventory_transfers":'inventory_write_attachment_version_transfers',"inventory_transit":'inventory_write_attachment_version_transit',"inventory_lots":'inventory_write_attachment_version_lots',"inventory_landed_costs":'inventory_write_attachment_version_landed_costs'};
function ownerVersionStep(db: SqlDatabase, targetType: string, targetId: string, expectedVersion: number, now: number) {
    if (!allowedTargets.has(targetType))
        return null;
    const descriptor = recordVersionTables[targetType];
    if (!descriptor || descriptor.extra)
        throw new ApiError(422, "RECORD_ATTACHMENT_BIND_UNSUPPORTED", "This record does not support standalone document binding.");
    const kind = attachmentWriteKinds[descriptor.table];
    if (!kind)
        throw new ApiError(422, "RECORD_ATTACHMENT_BIND_UNSUPPORTED", "This record does not support standalone document binding.");
    return nativeInventoryWriteStatement(db, kind, descriptor.table === "inventory_lots" ? [targetId, expectedVersion] : [now, targetId, expectedVersion]);
}
export function attachmentServiceInventoryFacts(db: SqlDatabase) {
    return { versionGuard: (...args: Parameters<typeof ownerVersionGuard> extends [
            SqlDatabase,
            ...infer Rest
        ] ? Rest : never) => ownerVersionGuard(db, ...args),
        versionStep: (targetType: string, targetId: string, expectedVersion: number, now: number) => ownerVersionStep(db, targetType, targetId, expectedVersion, now) };
}
