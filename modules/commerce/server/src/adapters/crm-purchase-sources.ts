import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {COMMERCE_LOCK_ORDERS_SHARE,nativeCommerceLockContract} from "./native-commerce-lock";
import {nativeCommerceReadPlan} from "./native-commerce-read";
/** Exact quote/sale source identity; the CRM owner still checks the original
 * customer, scope, state and captured document versions. The order-source
 * text is planned from the native fragment kind
 * (`commerce_rd_crm_order_sources` in `native_commerce_read_sql.rs`); no SQL
 * text lives here. */
let cache: Promise<string> | undefined;
export function crmCommerceOrderSourcesAsync(): Promise<string> {
 if (!cache) {
  cache = nativeCommerceReadPlan('commerce_rd_crm_order_sources', []).then(plan => plan.sql);
  cache.catch(() => { cache = undefined; });
 }
 return cache;
}
export function crmCommerceSourceReadLocks(database:SqlDatabase){return nativeCommerceLockContract(COMMERCE_LOCK_ORDERS_SHARE,database);}
