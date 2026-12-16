import "server-only";
import lockPlans from "./inventory-lock-plans.json" with {type: "json"};
import {nativeStatement} from "@erpx/platform-runtime-server/public/native-plan";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import type {SqlDatabase,SqlStatement} from "@erpx/platform-runtime-server/public/runtime/types";

/** Owner lock kinds shared with the Rust `native_command_sql.rs` registry. */
export const INVENTORY_LOCK_COMMERCE_ATTACHMENT_STOCK_SOURCES = "inventory_lock_commerce_attachment_stock_sources";
export const INVENTORY_LOCK_COMMERCE_OWNER_STOCK_SOURCES = "inventory_lock_commerce_owner_stock_sources";
export const INVENTORY_LOCK_COMMERCE_OWNER_MOVEMENT_SOURCES = "inventory_lock_commerce_owner_movement_sources";
export const INVENTORY_LOCK_FINANCE_TRANSFER_SOURCES = "inventory_lock_finance_transfer_sources";
export const INVENTORY_LOCK_LANDED_COST_SOURCES = "inventory_lock_landed_cost_sources";
export const INVENTORY_LOCK_MAINTENANCE_SETTLEMENT_SOURCES = "inventory_lock_maintenance_settlement_sources";
export const INVENTORY_LOCK_POSTING_STOCK_SOURCES = "inventory_lock_posting_stock_sources";

const plans = lockPlans as Readonly<Record<string,string>>;

/** Synchronous owner-contract lock statement for callers that must return one
 * statement or batch synchronously. The statement text is the Rust-bound JSON
 * contract; the platform helper prepares it on the caller's open unit. */
export function nativeInventoryLockStatement(kind:string,database:SqlDatabase,values:readonly unknown[]=[]):SqlStatement{
 if(!/^inventory_lock_[a-z0-9_]{1,100}$/.test(kind)||!Object.hasOwn(plans,kind))
  throw new ApiError(503,"INVENTORY_LOCK_PLAN_UNAVAILABLE","The native Inventory lock plan is unavailable.");
 if(plans[kind].split("?").length-1!==values.length)
  throw new ApiError(503,"INVENTORY_LOCK_PLAN_UNAVAILABLE","The native Inventory lock plan is unavailable.");
 return nativeStatement(database,{sql:plans[kind],values:[...values]});
}

/** Synchronous owner-contract batch for the existing array-returning helper
 * contracts consumed by Inventory, Commerce, Finance, Maintenance and Assets. */
export function nativeInventoryLockContract(kind:string,database:SqlDatabase):SqlStatement[]{
 return [nativeInventoryLockStatement(kind,database)];
}
