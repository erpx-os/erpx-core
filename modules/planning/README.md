# planning
## Purpose
Holding planning workspace: bounded scenario/resource reads, scenario calculate/cancel, independent recommendation review, production resource/calendar commands, evidence SEARCH, executive-metric reads and manufacturing package-obligation snapshots.
## Business owner
Planning owner in `modules/planning/server/`; IAM authority, Holding transaction and Company/branch come from composition (`src/lib.rs`), Planning enforces read/write policy.
## Feature map
Workspace read `src/domain/planning.rs`, scenario commands `src/domain/scenario.rs` + `src/application/scenario.rs`, capacity `src/domain/capacity.rs`, resource/calendar `src/domain/resources.rs` + `src/application/resources.rs`, evidence `src/domain/evidence.rs`, obligations `src/domain/package_obligations.rs`, read registry `src/public/read_source.rs` (bind in `src/adapters/read_source.rs`), executive lane `src/adapters/native_lane_36/`.
## Public interfaces
Only `src/public/mod.rs` is external (`src/lib.rs` exposes just `pub mod public`); scenario commands `src/public/scenario.rs`, workspace read `src/public/planning.rs`, resource commands `src/public/resources.rs`, evidence `src/public/evidence.rs`, obligations `src/public/package_obligations.rs`, HTTP `src/public/planning_http.rs` / `src/public/planning_command_http.rs` (routers in `src/adapters/planning_http.rs` / `src/adapters/planning_command_http.rs`), read-tail `src/public/planning_read_tail_sources.rs`, executive `src/public/native_lane_36.rs`; bounded read defined in `src/adapters/read_source.rs` (`BoundPlan`, `ReadScope`, `bind`), re-exported `src/public/mod.rs:10`, while `src/public/read_source.rs` is the closed 47-kind registry (16 caller-unit + 30 tail + 1 write) whose `BindField` type alone is re-exported at `src/public/mod.rs:11`; release via `PlanningReleasePort` (`src/adapters/manufacturing_release.rs`, re-exported in `src/public/scenario.rs`).
## Dependencies
Deps in `server/Cargo.toml`: `base64`, `erpx-platform-shared-server`, `erpx-platform-runtime-server`, `serde`, `serde_json`, `sha2`, `sqlx`; no Manufacturing/Finance table writes — release and source reads are composition ports.
## Business invariants
Bounded workspace (200 scenarios/resources, 5000 allocations in `src/domain/planning.rs`), CAS `expected_version` + replay/idempotency conflict (`src/application/scenario.rs`), `require_write` (`src/domain/planning.rs:82`) and independent review (`require_independent_review` in `src/domain/scenario.rs:695`: reviewer differs from calculator).
## Transaction boundaries
Application never opens a transaction; composition supplies the serializable Holding transaction, persisted results/receipts/audit/outbox commit atomically, manufacturing order creation stays behind the release port so Planning never writes Manufacturing rows (`src/lib.rs`).
## Relevant tests
Registered in `modules/planning/server/Cargo.toml` (`[[test]]`): unit `tests/unit/planning/rust-planning-{scenario-commands,capacity-resources,command-http,workspace,workspace-http,evidence}.test.rs`; Postgres `tests/integration/planning/rust-planning-{command,workspace,evidence,read-source-parity}-postgres.test.rs`; owner `modules/planning/server/tests/{package_obligations,package_obligations_postgres,plan_execute_postgres}.test.rs`.
## How to extend
Add the slice beside its feature in `src/domain/`, orchestrate with replay/CAS in `src/application/`, bind SQL/HTTP in `src/adapters/`, expose in `src/public/`; keep queries non-mutating and cross-owner writes behind ports.
