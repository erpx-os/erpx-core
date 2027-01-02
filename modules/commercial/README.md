# Commercial

## Purpose
Owns product packages, company grants, purchases, subscriptions, capability admission, and usage for ERPX; no Dioxus UI crate exists (legacy TS only in `modules/commercial/ui/`).

## Business owner
Commercial owner; crate `erpx-commercial-server` (`modules/commercial/server/Cargo.toml`).

## Feature map
Feature-first slices live under `modules/commercial/server/src/` as `capability/`, `packages/` (catalogue, grants, package obligations), `purchases/`, `subscriptions/`, `usage/`, `plugins/`, `platform_overview/`, `owner_read/`, `owner_write/`, `native_read/`, `native_lane_37/`, and `wave2/`; legacy `domain/`/`application/`/`adapters/`/`public/` files are retained orphans pending retirement. Use those directory listings as the map, not a duplicated inventory.

## Public interfaces
Only `erpx_commercial_server::public::*` in `modules/commercial/server/src/lib.rs` is public (e.g. `purchases`, `capability_decision`, `subscriptions`, `portal_purchase`, `owner_read`/`owner_write`, `usage_report`, `package_obligations`); representative callers are Composition files such as `platform/composition/src/finance_configuration_command.rs`, `platform/composition/src/field_service_package_settlement.rs`, and `platform/composition/src/crm_attachment_policy.rs`.

## Dependencies
`erpx-platform-shared-server`, `erpx-platform-runtime-server`, `sqlx`, `serde`/`serde_json`, ICU collator, `sha2`/`ring`/`reqwest` (plugin catalogue); optional `ts-rs`/`utoipa` behind `contracts`. No HTTP framework dependency in domain/application.

## Business invariants
Only the checked-in catalogue builds `CommercialCatalogue` (`deny_unknown_fields`, schema `erpx-commercial-packages/v1`, unique `(id, version)`, known product, kind `base`/`addon`); purchase requests are bounded (1–256 capabilities, ≤128 chars each) in `validate_purchase_request`; admission witnesses are transaction-bound and confer no authority outside their transaction.

## Transaction boundaries
Adapters never open a transaction: `modules/commercial/server/src/purchases/adapters_postgres_purchases.rs` requires caller-owned serializable transactions (`is_in_transaction`, `COMMERCIAL_SERIALIZABLE_REQUIRED`) and the `ROW EXCLUSIVE` fence via `lock_commercial_authority_sources`; Composition owns commit/rollback.

## Relevant tests
Registered `[[test]]` entries in `modules/commercial/server/Cargo.toml` are authoritative; representatives: `tests/unit/commercial/rust-company-packages.test.rs`, `tests/unit/commercial/rust-purchase-command-boundary.test.rs`, `tests/integration/commercial/rust-purchase-postgres.test.rs`, `tests/integration/commercial/rust-subscriptions-postgres.test.rs`.

## How to extend
Add the use case as domain rule + application port + Postgres adapter in this owner, export it from the `public` facade in `lib.rs`, wire it only in `platform/composition/`, and register its test in `Cargo.toml`; queries must not mutate grant state.
