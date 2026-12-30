# workflow

## Purpose
Approvals and flow routing for every owner document: resolve which flow and approvers apply, open approval tasks, record decisions/reroutes, run graph flows (branch, join, loop, subflow, timer), surface routing attention, and project jobs. Entry `modules/workflow/server/src/lib.rs` exposes only `pub mod public` (plus a `cfg(test)` Postgres fixture).
## Business owner
`modules/workflow/` (`erpx-workflow-server`) owns flow definitions, approval tasks, routing decisions, and command receipts. The document being approved stays in its owner module; workflow records the decision about it, never edits it.
## Feature map
- Resolution: `domain/flow_resolution.rs` (`flow_role_allowed`, `flow_can_act`, `assemble`) and `domain/default_workflow.rs` decide the eligible team/primary approver for a document kind.
- Approvals: `domain/staff_approvals.rs` (queue payloads), `approval_oversight.rs`, `task_decision.rs`, `task_cancel.rs`, `task_reroute.rs`, `task_revise.rs`, `staff_override.rs`; public guards `approval_open_guards`, `approval_decision_guards`, `approval_planning`.
- Graph engine: `domain/graph_*.rs` (branch, join, loop, subflow, approval, condition, checkpoint; no `domain/graph_timer.rs` exists — timer is `adapters/graph_timer_postgres.rs` + `public/graph_timer`) with Postgres runners `graph_run_postgres.rs`, `graph_branch_postgres.rs`, `graph_join_postgres.rs`, `graph_loop_postgres.rs`, `graph_subflow_postgres.rs`, `graph_timer_postgres.rs`, `graph_migration_postgres.rs`.
- Routing attention/inbox: `routing_attention` (domain/application/public) reports instances blocked on routing repair or missing eligible approvers.
- Jobs/commands: `job_projector` projects flow jobs; `domain/command_json.rs` and `source_ordered_json.rs` keep command payloads byte-stable, `native_command`/`commands` record receipts in the command ledger.
## Public interfaces
- Key exports in `public/mod.rs`: `action_eligibility`, `approval_open_guards`, `approval_decision_guards`, `approval_oversight` (+`_http`), `approval_planning`, `command_guards`, `commands`, `default_workflow`, `flow_assign`, `flow_http`, `flow_resolution`, `flow_work`, `graph` and `graph_*`, `job_projector`, `native_command`, `routing_attention`, `staff_approvals`, `task_decision`, `task_reroute`.
- Retained callers: `platform/composition/src/graph_monitor.rs`, `inventory_transfer_commands.rs`, `inventory_transit_commands.rs`, `agent_ai_transport.rs`; `platform/shared/server/src/application/ports.rs` binds workflow ports.
## Dependencies
- Crate `erpx-workflow-server` (`autotests = false`): platform shared/runtime, `serde`, `serde_json`, `sqlx`, `sha2`, `hex`, `ryu-js`, `uuid`; dev-dependency `tokio`. Verification roots: leading `licenses`, `fixtures/workflow/rust-commands`, with oracle generator `scripts/testing/fixtures/generate-workflow-rust-oracle.ts`.
## Business invariants
- Eligibility before action: `flow_can_act`/`flow_role_allowed` gate every step; blockers are explicit — `BLOCKER_REPAIR`, `BLOCKER_NO_ELIGIBLE`, `BLOCKER_SELECT_PRIMARY`, `BLOCKER_INELIGIBLE_PRIMARY` (`domain/flow_resolution.rs` via `step_blocker`/`flow_blocker`).
- Purchase documents carry a `purchase_guard` by flow kind (`domain/flow_resolution.rs:300`; `purchase_guard` is not in `domain/default_workflow.rs`); payroll history access is denied via `PurchasedAccess` (`domain/flow_resolution.rs:220`) / `payroll_history_denied` (:817), also not `default_workflow.rs`.
- Reroute preserves state: `plan_staff_reroute` rewrites the department policy snapshot but keeps record state (`reroute_record_state`); cancel/revise are separate planned transitions, not edits.
- Queue payloads are field-whitelisted: `STAFF_APPROVAL_QUEUE_FIELDS` / `OVERSIGHT_APPROVAL_QUEUE_FIELDS` (`domain/staff_approvals.rs`) — no arbitrary record fields leak into queue reads.
- Command JSON preserves source key order (`source_ordered_json.rs`); receipt ids/hashes derive from that stable form, so reordered keys are a different command.
## Transaction boundaries
- Caller owns the Holding transaction and Control lease: `adapters/postgres_commands.rs` requires `is_in_transaction` and serializable isolation, and `graph_run_postgres.rs` `require_transaction` guards run/advance/commit paths. Workflow writes commit atomically with the owner document's change in the same caller transaction; errors propagate for caller rollback.
## Relevant tests
- Unit: `tests/unit/workflow/rust-command-json.test.rs`, `rust-source-ordered-json.test.rs`, `rust-approval-oversight.test.rs`, `rust-approval-oversight-http.test.rs`, `rust-job-projector.test.rs`, `rust-staff-reroute.test.rs`, `rust-stock-count-flow.test.rs`.
- Integration: `tests/integration/workflow/rust-command-ledger-postgres.test.rs`, `rust-default-workflow-postgres.test.rs`, `rust-graph-branch-postgres.test.rs`, `rust-graph-join-postgres.test.rs`, `rust-graph-loop-postgres.test.rs`, `rust-graph-subflow-postgres.test.rs`, `rust-graph-approval-postgres.test.rs`, `rust-task-decision-postgres.test.rs`, `rust-task-reroute-postgres.test.rs`, `rust-rfq-command-receipt-postgres.test.rs`; module test `server/tests/flow_assign_postgres.test.rs`.
## How to extend
- New flow/approval kind: pure domain plan + blocker in `domain/`, guards and minimal `public/` export, Postgres adapter that requires the caller's transaction, composition wiring, and unit + Postgres tests beside the existing graph/task tests. Reuse `graph_*` primitives and `command_json`; never edit the owner document from workflow.
