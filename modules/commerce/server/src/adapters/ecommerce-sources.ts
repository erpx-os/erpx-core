import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type {Row} from '@erpx/commerce-server/public/commerce';
import { nativeCommerceReadAll, nativeCommerceReadFirst } from './native-commerce-read';
/** Owner reads use the caller's connection, including checkout transactions.
 * The functional-currency configuration read is owned by the native Commerce
 * currency port (`native-ecommerce-sources.ts`); no TS SQL mirror is retained.
 * r19: the active-options read delegates to the mounted native Commerce
 * command-plan port; the tabbed literal below is the normalized authority text.
 * r20: the warehouse candidate/active reads delegate to the same port; their
 * authority text lives in `guarded-source-dedupe-sql.ts`. */
export async function ecommerceProductCandidates(db: SqlDatabase, companyId: string) {
    return nativeCommerceReadAll<Row>('commerce_rd_product_active_options', [companyId], db);
}
export async function ecommerceWarehouseCandidates(db: SqlDatabase, actor: WorkContext) {
    return nativeCommerceReadAll<Row>('commerce_rd_warehouses_active', [actor.companyId, actor.branchId, actor.branchId], db);
}
export function ecommerceWarehouse(db: SqlDatabase, actor: WorkContext, id: string) {
    return nativeCommerceReadFirst<Row>('commerce_rd_warehouse_active', [id, actor.companyId, actor.branchId, actor.branchId], db);
}
export async function ecommerceFulfillmentCurrent(db: SqlDatabase, id: string, orderId: unknown, version: number) {
    return !!await nativeCommerceReadFirst<unknown>('commerce_rd_fulfillment_current', [id, orderId, version], db);
}
