import "server-only";
import lockPlans from "./commerce-lock-plans.json" with {type: "json"};
import {nativeStatement} from "@erpx/platform-runtime-server/public/native-plan";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import type {SqlDatabase,SqlStatement} from "@erpx/platform-runtime-server/public/runtime/types";

/** Owner lock kinds shared with the Rust `native_commerce_lock_sql` registry. */
export const COMMERCE_LOCK_ORDERS_SHARE = "commerce_lock_orders_share";
export const COMMERCE_LOCK_ORDERS_WRITER = "commerce_lock_orders_writer";
export const COMMERCE_LOCK_OWNER_SOURCES = "commerce_lock_owner_sources";
export const COMMERCE_LOCK_SETUP_SHARE = "commerce_lock_setup_share";
export const COMMERCE_LOCK_QUALITY_SOURCES = "commerce_lock_quality_sources";
export const COMMERCE_LOCK_ATTACHMENT_SOURCES = "commerce_lock_attachment_sources";
export const COMMERCE_LOCK_QUALITY_ATTACHMENT_SOURCES = "commerce_lock_quality_attachment_sources";
export const COMMERCE_LOCK_INVENTORY_ATTACHMENT_SOURCES = "commerce_lock_inventory_attachment_sources";
export const COMMERCE_LOCK_SALES_SETTLEMENT_SOURCES = "commerce_lock_sales_settlement_sources";
export const COMMERCE_LOCK_SUPPLY_SETTLEMENT_SOURCES = "commerce_lock_supply_settlement_sources";
export const COMMERCE_LOCK_LANDED_COST_SOURCES = "commerce_lock_landed_cost_sources";
export const COMMERCE_LOCK_WAREHOUSE_PRODUCT_SHARE = "commerce_lock_warehouse_product_share";
export const COMMERCE_LOCK_STOCK_WRITER = "commerce_lock_stock_writer";
export const COMMERCE_LOCK_PRODUCT_WRITER = "commerce_lock_product_writer";
export const COMMERCE_LOCK_PRODUCT_WAREHOUSE_WRITER = "commerce_lock_product_warehouse_writer";
export const COMMERCE_LOCK_SETTINGS_WRITER = "commerce_lock_settings_writer";
export const COMMERCE_LOCK_RECEIPTS_WRITER = "commerce_lock_receipts_writer";
export const COMMERCE_LOCK_RECEIPTS_SETTINGS_WRITER = "commerce_lock_receipts_settings_writer";
export const COMMERCE_LOCK_MFG_CONFIRMATION_WRITER = "commerce_lock_mfg_confirmation_writer";
export const COMMERCE_LOCK_POSTING_SOURCES_SHARE = "commerce_lock_posting_sources_share";
export const COMMERCE_LOCK_SERVICE_REFUND_SOURCES = "commerce_lock_service_refund_sources";
export const COMMERCE_LOCK_SETTINGS_SHARE = "commerce_lock_settings_share";
export const COMMERCE_LOCK_WORK_CONTEXTS_EXCLUSIVE = "commerce_lock_work_contexts_exclusive";
export const COMMERCE_LOCK_RECEIPTS_PRODUCTS_WRITER = "commerce_lock_receipts_products_writer";
export const COMMERCE_LOCK_RECEIPTS_PRODUCTS_SHARE = "commerce_lock_receipts_products_share";
export const COMMERCE_LOCK_FINANCE_REFUND_A = "commerce_lock_finance_refund_a";
export const COMMERCE_LOCK_FINANCE_REFUND_B = "commerce_lock_finance_refund_b";
export const COMMERCE_LOCK_FINANCE_REFUND_C = "commerce_lock_finance_refund_c";
export const COMMERCE_LOCK_FINANCE_PAYMENT_A = "commerce_lock_finance_payment_a";
export const COMMERCE_LOCK_FINANCE_PAYMENT_B = "commerce_lock_finance_payment_b";
export const COMMERCE_LOCK_FINANCE_PAYMENT_C = "commerce_lock_finance_payment_c";
export const COMMERCE_LOCK_FINANCE_READER = "commerce_lock_finance_reader";
export const COMMERCE_LOCK_ORDER_SHARE = "commerce_lock_order_share";
export const COMMERCE_LOCK_ORDER_STATE_SHARE = "commerce_lock_order_state_share";
export const COMMERCE_LOCK_ORDER_SOURCE_SHARE = "commerce_lock_order_source_share";
export const COMMERCE_LOCK_FULFILLMENT_UPDATE = "commerce_lock_fulfillment_update";
export const COMMERCE_LOCK_FULFILLMENT_SHARE = "commerce_lock_fulfillment_share";
export const COMMERCE_LOCK_RETURN_SHARE = "commerce_lock_return_share";
export const COMMERCE_LOCK_RETURN_UPDATE = "commerce_lock_return_update";
export const COMMERCE_LOCK_ASSIGNMENT_SHARE = "commerce_lock_assignment_share";
export const COMMERCE_LOCK_STOCK_PRODUCT_UPDATE = "commerce_lock_stock_product_update";
export const COMMERCE_LOCK_STOCK_WAREHOUSE_UPDATE = "commerce_lock_stock_warehouse_update";
export const COMMERCE_LOCK_STOCK_ROW_UPDATE = "commerce_lock_stock_row_update";
export const COMMERCE_LOCK_STOCK_QUANTITY_UPDATE = "commerce_lock_stock_quantity_update";
export const COMMERCE_LOCK_SETTINGS_ROW_UPDATE = "commerce_lock_settings_row_update";
export const COMMERCE_LOCK_WAREHOUSE_ACTIVE_SHARE = "commerce_lock_warehouse_active_share";
export const COMMERCE_LOCK_WAREHOUSES_ACTIVE_SHARE = "commerce_lock_warehouses_active_share";
export const COMMERCE_LOCK_BILLING_TEST_FINANCE_UPDATE = "commerce_lock_billing_test_finance_update";

const plans = lockPlans as Readonly<Record<string,string>>;

/** Synchronous owner-contract lock statement for callers that must return one
 * statement or batch synchronously. The statement text is the Rust-bound JSON
 * contract; the platform helper prepares it on the caller's open unit. Async
 * callers may also use the mounted `/commerce/lock-plan` route. */
export function nativeCommerceLock(kind:string,database:SqlDatabase,values:readonly unknown[]=[]):SqlStatement{
 if(!/^commerce_lock_[a-z0-9_]{1,100}$/.test(kind)||!Object.hasOwn(plans,kind))
  throw new ApiError(503,"COMMERCE_LOCK_PLAN_UNAVAILABLE","The native Commerce lock plan is unavailable.");
 if(plans[kind].split("?").length-1!==values.length)
  throw new ApiError(503,"COMMERCE_LOCK_PLAN_UNAVAILABLE","The native Commerce lock plan is unavailable.");
 return nativeStatement(database,{sql:plans[kind],values:[...values]});
}

/** Synchronous owner-contract batch for the existing array-returning helper
 * contracts consumed by Quality, Procurement, Inventory and Finance. */
export function nativeCommerceLockContract(kind:string,database:SqlDatabase):SqlStatement[]{
 return [nativeCommerceLock(kind,database)];
}
