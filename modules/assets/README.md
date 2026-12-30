# Assets
## Purpose
Owns the physical asset register lifecycle and its maintenance/retirement effects in `modules/assets/server/`; no Dioxus or `modules/assets/ui/` exists at this base.
## Business owner
Assets owner, crate `erpx-assets-server` (`modules/assets/server/Cargo.toml`); entry `modules/assets/server/src/lib.rs` exposes only `public`.
## Feature map
Register/create, place/custody, condition, retire-request/retire-approve and link-finance in `modules/assets/server/src/domain/asset.rs` (`asset_after`, `AssetAction`); maintenance start/complete/cancel in `modules/assets/server/src/domain/maintenance.rs`; six executive metrics in `modules/assets/server/src/domain/asset_metric.rs`; reads/workspace in `modules/assets/server/src/application/asset.rs`.
## Public interfaces
`modules/assets/server/src/public/mod.rs` re-exports: `asset_http::asset_router`, `asset_register` create/change, `maintenance`, `native_read::{bind,ReadScope}`, `financial_assets_authority/http`, `asset_metric`, `plan_execute`, field-service reference/workspace.
## Dependencies
`erpx-platform-shared-server`, `erpx-platform-runtime-server`, `axum`, `sqlx`, `serde`; composition caller `platform/composition/src/assets_read.rs`, `asset_command_wire.rs`, `maintenance_transitions.rs`; Finance/Money, IAM and purchase are supplied ports, never minted here.
## Business invariants
Lifecycle `registered|in_service|maintenance|retirement_pending|retired`; place only from registered/in-service and never when `unsafe`; condition blocked when retired; finance link immutable once set; retire-approve requires pending state, a different reviewer (`require_independent_retirement_review`) and posted Finance disposal when `cost_minor>0`; cost in minor units with validated currency/reason/date; expected-version is a late guard after authorization/source checks.
## Transaction boundaries
Application order is current permission, exact replay, current source, action policy, then version; the repository owns the supplied serializable Holding transaction (checked in `modules/assets/server/src/adapters/asset_register.rs`) — domain/application alone commit nothing and grant no purchase/IAM authority.
## Relevant tests
`tests/unit/assets/rust-asset-register.test.rs`, `tests/unit/assets/rust-maintenance-effects.test.rs`, `tests/unit/assets/rust-financial-assets-read.test.rs`; `tests/integration/assets/rust-asset-register-postgres.test.rs`, `rust-asset-http-postgres.test.rs`, `rust-maintenance-source.test.rs`, `rust-native-read-parity-postgres.test.rs`; inline tests in `modules/assets/server/src/application/asset.rs`.
## How to extend
Add the rule in `domain/`, orchestration in `application/` behind a consumer port, SQL/HTTP in `adapters/`, re-export via `public/`, wire only in composition, and add a focused test under `tests/unit/assets/` or `tests/integration/assets/` named after the workflow.
