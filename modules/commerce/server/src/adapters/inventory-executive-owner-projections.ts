import "server-only";
import { nativeCommerceReadPlan } from "./native-commerce-read";
/** Closed native projections for Inventory, Planning, Manufacturing and Project snapshots. The four `RD_PROJECTION_*` fragments and the five `commerce_rd_dedupe_*` closed projections (retire.commerce.next-read-family-22) are planned from the native `SOURCE_FRAGMENTS` channel (zero binds) and cached; a rejected plan evicts so the next call retries. Callers retain their original scope/authority filters and execute the composed statement in their supplied transaction. No SQL or relation name is accepted from a caller. */
const PROJECTION_KINDS = {
  commerce_fulfillment_lines: "commerce_rd_dedupe_fulfillment_lines",
  commerce_fulfillments: "commerce_rd_dedupe_fulfillments",
  commerce_order_lines: "commerce_rd_projection_order_lines",
  commerce_products: "commerce_rd_projection_products",
  commerce_return_lines: "commerce_rd_projection_return_lines",
  commerce_return_lot_allocations: "commerce_rd_projection_return_lot_allocations",
  commerce_returns: "commerce_rd_dedupe_returns",
  commerce_settings: "commerce_rd_dedupe_settings",
  commerce_warehouses: "commerce_rd_dedupe_warehouses",
} as const;
const cache = new Map<string, Promise<string>>();
function planCached(kind: string): Promise<string> {
  let sql = cache.get(kind);
  if (!sql) {
    sql = nativeCommerceReadPlan(kind, []).then((plan) => plan.sql);
    sql.catch(() => cache.delete(kind));
    cache.set(kind, sql);
  }
  return sql;
}
export async function inventoryExecutiveOwnerProjectionsAsync() {
  const entries = await Promise.all(
    (Object.entries(PROJECTION_KINDS) as [keyof typeof PROJECTION_KINDS, string][]).map(
      async ([key, kind]) => [key, await planCached(kind)] as const,
    ),
  );
  const planned = Object.fromEntries(entries) as { [K in keyof typeof PROJECTION_KINDS]: string };
  return Object.freeze({
    commerce_fulfillment_lines: planned.commerce_fulfillment_lines,
    commerce_fulfillments: planned.commerce_fulfillments,
    commerce_order_lines: planned.commerce_order_lines,
    commerce_products: planned.commerce_products,
    commerce_return_lines: planned.commerce_return_lines,
    commerce_return_lot_allocations: planned.commerce_return_lot_allocations,
    commerce_returns: planned.commerce_returns,
    commerce_settings: planned.commerce_settings,
    commerce_warehouses: planned.commerce_warehouses,
  } as const);
}
