# finance
## Purpose
- Finance owner for journals, invoices, payments, periods/tax and reporting in `modules/finance/server/` (crate `erpx-finance-server`, `modules/finance/server/src/lib.rs`); legacy TS in `modules/finance/ui/` remains, Dioxus caller in `products/finance/ui/src/invoices/void.rs`. No migration-complete claim.
## Business owner
- `modules/finance/`; cross-owner access only via `modules/finance/server/src/public/mod.rs` exports. Representative slice: sales-invoice void.
## Feature map
- Pilot slice: pure rules `modules/finance/server/src/invoices/void.rs`, Postgres adapters `modules/finance/server/src/adapters/sales_invoice_void.rs` (void transaction/SQL) and `modules/finance/server/src/adapters/sales_invoice_edit.rs` (edit), export `modules/finance/server/src/public/sales_invoice_edit.rs`.
- Other features (journals, money, instruments, tax, payments): use `modules/finance/server/src/domain/`, `application/`, `adapters/` and `public/mod.rs` as pointers; do not duplicate their inventories here.
## Public interfaces
- Only `pub mod public` is public in `modules/finance/server/src/lib.rs`; e.g. `SalesInvoiceVoidInput`/`SalesInvoiceVoidResult` re-exported from `modules/finance/server/src/public/sales_invoice_edit.rs`.
- Retained callers: HTTP `platform/composition/src/finance_journal_detail_http.rs` → `platform/composition/src/finance_journal_detail.rs::void_sales_invoice` → adapter; TS `modules/finance/ui/src/adapters/server/native-sales-invoice-edit.ts::nativeSalesInvoiceVoid`.
## Dependencies
- `modules/finance/server/Cargo.toml`: `sqlx`, `serde`/`serde_json`, `erpx-platform-shared-server`, `erpx-platform-runtime-server`, `erpx-workflow-server`, `erpx-assets-server`, `erpx-commerce-server` (acyclic owner-port edges noted there); optional `ts-rs`/`utoipa` (`contracts` feature).
## Business invariants
- Void (`modules/finance/server/src/invoices/void.rs`): only `receivable`+`standalone`, only `draft` with `version == expected_version >= 1`; result `voided`, `version+1`; hash mismatch on replay is conflict, matched hash restores saved result.
- Authorization is upstream, not in pure rules: composition requires `finance.write` + `module.finance.read`, holding/company match, no branch/department scope, `Idempotency-Key`; adapter rechecks non-empty company/user/assignment and rejects branch/department scope (`COMPANY_SCOPE_REQUIRED`).
## Transaction boundaries
- Caller transaction owns atomicity: composition `execute_with_sources_deferred` opens it; `void_sales_invoice` in `modules/finance/server/src/adapters/sales_invoice_edit.rs` requires serializable in-transaction connection, guarded `UPDATE ... WHERE company_id AND status='draft' AND version AND source_type='standalone'` plus `command_receipts` insert in same transaction. Non-owned invoice returns `None` (no write, owner path stays authoritative). No remote call inside.
## Relevant tests
- Inline: `modules/finance/server/src/invoices/void.rs` (`scoped`/`owns`/`editable`/`replay`); Postgres: `tests/integration/finance/rust-sales-invoice-edit-postgres.test.rs`; TS: `tests/unit/finance/native-catchall-invoices-edit-void.test.ts`; Dioxus HTTP: `products/finance/ui/tests/screen_tests.rs::http_void_invoice_posts_exact_shape`. Roots registered in `modules/finance/server/Cargo.toml` `[[test]]`.
## How to extend
- Add pure rule beside `modules/finance/server/src/invoices/void.rs` pattern (`modules/finance/server/src/<feature>/<use_case>.rs`), adapter in `adapters/`, minimal `public/` export, composition wiring under separate grant, focused tests above style. Preserve `None`-for-non-owned and receipt replay.
