import "server-only";
import { nativeCommerceReadPlan } from "./native-commerce-read";
/** Closed owner projections for Platform, Organization and Procurement joins
 * (`commerce_rd_dedupe_*` in `native_commerce_read_sql.rs`,
 * retire.commerce.next-read-family-22): the exact texts the retired dedupe
 * helpers rendered. Each kind is planned once through the owner command-plan
 * route and cached; a rejected plan evicts so the next call retries. Original
 * filters, bindings and supplied transactions remain with the caller. */
const KINDS = {
  commerce_fulfillment_lines: "commerce_rd_dedupe_fulfillment_lines",
  commerce_fulfillments: "commerce_rd_dedupe_fulfillments",
  commerce_order_lines: "commerce_rd_dedupe_order_lines",
  commerce_orders: "commerce_rd_dedupe_orders",
  commerce_products: "commerce_rd_dedupe_products",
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
export async function platformOwnerProjectionSources() {
  const entries = await Promise.all(
    (Object.entries(KINDS) as [keyof typeof KINDS, string][]).map(
      async ([key, kind]) => [key, await planCached(kind)] as const,
    ),
  );
  const planned = Object.fromEntries(entries) as { [K in keyof typeof KINDS]: string };
  return Object.freeze({
    commerce_fulfillment_lines: planned.commerce_fulfillment_lines,
    commerce_fulfillments: planned.commerce_fulfillments,
    commerce_order_lines: planned.commerce_order_lines,
    commerce_orders: planned.commerce_orders,
    commerce_products: planned.commerce_products,
    commerce_settings: planned.commerce_settings,
    commerce_warehouses: planned.commerce_warehouses,
  } as const);
}
