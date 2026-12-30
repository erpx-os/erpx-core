# sales

## Purpose
Sales owner in `modules/sales/server/src/lib.rs`: bounded quote/sales-order document reads, Company price-list lifecycle, and confirmed-order cancellation. Quote/draft order writes stay Commerce-owned; fulfilment, returns and revenue handoff stay in retained TypeScript. UI in `modules/sales/ui/` (`@erpx/sales-ui`).
## Business owner
`modules/sales/` owns rules in `modules/sales/server/src/domain/`, use cases in `modules/sales/server/src/application/`, Postgres/HTTP in `modules/sales/server/src/adapters/`; composition in `platform/composition/src/sales.rs` calls only `modules/sales/server/src/public/`.
## Feature map
- Documents and pricing: `modules/sales/server/src/domain/sales_documents.rs` with `modules/sales/server/src/application/sales_documents.rs`; `modules/sales/server/src/domain/price_lists.rs` with `modules/sales/server/src/application/price_lists.rs`.
- Cancellation and follow-up work: `modules/sales/server/src/domain/sales_order_cancellation.rs`, `modules/sales/server/src/domain/customer_followup_work.rs`, `modules/sales/server/src/domain/sales_notification_reconciliation.rs`, `modules/sales/server/src/domain/sales_service_products.rs`, `modules/sales/server/src/domain/sales_today.rs`.
## Public interfaces
`modules/sales/server/src/public/mod.rs` re-exports `sales_documents`, `sales_price_lists` (`create_price_list`, `decide_price_list`), `sales_order_cancellation` (`cancel_confirmed_sales_order`), `customer_followup_work`, `native_lane_30`, `portal_commerce_locks` (see `modules/sales/server/src/public/sales_documents.rs`).
## Dependencies
Crate `erpx-sales-server` in `modules/sales/server/Cargo.toml`: `erpx-platform-shared-server`, `erpx-platform-runtime-server`, `erpx-identity-access-server`, `erpx-people-payroll-server`, `erpx-commercial-server`, `sqlx`. Inventory reservation-release and Finance credit guards remain external ports/retained TypeScript (domain headers in `modules/sales/server/src/domain/price_lists.rs`).
## Business invariants
Document reads require `commerce.read`, the `sales` module and an unexpired context (`SalesDocumentReadActor` in `modules/sales/server/src/domain/sales_documents.rs`); price lists are Company-scoped only, `draft` to `active` by an independent approver holding `commerce.read`, `commerce.sales`, `commerce.approve`; cancellation covers confirmed no-delivery orders only, independent canceller, exact-version CAS (`modules/sales/server/src/domain/sales_order_cancellation.rs`).
## Transaction boundaries
The caller owns the retained serializable Holding transaction; application and adapters never begin or commit (`modules/sales/server/src/application/price_lists.rs`, transaction check in `modules/sales/server/src/adapters/sales_order_cancellation.rs`). Price-list writes touch only `sales_price_lists`/`sales_price_list_items` plus receipt/audit/outbox within that caller transaction.
## Relevant tests
`modules/sales/server/tests/record_reads.rs`, `tests/unit/sales/rust-sales-documents.test.rs`, `tests/unit/sales/rust-sales-price-lists.test.rs`, `tests/unit/sales/rust-sales-order-cancellation.test.rs`, `tests/unit/sales/rust-sales-notification-reconciliation.test.rs`, as registered in `modules/sales/server/Cargo.toml`.
## How to extend
Add the domain rule in `modules/sales/server/src/domain/`, the use case in `modules/sales/server/src/application/`, Postgres/HTTP in `modules/sales/server/src/adapters/`, a minimal re-export in `modules/sales/server/src/public/`, and a focused unit/Postgres test. Do not duplicate Commerce quote/order writes.
