# Brand

## Purpose
Versioned Company brand identity (draft → independent publish/rollback, category locks) plus Branding profiles/media, document/workspace presentation, and the Company storefront projection (`modules/brand/server/src/lib.rs`).

## Business owner
`modules/brand/` (`server/` Rust + retained TS, `ui/src/components/brand-administration.tsx`, `brand-identity-console.tsx`, `workspace-brand.tsx`); caller wiring in `platform/composition/src/branding.rs` and `platform/composition/src/front_catchall.rs`.

## Feature map
Source of truth is `modules/brand/server/src/public/mod.rs` (not duplicated here). Main slices: identity draft/publish/cancel/rollback and category locks (`modules/brand/server/src/identity/`: `postgres.rs`, `use_cases.rs`, `read_postgres.rs`, `read_use_cases.rs`), Branding profiles/media/storefront (`modules/brand/server/src/branding/`: `postgres.rs`, `use_cases.rs`, `http.rs`), attachment scope/witness (`branding/attachment_scope_head.rs`, `branding/attachment_witness.rs`), `workspace_choices` (public `native_lane_39`), `management_guards` (public `native_lane_40`), `metrics` (public `native_brand_metric`). Pure rules live in each feature's `domain.rs`; shared read planning is `modules/brand/server/src/read_sql.rs`.

## Public interfaces
Only `erpx_brand_server::public::*` (`modules/brand/server/src/public/mod.rs`): `identity` (`save_brand_identity_draft`, `publish_brand_identity`, `read_active_brand_identity`), `branding` (`PgBranding`, `update_brand_profile`, `update_storefront`, `resolve_document_brand`), `branding_http`, `brand_identity_http`, `attachment_scope_head`, `native_lane_39/40`, `native_brand_metric`. Callers: `platform/composition/src/branding.rs`, `platform/composition/src/front_catchall.rs`, `platform/composition/src/brand_attachment_content.rs`, `platform/composition/src/people_explorer_bindings.rs`.

## Dependencies
`modules/brand/server/Cargo.toml`: `erpx-platform-shared-server`, `erpx-platform-runtime-server`, `erpx-workflow-server` (command contract), `sqlx`, `serde`. Retained TS consumers remain under `modules/brand/server/src/**/*.ts` and `modules/brand/ui/src/adapters/server/*.ts`; route census at `modules/brand/server/docs/BRAND_ROUTE_CENSUS.md`.

## Business invariants
Strict identity parse: unknown keys rejected, strings trimmed, `shortName` ≤40, `tagline` ≤160, accent is six-digit hex normalised to lower case (`modules/brand/server/src/identity/domain.rs`). A locked category accepts only its approved snapshot and an unreadable snapshot fails closed (`modules/brand/server/src/identity/policy.rs`); the publisher must differ from both draft creator and last updater (four-eyes rule, same file).

## Transaction boundaries
Caller owns the serializable Holding/Company transaction; every `PgBrandIdentity` method runs on it and keeps guard, receipt, audit, and outbox in that unit (`modules/brand/server/src/identity/postgres.rs`); the application layer never opens a transaction. `read_active_brand_identity` carries no authority — consuming callers retain their own scope checks. Authorization is re-read on-transaction in `authorize()`: `records.read` (read) or `organization.manage` (write) plus the `brand` module and a current assignment; category locks additionally require `company.owner`.

## Relevant tests
`tests/unit/brand/rust-brand-identity-policy.test.rs` (locks/four-eyes, also inline in `modules/brand/server/src/identity/policy.rs`), `tests/integration/brand/rust-brand-identity-postgres.test.rs`, `tests/integration/brand/rust-branding-postgres.test.rs`, `tests/integration/brand/rust-branding-http.test.rs`, module-local `modules/brand/server/tests/brand-identity-http.test.rs` and `modules/brand/server/tests/branding-http.test.rs` (registered in `modules/brand/server/Cargo.toml`).

## How to extend
Put the pure decision in the feature's `domain.rs` (no I/O, no Workflow dep), orchestration/ports in the feature's `use_cases.rs`, SQL/HTTP in the matching feature file, re-export via `modules/brand/server/src/public/`, then wire in `platform/composition/src/branding.rs` and register a focused test in `modules/brand/server/Cargo.toml`.
