# Procurement
## Purpose
Purchasing for one Holding: purchase requests, RFQ award/transition, supplier promises/deliveries, supplier bills and payment reads; qualified native slices are listed in `modules/procurement/server/src/lib.rs`.
## Business owner
Owner `procurement` (`erpx-procurement-server` in `modules/procurement/server/Cargo.toml`); composition in `platform/composition/src/` is the sole Rust caller, e.g. `platform/composition/src/rfq_bind.rs`, `platform/composition/src/finance_journal_detail.rs`.
## Feature map
Slices by use case under `modules/procurement/server/src/{domain,application,adapters}/`: `supplier_promise_{command,history}.rs`, `supplier_bill_{command,detail,policy_read,handoff}.rs`, `native_r3_rfq.rs` + `rfq_{award,transition,request_status}.rs`, `procurement_work.rs`, `purchase_request_progress.rs`, `supplier_payment_read.rs`.
## Public interfaces
Only `pub mod public` in `modules/procurement/server/src/lib.rs` / `modules/procurement/server/src/public/mod.rs` (promise/bill commands + HTTP, `native_r3_rfq`, `finance_supplier_bill_match`, `portal_commerce_locks`, `procurement_work`); Dioxus entry `modules/procurement/ui/src/lib/command.ts` with consoles in `modules/procurement/ui/src/components/`.
## Dependencies
Server deps in `modules/procurement/server/Cargo.toml` (`erpx-commerce-server`, `erpx-files-server`, `erpx-identity-access-server`, `erpx-records-server`, platform shared/runtime, `erpx-workflow-server`, `sqlx`); Finance bill matching is exposed for Finance composition, not owned here; many retained `.ts` files remain beside Rust and some paths stay lead-integration/TS per `modules/procurement/server/src/lib.rs`.
## Business invariants
Actor checks in domain (`modules/procurement/server/src/domain/native_r3_rfq.rs`, `modules/procurement/server/src/domain/supplier_promise_command.rs`): `commerce.read`/`commerce.purchase`/`commerce.approve` with Holding scope and expiry, enforced as `require_read`/`require_purchase`/`require_approve` in `modules/procurement/server/src/application/`; RFQ approve gates transitions in `modules/procurement/server/src/domain/rfq_transition.rs`; promise replay is idempotency-key/version checked.
## Transaction boundaries
Adapters require the caller's serializable transaction and lock rows `FOR UPDATE` where staged (`modules/procurement/server/src/adapters/supplier_promise_command.rs`, `modules/procurement/server/src/adapters/supplier_bill_command.rs`, `modules/procurement/server/src/adapters/native_r3_rfq_write.rs`); no commit inside the owner crate — composition owns the Holding transaction.
## Relevant tests
`modules/procurement/server/tests/` (`rust-rfq-http.test.rs`, `rust-supplier-bill-command-http.test.rs`, `rust-planned-write-postgres.test.rs`) and Cargo-registered `tests/unit/procurement/rust-rfq-award.test.rs`, `tests/unit/procurement/rust-supplier-promise-command.test.rs`, `tests/integration/procurement/rust-supplier-bill-command-postgres.test.rs`.
## How to extend
Add the use case as `domain/<feature>.rs` + `application/<feature>.rs` + `adapters/<feature>.rs` with a command/query split and explicit actor permission, export it only via `modules/procurement/server/src/public/mod.rs`, wire it in `platform/composition/src/`, and register tests in `modules/procurement/server/Cargo.toml`.
