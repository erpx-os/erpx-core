# planning
## Purpose
Holding planning workspace: bounded scenario/resource reads, scenario calculate/cancel, independent recommendation review and manufacturing package-obligation snapshots.
## Business owner
Planning owner in `modules/planning/server/`; IAM authority, Holding transaction and Company/branch come from composition (`src/lib.rs`), Planning enforces read/write policy.
## Feature map
Workspace read `src/domain/planning.rs`, scenario commands `src/domain/scenario.rs` + `src/application/scenario.rs`, capacity/resources `src/domain/capacity.rs`, evidence `src/domain/evidence.rs`, obligations `src/domain/package_obligations.rs`.
## Public interfaces
Only `src/public/mod.rs` is external; entry `src/public/scenario.rs`, HTTP `src/public/planning_http.rs` / `planning_command_http.rs`, bounded read defined in `src/adapters/read_source.rs` (`BoundPlan`, `ReadScope`, `bind`), re-exported `src/public/mod.rs:10` (`src/public/read_source.rs` is only `BindField`, `src/public/mod.rs:11`); release via `ManufacturingRelease` port.
## Dependencies
Deps in `server/Cargo.toml`: `erpx-platform-shared-server`, `erpx-platform-runtime-server`, `sqlx`, `serde`; no Manufacturing/Finance table writes — release and source reads are composition ports.
## Business invariants
Bounded workspace (200 scenarios/resources, 5000 allocations in `src/domain/planning.rs`), CAS `expected_version` + replay/idempotency conflict (`src/application/scenario.rs`), `require_write` (`src/domain/planning.rs:82`) and independent review (`require_independent_review` in `src/domain/scenario.rs:695`: reviewer differs from calculator).
## Transaction boundaries
Application never opens a transaction; composition supplies the serializable Holding transaction, persisted results/receipts/audit/outbox commit atomically, manufacturing order creation stays behind the release port so Planning never writes Manufacturing rows (`src/lib.rs`).
## Relevant tests
`tests/unit/planning/rust-planning-scenario-commands.test.rs`, `rust-planning-capacity-resources.test.rs`, `rust-planning-workspace.test.rs`; Postgres `tests/integration/planning/rust-planning-command-postgres.test.rs` and `modules/planning/server/tests/plan_execute_postgres.test.rs`.
## How to extend
Add the slice beside its feature in `src/domain/`, orchestrate with replay/CAS in `src/application/`, bind SQL/HTTP in `src/adapters/`, expose in `src/public/`; keep queries non-mutating and cross-owner writes behind ports.
