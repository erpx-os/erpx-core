import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {COMMERCE_LOCK_LANDED_COST_SOURCES,nativeCommerceLockContract} from "./native-commerce-lock";
import {nativeCommerceReadPlan} from "./native-commerce-read";
/** Original receipt/order/line identities. Source labels on an accounting or
 * Inventory record cannot manufacture this relationship. The receipt-source
 * text is planned from the native fragment kind
 * (`commerce_rd_landed_cost_receipt_sources` in
 * `native_commerce_read_sql.rs`); no SQL text lives here. */
let cache: Promise<string> | undefined;
export function commerceLandedCostReceiptSourcesAsync(): Promise<string> {
 if (!cache) {
  cache = nativeCommerceReadPlan('commerce_rd_landed_cost_receipt_sources', []).then(plan => plan.sql);
  cache.catch(() => { cache = undefined; });
 }
 return cache;
}
export function commerceLandedCostSourceReadLocks(database:SqlDatabase){return nativeCommerceLockContract(COMMERCE_LOCK_LANDED_COST_SOURCES,database);}
