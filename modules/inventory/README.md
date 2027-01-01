# inventory

## Purpose
Stock truth for ERPX: receipts, issues, and the stock register; availability and reservations; consumption by field service, POS, and commerce; physical counts; transfers and in-transit stock; landed-cost valuation and reorder points. Entry `modules/inventory/server/src/lib.rs` exposes only `pub mod public`.
## Business owner
`modules/inventory/` (`erpx-inventory-server`) owns quantities, lots, valuation, and movement plans. Commerce owns orders, field service owns visits, finance owns journals — inventory receives their confirmed effects and returns costed movements, never their records.
## Feature map
- Stock write/read: `public/stock_register.rs`, `stock_receipt.rs`, `stock_issue.rs`, `stock_write.rs`, `movement_read.rs` over `domain/stock_register.rs`, `stock_receipt.rs`, `stock_issue.rs`.
- Availability: `domain/availability.rs` and `public/availability_read.rs` validate rows (`validate_row`, company check, `MAX_ROWS` 1000) for available-to-promise reads; `reservation_alerts` reports shortfalls.
- Consumption: `domain/consumption.rs` (`require_stock`, `require_lot_allocations`, `cost_lot`, `finish_consumption`) via `application/consumption.rs` and `field_service_consumption.rs`, plus `pos_consumption` and `consumption_finance` public modules.
- Counts: `domain/counts.rs` plans saves/transitions (`plan_count_save`, `plan_count_transition`); `service_initial_physical_count` and its revision flow onboard opening stock.
- Transfers/transit: `domain/transfers.rs`, `transit.rs`, `public/transfers.rs`, `transit_work.rs`; transit valuation needs a dispatch date (`require_dispatch_date`).
- Valuation: `domain/valuation.rs` is re-exported publicly — scaled milliunit values, landed-cost allocation by weight, reorder point in milliunits; `landed_costs` and lot purchase modules attach costs to receipts.
## Public interfaces
- `pub use crate::domain::valuation::{MAX_SAFE_UNITS, TransitValuation, allocate_landed_cost, reorder_point_milli, require_dispatch_date, scaled_inventory_value, transit_quantity_value}` plus `pub mod consumption`, `commerce_receipt`, `commerce_order_cancellation`, `counts`, `transfers`, `stock_*`, `field_service_*`, `service_initial_physical_count`.
- Retained callers: `platform/composition/src/inventory_transfer_commands.rs`, `inventory_transit_commands.rs`, `service_initial_physical_stock_action.rs`, `field_service_package_settlement.rs`.
## Dependencies
- Crate `erpx-inventory-server` (`autotests = false`): `serde`, `serde_json`, `sqlx`, `sha2`, platform shared/runtime, commerce, quality; dev-dependencies workflow, finance, tokio, uuid. No Dioxus/HTTP types in domain.
## Business invariants
- Money/quantity scale: `MAX_SAFE_UNITS` = 9,007,199,254,740,991 (JS safe integer); all valuation math stays in scaled milliunits, never floats (`domain/valuation.rs`).
- Landed cost: `allocate_landed_cost(total, weights)` must conserve the total across lots; transit quantity is valued only with a dispatch date.
- Consumption cannot exceed stock: `require_stock` and `require_lot_allocations` run before `cost_lot`; tracked lots must be allocated explicitly.
- Count plans are bounded: `MAX_LINES` 50, `MAX_ALLOCATIONS` 500, `MAX_REASON` 2000 (`domain/counts.rs`); state changes only via `plan_count_transition` action/status pairs.
- Availability rows are validated per company before use; an invalid row fails the read instead of silently dropping stock.
## Transaction boundaries
- `adapters/native_command_postgres.rs` runs on the caller-owned serializable connection and never opens a transaction; it refuses when not `is_in_transaction`. Composition owns the transaction so a stock movement and its finance/commerce posting commit or roll back together, with no remote call inside.
- `server/src/adapters/native_command_sql.rs` was historically derived from the retired TypeScript write literals named in its header; inventory now maintains the current Rust statements directly, with no current regenerator in this repo reproducing it. This copy is distinct from the procurement `native_read_sql.rs`/`native_command_sql.rs` and platform-runtime `native_command_sql.rs` registries, which have separate owners. Changes preserve statement order, positional binds, inventory ownership, and the caller-owned serializable contract above; focused checks are the file's inline order/bind tests and the tests listed under Relevant tests.
## Relevant tests
- Unit: `tests/unit/inventory/rust-valuation.test.rs` (oracle `fixtures/inventory/rust-valuation`, generator `scripts/testing/fixtures/generate-inventory-rust-oracle.ts`), `rust-stock-register.test.rs`, `rust-stock-receipt.test.rs`, `rust-stock-issue.test.rs`, `rust-service-initial-physical-count.test.rs`.
- Integration: `tests/integration/inventory/rust-stock-register-postgres.test.rs`, `rust-stock-issue-postgres.test.rs`, `rust-consumption-planning-postgres.test.rs`, `rust-commerce-order-cancellation-postgres.test.rs`, `rust-inventory-transfer-postgres.test.rs`, `rust-transit-count-writers-postgres.test.rs`; module tests `server/tests/{options,count_page,plan_execute}_postgres.rs`.
## How to extend
- New movement: pure plan function in `domain/` (reuse `valuation.rs` scaling/allocation, never reimplement), orchestration in `application/`, minimal `public/` export, Postgres adapter running inside the caller's transaction, plus unit oracle test and Postgres integration test. Keep order/visit/journal records in their owners.
