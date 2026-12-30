# Projects
## Purpose
Project detail/WBS, graph, save, members, handoffs, task creation, actuals and attachment policy; Finance remains posting owner for actuals (`modules/projects/server/src/lib.rs`).
## Business owner
Projects bounded context, `modules/projects/server/`; callers/bindings in `platform/composition/src/projects.rs`, `platform/composition/src/project_read.rs`.
## Feature map
Read: `modules/projects/server/src/application/project_read.rs`, `project_wbs.rs`, `project_graph.rs`. Commands: `project_save.rs`, `project_commands.rs` (milestones), `project_handoffs.rs`, `project_actuals.rs`, `project_task_creation.rs`, `project_members.rs`.
## Public interfaces
`modules/projects/server/src/public/mod.rs` re-exports each slice plus `*_http`, `project_catchall_http`, `project_plan_execute`, `native_lane_27`; retained TS contracts sit beside Rust in `public/*.ts`.
## Dependencies
`erpx-commercial-server`, `erpx-people-payroll-server`, `erpx-platform-shared-server`, `erpx-platform-runtime-server`, `sqlx`, `serde` (`modules/projects/server/Cargo.toml`); dev-only `erpx-files-server`.
## Business invariants
Writes require `records.write` + `projects` module + active staff + unexpired assignment (`domain/project_commands.rs:ProjectCommandActor`); new work vs settle-existing gated by Commercial facts; milestone deps acyclic, ≤50, exact version; save needs active members, title 2–200.
## Transaction boundaries
Adapters require caller's serializable Holding transaction and re-lock/revalidate (`adapters/project_save.rs`, `adapters/project_commands.rs`); milestone/event/version/receipt/audit/outbox write as one unit. `project_plan_execute` lock SQL rejects no-transaction. Reads change no state.
## Relevant tests
`tests/unit/projects/rust-project-{wbs,graph,commands,save,handoffs,members,actuals,attachment,task-creation}.test.rs`; HTTP variants `rust-project-*-http.test.rs`; Postgres `tests/integration/projects/rust-project-*-postgres.test.rs`.
## How to extend
Add slice near feature: `domain/` rules, `application/` actor+repo port, `adapters/` SQL/HTTP, export in `public/mod.rs`, register `[[test]]` in `Cargo.toml`; keep backend/UI name, wire caller in composition.
