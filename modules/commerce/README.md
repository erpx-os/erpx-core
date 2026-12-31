# commerce
## Purpose
Commercial orders and after-sales money/stock consequences: quotation and sales/purchase order lifecycle, invoicing, returns, sales delivery and goods receipt, masters/pricing/overview reads, and posting-setup prerequisites.
## Business owner
`erpx-commerce-server` (`modules/commerce/server/`). Per `modules/commerce/server/src/lib.rs` the qualified native slice covers Commerce-owned quotation/sales-order headers/lines and safe lifecycle transitions that do not move Inventory, post Finance, or mutate Quality; retained TypeScript owners remain beside Rust until their slices land — not a completed migration.
## Feature map
Order lifecycle (kinds/states/actions, transitions): `modules/commerce/server/src/domain/order.rs` + `application/order.rs` + `adapters/order.rs`, HTTP in `adapters/order_http.rs`.
Invoicing: `domain/commerce_invoicing.rs` + `adapters/commerce_invoicing_backend.rs`/`commerce_invoicing_http.rs`. Returns: `domain/commerce_returns.rs` + `adapters/commerce_returns_backend.rs`/`commerce_returns_http.rs`.
Delivery/receipt: `domain/sales_delivery.rs`, `domain/receipt.rs`, `application/fulfillment.rs`; masters/pricing/overview/posting-setup: `domain/commerce_masters.rs`, `adapters/commerce_pricing_backend.rs`, `adapters/posting_setup.rs`, `domain/posting_setup.rs`.
Cross-owner reads stay read-only sources, e.g. `adapters/finance_payable_source.rs`, `adapters/quality_receipt_origin.rs`, `adapters/supplier_promise_source.rs` — Commerce never writes Finance/Inventory/Quality tables here.
Native read registry (planners/lookups pure, never commits): `adapters/native_commerce_read_sql.rs` holds every `RD_*`/`RD_GUARD_*` kind, `WRITES`/`write_statement`, `STATEMENTS` order, `read_statement` and `plan_commerce_{built,eng,dynamic}`; `adapters/native_commerce_read_exec.rs` executes read plans on the caller pool (exception: `run_lock_on_pool` begins/commits its own transaction for lock plans), `public/native_commerce_read_sql.rs` re-exports kinds to composition callers, and `adapters/native_read.rs` owns the distinct `BoundPlan`/`ReadScope`/`bind` primitives. Preserve `(kind, sql, bind_count)` and `STATEMENTS` order when partitioning this registry by family.
## Public interfaces
Crate root exposes `pub mod public` (`modules/commerce/server/src/lib.rs`); canonical module list is `modules/commerce/server/src/public/mod.rs` (native read registry (`native_commerce_read_sql`, `native_read`), order, invoicing, returns, pricing, masters, overview, posting setup, sources). Point here instead of duplicating the inventory.
Representative write: `domain/order.rs` `authorize_transition`/`TransitionCommand{key, expected_version}` producing `TransitionPlan`, executed by `application/order.rs` and `adapters/order.rs`.
Callers wire it only as `erpx-commerce-server` from `platform/composition/Cargo.toml`.
## Dependencies
`modules/commerce/server/Cargo.toml`: `erpx-pos-server`, `erpx-platform-shared-server`, `erpx-platform-runtime-server`, `erpx-workflow-server`, `sqlx`/`serde`/`serde_json`/`sha2`/`url` (dev-only: `erpx-finance-server`, `erpx-inventory-server`).
UI is retained TypeScript only (`modules/commerce/ui/src/components/`, `lib/`, `public/native-commerce-*.ts`); no Rust UI crate exists for this owner yet.
## Business invariants
Authorization is permission-string based on the Identity-authorized actor (`domain/order.rs` `CommerceOrderActor::require_read/require_write/require_write_kind/require_approve`); kind permission is rechecked after the scoped order is locked.
Segregation of duties: approval and confirmed cancellation require an independent approver/canceller (`needs_approver`, `independent_approver_required`); discounting requires a reason (`discount_reason_required`).
Fail-closed cross-owner guards (header contract in `lib.rs`): sales-order approval needs the retained Finance credit guard, confirmed cancellation needs the retained Inventory reversal guard — neither moves stock or posts money in this slice.
Concurrency/idempotency: `expected_version` + `expected_state` must match (`version_conflict`), replays by `CommandKey` raise `idempotency_conflict` on payload mismatch; returns reuse retained `quantityMilli`/`scaledAmount` money math (`domain/commerce_returns.rs`).
## Transaction boundaries
Mixed, stated per adapter: `adapters/order.rs` and `adapters/owner_write_postgres.rs` require the caller's serializable Holding transaction and never commit.
Owning backends `adapters/commerce_invoicing_backend.rs`, `commerce_returns_backend.rs`, `commerce_masters_backend.rs`, `commerce_pricing_backend.rs` run `PgUnitOfWork::run(TransactionOptions)` and own commit/rollback. No remote call is waited on inside a transaction.
## Relevant tests
Registered in `modules/commerce/server/Cargo.toml` `[[test]]` entries — treat that list as canonical. Representative: `tests/unit/commerce/rust-commerce-order.test.rs`, `tests/unit/commerce/rust-commerce-order-http.test.rs`, `tests/unit/commerce/rust-sales-delivery.test.rs`, `tests/unit/commerce/rust-commerce-return-lines.test.rs`.
Postgres counterparts: `tests/integration/commerce/rust-commerce-order-postgres.test.rs`, `tests/integration/commerce/rust-commerce-purchase-order-postgres.test.rs`, `tests/integration/commerce/rust-sales-delivery-postgres.test.rs`, plus read-registry parity `tests/integration/commerce/rust-commerce-residual-read-parity-postgres.test.rs`.
## How to extend
Add the use case in `domain/` (pure rules + `CommandKey`/`expected_version` plan), orchestrate in `application/`, implement the backend/HTTP in `adapters/`, re-export from `public/mod.rs`, register unit + Postgres tests in `Cargo.toml`. Cross-owner effects stay behind read-only sources or fail-closed guards until a proven replacement transaction exists.
