# Manufacturing
## Purpose
Owns production specifications/BOMs, production orders, lots, planning views, posting setup/profiles and order events for a Holding Company.
## Business owner
`modules/manufacturing/server/` (`erpx-manufacturing-server`); UI in `modules/manufacturing/ui/src/`. Composition retains session, replay/commit and mounting.
## Feature map
- Specifications/BOM: `modules/manufacturing/server/src/application/bom.rs`, `.../application/specification.rs`, `.../domain/bom.rs`.
- Production order command: `.../application/production_order_command.rs`, `.../domain/production_order_command.rs` (reserve/report/fail-qc/rework/complete-operation; issue/pass-qc/cancel/scrap fail closed `NATIVE_MANUFACTURING_REQUIRED` on retained path).
- Planning: `.../public/planning.rs` re-exports `erpx-planning-server` workspace/scenario/recommendation; release in `.../public/planning_release.rs`.
- Lots, order events, posting setup/profiles, executive metric: `.../domain/lots.rs`, `.../application/order_events.rs`, `.../adapters/production_profiles_postgres.rs`, `.../executive_metric/mod.rs`.
- Production subtrees (initial-physical-stock + posting-setup): `.../domain/production_subtrees.rs` (selection/count/profile facts), `.../adapters/production_subtrees_http.rs` (`InitialStockBackend`/`initial_stock_router`, `PostingSubtreeBackend`/`posting_setup_subtree_router`), `.../adapters/production_subtrees_postgres.rs` (`PgPostingSubtreeBackend`, posting only), via `.../public/production_subtrees.rs`.
- UI: `modules/manufacturing/ui/src/components/production-console.tsx`, `posting-setup.tsx`, `draft-boundary.tsx`; public pages `modules/manufacturing/ui/src/public/native-manufacturing-bom.ts`.
## Public interfaces
Server surface is `modules/manufacturing/server/src/public/mod.rs` (`bom`, `specification`, `production_order_command`, `production_order_read`, `planning`, `native_command::{plan,read_statement,bind}`, `production_subtrees::{initial_stock_router,posting_setup_subtree_router}`, HTTP routers). Callers: `platform/composition/src/private_development_api.rs`, `platform/composition/src/native_lane_mounts.rs`, `platform/composition/src/manufacturing_posting_setup.rs`, `platform/composition/src/manufacturing_initial_stock.rs` (`InitialStockBackend` impl), `platform/composition/src/records.rs`.
## Dependencies
Cargo: commerce, commercial, identity-access, planning, platform-shared/runtime, serde, serde_json, sqlx (`modules/manufacturing/server/Cargo.toml`). Domain/application have no HTTP/SQL; adapters own Postgres/HTTP. Planning logic stays in planning owner.
## Business invariants
Actor gates in `.../domain/bom.rs`/`production_order_command.rs`: unexpired work context plus `manufacturing` module and `records.read`/`records.write`; review adds `records.review` (fail-qc extra gate). Version/conflict, transition, attachment-purpose and specification reviewability checks fail closed before presentation/commit. Production-subtree selection accepts only one each of `warehouseId`/`productId`/`countDate` (non-empty, ISO date) and missing subtree routes fail closed `NOT_FOUND` (`.../domain/production_subtrees.rs`).
## Transaction boundaries
Reads/writes run on caller's retained serializable Holding transaction; application layer never opens one (`.../application/specification.rs`, `.../application/bom.rs`). Order-command plan returns facts; replay, serializable commit, posting preparation and attachment binding stay composition ports, `journalId` null until composition prepares posting. Subtree session/scope, owner SQL and replay/commit stay behind the composition backend ports in `.../adapters/production_subtrees_http.rs` (initial backend in `platform/composition/src/manufacturing_initial_stock.rs`; posting Postgres backend in-crate). No atomicity claim inside the crate alone.
## Relevant tests
`modules/manufacturing/server/tests/record_reads.rs`, `modules/manufacturing/server/tests/rust-posting-setup-http.test.rs`, `modules/manufacturing/server/tests/rust-production-order-command-http.test.rs` (local); registered in Cargo.toml: `tests/unit/manufacturing/rust-manufacturing-bom.test.rs`, `rust-manufacturing-specification.test.rs`, `tests/integration/manufacturing/rust-manufacturing-bom-postgres.test.rs`, `rust-production-subtrees-postgres.test.rs`, `tests/unit/manufacturing/rust-production-subtrees-http.test.rs`. Full list points to Cargo.toml `[[test]]` entries.
## How to extend
Add feature/use-case beside sibling in `domain/`+`application/`, port in application, Postgres/HTTP in `adapters/`, export only via `public/mod.rs`, mount in composition, register test in `modules/manufacturing/server/Cargo.toml`; keep UI under `ui/src/components/` with public entries in `ui/src/public/`.
