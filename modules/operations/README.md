# operations
## Purpose
Staff work, routines, field exceptions, operations queue, handover acknowledgement, guided intake, and staff settings for a selected company workspace.
## Business owner
Operations (`erpx-operations-server` in `modules/operations/server/Cargo.toml`). Request DTOs are validated facts, never authority; composition supplies current Account/IAM scope and Records/People facts (see headers in `modules/operations/server/src/domain/operations_commands.rs`, `modules/operations/server/src/domain/routine_commands.rs`).
## Feature map
- Exceptions/commands: `modules/operations/server/src/domain/field_exceptions.rs`, `modules/operations/server/src/domain/operations_commands.rs`; queue read: `modules/operations/server/src/application/queue_read.rs`.
- Staff tasks: `modules/operations/server/src/domain/staff_tasks.rs`; routines/templates/schedules/occurrences: `modules/operations/server/src/domain/routine_commands.rs`, `modules/operations/server/src/domain/routine_occurrences.rs`.
- Handover ack/view/write and guided intake: `modules/operations/server/src/application/native_r3_handover_ack_write.rs`, `modules/operations/server/src/application/guided_intake.rs`; UI: `modules/operations/ui/src/components/operations-console.tsx`, `modules/operations/ui/src/components/routine-editor.tsx`.
## Public interfaces
Rust: `modules/operations/server/src/public/mod.rs` re-exports slices; HTTP ingress `operations_router` via `modules/operations/server/src/public/operations_http.rs`. UI: `modules/operations/ui/src/public/native-operations.ts`, `modules/operations/ui/src/public/native-routines-read.ts`. Callers are in `platform/composition/src/` (e.g. `platform/composition/src/field_operations_command.rs`, `platform/composition/src/staff_settings.rs`).
## Dependencies
`erpx-platform-shared-server`, `erpx-platform-runtime-server`, `erpx-identity-access-server`, `erpx-people-payroll-server`, `erpx-collaboration-server`, `erpx-field-service-server`, `erpx-records-server`, plus commerce/assets/maintenance/pms/pos/support/agent per `modules/operations/server/Cargo.toml`. Many retained `*.ts` adapters remain under `modules/operations/server/src/adapters/` as legacy spec, not completed migration.
## Business invariants
`CommandActor::require_write/require_review` needs module `operations`, unexpired context, and `records.write`/`records.review` (`modules/operations/server/src/domain/operations_commands.rs`). Exception lifecycle actions are closed in `field_exceptions.rs`; hidden sources collapse to 403/404 in queue read. Routine templates are creator/company-owner editable and must be published before scheduling; staff-task/list caps are bounded in `staff_tasks.rs`.
## Transaction boundaries
Commands: repository owns one serializable transaction writing receipt, audit/outbox, and owner rows atomically; a command key never commits twice (`modules/operations/server/src/application/operations_commands.rs`). Queue read lends the caller's serializable connection to `OperationsSourceVisibility` per call and opens none itself. Plan execution refuses lock SQL outside a caller transaction (`modules/operations/server/src/adapters/operations_plan_execute.rs`).
## Relevant tests
`tests/unit/operations/rust-operations-commands.test.rs`, `tests/unit/operations/rust-routine-commands.test.rs`, `tests/unit/operations/rust-staff-work.test.rs`, `tests/integration/operations/rust-operations-http.test.rs`, `tests/integration/operations/rust-operations-queue-read-postgres.test.rs`, `tests/integration/operations/rust-routine-run-postgres.test.rs` (registered in `modules/operations/server/Cargo.toml`).
## How to extend
Add one slice: pure rules in `modules/operations/server/src/domain/<feature>.rs`, port+orchestration in `modules/operations/server/src/application/<feature>.rs`, Pg/HTTP in `modules/operations/server/src/adapters/<feature>.rs`, then re-export from `modules/operations/server/src/public/mod.rs` and register tests in `modules/operations/server/Cargo.toml`. Keep cross-owner facts behind application ports; never mint actor/scope in domain.
