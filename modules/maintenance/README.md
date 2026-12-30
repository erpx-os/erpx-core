# maintenance
## Purpose
Maintenance work orders and preventive plans for assets: schedule/start/block/resume/complete/cancel/issue-part transitions and recurrence, plus read/record-source projections. Entry: `modules/maintenance/server/src/public/mod.rs`.
## Business owner
`modules/maintenance/` (`erpx-maintenance-server`); no tracked `ui/` files yet (empty `modules/maintenance/ui/`).
## Feature map
Work policy/transitions `modules/maintenance/server/src/domain/work.rs`; preventive plan/recurrence `modules/maintenance/server/src/domain/preventive_plan.rs`, `modules/maintenance/server/src/domain/recurrence.rs`; commands `modules/maintenance/server/src/application/work_commands.rs`, `modules/maintenance/server/src/application/preventive_commands.rs`; Postgres/HTTP adapters `modules/maintenance/server/src/adapters/work_source.rs`, `modules/maintenance/server/src/adapters/http.rs`; native lanes `modules/maintenance/server/src/adapters/native_lane_36/` (also `native_org_nodes/`, `native_owner_options/`).
## Public interfaces
`modules/maintenance/server/src/public/mod.rs` re-exports `require_maintenance_transition`, `maintenance_state`, `MaintenanceTransition` and modules `http`, `preventive_plan`, `read`, `record_source`, `work_commands`, `plan_execute`, `actor`. Callers: `platform/composition/src/maintenance.rs`, `platform/composition/src/maintenance_transitions.rs`, `modules/work-projection/server/src/adapters/work_snapshot_read.rs`, `modules/operations/server/src/adapters/queue_source_visibility.rs`.
## Dependencies
Cargo deps in `modules/maintenance/server/Cargo.toml`: `erpx-assets-server`, `erpx-identity-access-server`, `erpx-workflow-server`, `erpx-inventory-server`, platform shared/runtime, `sqlx`. Domain has no HTTP/SQL/Axum dependency.
## Business invariants
Owner-or-reviewer refusal precedes state refusal (`MAINTENANCE_OWNER_REQUIRED`, then `MAINTENANCE_STATE_CHANGED`) in `require_maintenance_transition`; per-transition allowed states (`open/scheduled/in_progress/blocked`); epoch-0 downtime start yields no completion downtime; preventive plans require eligible assigned owner. Plain facts are not current authorization or an inventory write capability.
## Transaction boundaries
Domain/application own no transaction: callers supplying `authorize_write`/`actor` ports own it (`modules/maintenance/server/src/application/work_commands.rs`). Postgres work source requires an existing caller transaction, re-checks transaction identity/isolation, asset and owner/reviewer currency, and expected version inside it (`modules/maintenance/server/src/adapters/work_source.rs`); adapter derives `can_review` from `records.review` and requires `records.write`.
## Relevant tests
`tests/unit/maintenance/rust-work-policy.test.rs`, `tests/unit/maintenance/rust-work-commands.test.rs`, `tests/unit/maintenance/rust-preventive-recurrence.test.rs`, `tests/integration/maintenance/rust-maintenance-read-postgres.test.rs`, `tests/integration/maintenance/rust-preventive-plan-command-postgres.test.rs` (registered in `modules/maintenance/server/Cargo.toml`).
## How to extend
Add the use case beside its feature in `modules/maintenance/server/src/domain/` + `application/`, implement ports in `adapters/`, re-export minimally from `public/`, and wire only via Composition; keep authorization and transaction ownership explicit, never in domain facts alone.
