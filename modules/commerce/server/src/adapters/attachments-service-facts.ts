import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { nativeCommerceGuard, nativeCommerceWriteStatement } from './native-commerce-read';
import { ApiError } from "@erpx/platform-runtime-server/public/http";
const allowedTargets = new Set<string>(["commerce_fulfillment","commerce_order", "commerce_order_delivery", "commerce_return", "product", "purchase_order", "purchase_receipt"]);
function ownerVersionGuard(db: SqlDatabase, commandId: string, targetType: string, targetId: string, actor: WorkContext, version: number, index: number) {
    if (!allowedTargets.has(targetType))
        return null;
    const companyId = actor.companyId;
  if(targetType==="commerce_fulfillment")return nativeCommerceGuard(db,commandId,`attachment-owner-${index}`,'commerce_rd_guard_fulfillment_order_version',[targetId,companyId,version]);
    const guardKinds: Record<string, string> = {
        purchase_receipt: 'commerce_rd_guard_attachment_purchase_order_version',
        purchase_order: 'commerce_rd_guard_attachment_purchase_order_version',
        product: 'commerce_rd_guard_attachment_product_version',
        commerce_order: 'commerce_rd_guard_attachment_order_version',
        commerce_order_delivery: 'commerce_rd_guard_attachment_order_version',
        commerce_return: 'commerce_rd_guard_attachment_return_version',
    };
    const kind = guardKinds[targetType];
    if (!kind)
        throw new ApiError(422, "ATTACHMENT_TARGET_UNSUPPORTED", "This file target has no atomic version guard.");
    return nativeCommerceGuard(db, commandId, `attachment-owner-${index}`, kind, [targetId, companyId, version]);
}
function ownerVersionStep(db: SqlDatabase, targetType: string, targetId: string, expectedVersion: number, now: number) {
    if (!allowedTargets.has(targetType))
        return null;
    // Exact sync write kinds (separate Rust writes registry, Projects
    // precedent): planned at execution and run on the caller's unit by the
    // native effect runner, row counts unchecked as before. The two allowed
    // targets without a descriptor (commerce_fulfillment, purchase_receipt)
    // keep throwing exactly.
    switch (targetType) {
        case "purchase_order":
            return nativeCommerceWriteStatement(db, 'commerce_write_attachment_purchase_order_version_step', [now, targetId, expectedVersion]);
        case "product":
            return nativeCommerceWriteStatement(db, 'commerce_write_attachment_product_version_step', [targetId, expectedVersion]);
        case "commerce_order":
        case "commerce_order_delivery":
            return nativeCommerceWriteStatement(db, 'commerce_write_attachment_order_version_step', [now, targetId, expectedVersion]);
        case "commerce_return":
            return nativeCommerceWriteStatement(db, 'commerce_write_attachment_return_version_step', [now, targetId, expectedVersion]);
        default:
            throw new ApiError(422, "RECORD_ATTACHMENT_BIND_UNSUPPORTED", "This record does not support standalone document binding.");
    }
}
export function attachmentServiceCommerceFacts(db: SqlDatabase) {
    return { versionGuard: (...args: Parameters<typeof ownerVersionGuard> extends [
            SqlDatabase,
            ...infer Rest
        ] ? Rest : never) => ownerVersionGuard(db, ...args),
        versionStep: (targetType: string, targetId: string, expectedVersion: number, now: number) => ownerVersionStep(db, targetType, targetId, expectedVersion, now) };
}
