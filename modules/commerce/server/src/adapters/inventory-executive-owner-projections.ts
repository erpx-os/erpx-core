import "server-only";
import { nativeCommerceReadPlan } from "./native-commerce-read";
import {
  COMMERCE_FULFILLMENT_LINES_SQL,
  COMMERCE_FULFILLMENTS_SQL,
  COMMERCE_RETURNS_SQL,
  COMMERCE_SETTINGS_SQL,
  COMMERCE_WAREHOUSES_SQL,
} from "./projection-source-dedupe-sql";
/** Closed native projections for Inventory, Planning, Manufacturing and Project snapshots. The four `RD_PROJECTION_*` fragments are planned from the native `SOURCE_FRAGMENTS` channel (`commerce_rd_projection_*`, zero binds); the remaining fields keep their dedupe constants. Callers retain their original scope/authority filters and execute the composed statement in their supplied transaction. No SQL or relation name is accepted from a caller. */
const PROJECTION_KINDS = {
  commerce_order_lines: "commerce_rd_projection_order_lines",
  commerce_products: "commerce_rd_projection_products",
  commerce_return_lines: "commerce_rd_projection_return_lines",
  commerce_return_lot_allocations: "commerce_rd_projection_return_lot_allocations",
} as const;
export async function inventoryExecutiveOwnerProjectionsAsync() {
  const entries = await Promise.all(
    (Object.entries(PROJECTION_KINDS) as [keyof typeof PROJECTION_KINDS, string][]).map(
      async ([key, kind]) => [key, (await nativeCommerceReadPlan(kind, [])).sql] as const,
    ),
  );
  const planned = Object.fromEntries(entries) as { [K in keyof typeof PROJECTION_KINDS]: string };
  return Object.freeze({
    commerce_fulfillment_lines: COMMERCE_FULFILLMENT_LINES_SQL,
    commerce_fulfillments: COMMERCE_FULFILLMENTS_SQL,
    commerce_order_lines: planned.commerce_order_lines,
    commerce_products: planned.commerce_products,
    commerce_return_lines: planned.commerce_return_lines,
    commerce_return_lot_allocations: planned.commerce_return_lot_allocations,
    commerce_returns: COMMERCE_RETURNS_SQL,
    commerce_settings: COMMERCE_SETTINGS_SQL,
    commerce_warehouses: COMMERCE_WAREHOUSES_SQL,
  } as const);
}
