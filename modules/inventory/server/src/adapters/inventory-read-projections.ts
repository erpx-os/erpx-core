import contract from "./owner-projection-head-sources.json" with { type: "json" };
const heads = contract as { readonly inventoryLedger: string };
/** Canonical owner-local fixed projection for the Inventory ledger. The
 * native inventory read registry states the same fixed ledger selection;
 * every caller-unit join shares this one contract value, so no duplicate
 * TS statement remains. Exact bytes live in the Rust-owned contract
 * `owner-projection-head-sources.json` (`include_str!` in
 * adapters/owner_projection_head.rs). */
export const inventoryLedgerProjectionSql = heads.inventoryLedger;
/** Stock Count status is now owned by the native read registry as
 * `inventory_rd_count_status`; callers use the SQL-free `countStatus` bridge. */
/** Both command-receipt replay probes are owned by the native read registry:
 * `inventory_rd_purchase_replay` and `inventory_rd_command_replay`. Callers use
 * the SQL-free `purchaseReplayExists` / `commandReplayExists` bridges. */
