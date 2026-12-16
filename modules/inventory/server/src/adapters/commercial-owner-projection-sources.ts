import "server-only";
import contract from "./owner-projection-head-sources.json" with { type: "json" };
import { inventoryLedgerProjectionSql } from './inventory-read-projections';
const heads = contract as { readonly commerceStock: string; readonly inventoryCounts: string; readonly inventoryLotBalances: string; readonly inventoryLots: string; readonly inventoryOrderReservations: string };
/** Closed native projections for commercial owner joins. Callers retain their original scope/authority filters and execute the composed statement in their supplied transaction. No SQL or relation name is accepted from a caller. Exact bytes live in the Rust-owned contract `owner-projection-head-sources.json` (`include_str!` in adapters/owner_projection_head.rs); no statement token remains in TypeScript. */
export const commercialOwnerProjectionSources = {
  commerce_stock: heads.commerceStock,
  inventory_counts: heads.inventoryCounts,
  inventory_ledger: inventoryLedgerProjectionSql,
  inventory_lot_balances: heads.inventoryLotBalances,
  inventory_lots: heads.inventoryLots,
  inventory_order_reservations: heads.inventoryOrderReservations,
} as const;
