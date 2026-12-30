# Billing

## Purpose
Holding-level billing account owned by ERPX: workspace read (account, subscription, plans, periods, costs, invoices, audit, jobs), local invoice lifecycle, platform cost/target commands, forecast, and evidence intake/scan. Stripe subscription/checkout and the durable job executor remain retained TypeScript (`modules/billing/server/src/lib.rs`).

## Business owner
`modules/billing/` (`server/` Rust + retained TS, `ui/src/components/billing-console.tsx`); caller wiring in `platform/composition/src/billing.rs`.

## Feature map
Source of truth is `modules/billing/server/src/public/mod.rs` (not duplicated here). Main slices: `workspace` read, `invoice` create/update/finalize/void, `cost`/`admin_command`, `enroll`/`approve_target`/`enrollment_command`, `target_*`/`holding_target_http`, `forecast_read`/`forecast_http`, `evidence_scan`/`evidence_transfer`, `access_event`, `retry_job`, `native_lane_38`. Domain rules in `modules/billing/server/src/domain/`, ports/orchestration in `modules/billing/server/src/application/`, SQL/HTTP in `modules/billing/server/src/adapters/`.

## Public interfaces
Only `erpx_billing_server::public::*` (see `modules/billing/server/src/public/mod.rs`); representative entries `modules/billing/server/src/public/workspace.rs` (`billing_workspace`, `PgBillingWorkspace`), `modules/billing/server/src/public/invoice.rs` (`execute_invoice_command`), `modules/billing/server/src/public/cost.rs`. Callers: `platform/composition/src/billing.rs`, `platform/composition/src/billing_stripe.rs`, `platform/composition/src/graph_webhook.rs`.

## Dependencies
`modules/billing/server/Cargo.toml`: `erpx-platform-shared-server`, `erpx-platform-runtime-server`, `ring`, `serde`, `sqlx` only — no Stripe client crate; provider ports are injected by composition (`StripeCustomerPort` in `platform/composition/src/billing_stripe.rs`). Retained TS under `modules/billing/server/src/adapters/*.ts` and `modules/billing/ui/` (`billing-console.tsx`, `target-billing-panel.tsx`, `usage/usage-console.tsx`).

## Business invariants
Exact Holding is the account scope; a Company assignment never widens it (`modules/billing/server/src/domain/actor.rs`). Invoice create derives lines only from a closed, complete period's unissued costs plus the plan line; update touches drafts only; finalize/void write `issue`/`void` jobs, never call Stripe or move money (`modules/billing/server/src/domain/invoice.rs`). Line/total caps in that file; `infrastructure` plan Support must be zero (`modules/billing/server/src/plans/model.rs`).

## Transaction boundaries
Caller owns one serializable Control transaction; adapters never commit (`modules/billing/server/src/adapters/workspace.rs` fails closed without it). Invoice commands lock Holding + command key, replay receipts, CAS account version, and write invoice/costs/outbox/audit/receipt atomically in that unit (`modules/billing/server/src/application/invoice.rs`). Absence: provider issue/settlement and job execution are not in this transaction. Authorization: platform read `platform_admin`/`platform_auditor`, platform write `platform_admin`, or exact-Holding owner (`BillingActor::require_read/require_write`).

## Relevant tests
`tests/unit/billing/rust-billing-workspace.test.rs`, `tests/unit/billing/rust-billing-commands.test.rs`, `tests/unit/billing/rust-billing-invoice.test.rs`, `tests/unit/billing/rust-billing-http.test.rs`, `tests/integration/billing/rust-billing-postgres.test.rs`, `tests/integration/billing/rust-billing-invoice-postgres.test.rs`, module-local `modules/billing/server/tests/holding_target_http.rs` (registered in `modules/billing/server/Cargo.toml`).

## How to extend
Add the decision/validation in `modules/billing/server/src/domain/<slice>.rs` (no HTTP/SQL), orchestration + repository port in `modules/billing/server/src/application/<slice>.rs`, Postgres/HTTP in `modules/billing/server/src/adapters/`, re-export via `modules/billing/server/src/public/`, then wire in `platform/composition/src/billing.rs` and register a focused test in `modules/billing/server/Cargo.toml`.
