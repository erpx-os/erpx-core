import "server-only";
import { nativeStatement } from "@erpx/platform-runtime-server/public/native-plan";
import type { SqlDatabase, SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";
import contract from "./ecommerce-read-tail-r3-sources.json" with { type: "json" };

/**
 * Native-owned Ecommerce read-tail r3 plan adapter. The exact fixed cart,
 * checkout, source-identity and repository single-row statements live in the owner JSON contract
 * (bound into `erpx-ecommerce-server` with `include_str!`); this bridge
 * selects a closed kind and prepares the returned statement on the caller's
 * already-open unit. It emits no SQL and accepts no caller-supplied statement
 * or relation name.
 */
type PlanSource = typeof contract;
type EcommerceNativePlanKind = keyof PlanSource;

const binds: Record<EcommerceNativePlanKind, number> = {
  ecommerceCartRead: 6,
  ecommerceCartLock: 6,
  ecommerceCheckoutLock: 6,
  ecommerceSourceChannelRead: 1,
  ecommerceSourceListingRead: 1,
  ecommerceSourceCartRead: 1,
  ecommerceSourceCheckoutRead: 1,
  ecommerceCommerceProductsLock: 0,
  ecommerceEcommerceSourcesLock: 0,
  ecommercePackageSourcesLock: 0,
  ecommerceListingRead: 2,
  ecommerceCartLinesRead: 1,
  ecommerceChannelReviewRead: 2,
  ecommerceListingReviewRead: 2,
  ecommerceCheckoutDetailRead: 6,
};

export const RD_CART = "ecommerce_rd_cart" as const;
export const RD_SOURCE_CHANNEL = "ecommerce_rd_source_channel" as const;
export const RD_SOURCE_LISTING = "ecommerce_rd_source_listing" as const;
export const RD_SOURCE_CART = "ecommerce_rd_source_cart" as const;
export const RD_SOURCE_CHECKOUT = "ecommerce_rd_source_checkout" as const;
export const LOCK_CART = "ecommerce_lock_cart" as const;
export const LOCK_CHECKOUT = "ecommerce_lock_checkout" as const;
export const LOCK_COMMERCE_PRODUCTS = "ecommerce_lock_commerce_products" as const;
export const LOCK_ECOMMERCE_SOURCES = "ecommerce_lock_ecommerce_sources" as const;
export const LOCK_PACKAGE_SOURCES = "ecommerce_lock_package_sources" as const;
export const RD_LISTING = "ecommerce_rd_listing" as const;
export const RD_CART_LINES = "ecommerce_rd_cart_lines" as const;
export const RD_CHANNEL_REVIEW = "ecommerce_rd_channel_review" as const;
export const RD_LISTING_REVIEW = "ecommerce_rd_listing_review" as const;
export const RD_CHECKOUT_DETAIL = "ecommerce_rd_checkout_detail" as const;

type EcommerceNativePlanId =
  | typeof RD_CART
  | typeof RD_SOURCE_CHANNEL
  | typeof RD_SOURCE_LISTING
  | typeof RD_SOURCE_CART
  | typeof RD_SOURCE_CHECKOUT
  | typeof LOCK_CART
  | typeof LOCK_CHECKOUT
  | typeof LOCK_COMMERCE_PRODUCTS
  | typeof LOCK_ECOMMERCE_SOURCES
  | typeof LOCK_PACKAGE_SOURCES
  | typeof RD_LISTING
  | typeof RD_CART_LINES
  | typeof RD_CHANNEL_REVIEW
  | typeof RD_LISTING_REVIEW
  | typeof RD_CHECKOUT_DETAIL;

const sources: Record<EcommerceNativePlanId, { source: EcommerceNativePlanKind; lock: boolean }> = {
  [RD_CART]: { source: "ecommerceCartRead", lock: false },
  [RD_SOURCE_CHANNEL]: { source: "ecommerceSourceChannelRead", lock: false },
  [RD_SOURCE_LISTING]: { source: "ecommerceSourceListingRead", lock: false },
  [RD_SOURCE_CART]: { source: "ecommerceSourceCartRead", lock: false },
  [RD_SOURCE_CHECKOUT]: { source: "ecommerceSourceCheckoutRead", lock: false },
  [LOCK_CART]: { source: "ecommerceCartLock", lock: true },
  [LOCK_CHECKOUT]: { source: "ecommerceCheckoutLock", lock: true },
  [LOCK_COMMERCE_PRODUCTS]: { source: "ecommerceCommerceProductsLock", lock: true },
  [LOCK_ECOMMERCE_SOURCES]: { source: "ecommerceEcommerceSourcesLock", lock: true },
  [LOCK_PACKAGE_SOURCES]: { source: "ecommercePackageSourcesLock", lock: true },
  [RD_LISTING]: { source: "ecommerceListingRead", lock: false },
  [RD_CART_LINES]: { source: "ecommerceCartLinesRead", lock: false },
  [RD_CHANNEL_REVIEW]: { source: "ecommerceChannelReviewRead", lock: false },
  [RD_LISTING_REVIEW]: { source: "ecommerceListingReviewRead", lock: false },
  [RD_CHECKOUT_DETAIL]: { source: "ecommerceCheckoutDetailRead", lock: false },
};

function source(kind: EcommerceNativePlanId) {
  const entry = sources[kind];
  if (!entry) throw new Error("ECOMMERCE_NATIVE_PLAN_KIND_INVALID");
  return { sql: contract[entry.source], bindCount: binds[entry.source], lock: entry.lock };
}

/** Prepare one closed owner plan on the caller's open unit. */
function ecommerceNativePlan(
  database: SqlDatabase,
  kind: EcommerceNativePlanId,
  values: readonly unknown[],
): SqlStatement {
  const planned = source(kind);
  if (values.length !== planned.bindCount) throw new Error("ECOMMERCE_NATIVE_PLAN_BINDS_INVALID");
  return nativeStatement(database, { sql: planned.sql, values });
}

/** Prepare one fixed caller-unit lock on the caller's open unit. */
export function ecommerceNativeLock(
  database: SqlDatabase,
  kind: EcommerceNativePlanId,
  values: readonly unknown[] = [],
): SqlStatement {
  if (!source(kind).lock) throw new Error("ECOMMERCE_NATIVE_LOCK_KIND_REQUIRED");
  return ecommerceNativePlan(database, kind, values);
}

/** Prepare one fixed caller-unit read on the caller's open unit. */
export function ecommerceNativeRead(
  database: SqlDatabase,
  kind: EcommerceNativePlanId,
  values: readonly unknown[],
): SqlStatement {
  if (source(kind).lock) throw new Error("ECOMMERCE_NATIVE_READ_KIND_REQUIRED");
  return ecommerceNativePlan(database, kind, values);
}
