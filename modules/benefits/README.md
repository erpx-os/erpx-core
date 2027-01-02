# Benefits
## Purpose
Owns Company-scoped benefit plans, enrollment windows, dependents, elections and the released payroll-input handoff in `modules/benefits/server/`, with the retained React console in `modules/benefits/ui/src/components/benefits-console.tsx`.
## Business owner
Benefits owner, crates `erpx-benefits-server` and `@erpx/benefits-ui`; entry `modules/benefits/server/src/lib.rs` states Records/Files and Learning are owner ports that fail closed when absent.
## Feature map
Workspace read (plans, windows, own dependents, reviewer/self elections, election detail with events and payroll input) in `modules/benefits/server/src/workspace/domain.rs`; create/transition commands in `modules/benefits/server/src/command/domain.rs` (`BenefitAction`, `transition_state`); election work queue in `modules/benefits/server/src/benefit_work/domain.rs`; released payroll-source facts in `modules/benefits/server/src/payroll_source/domain.rs`.
## Public interfaces
`modules/benefits/server/src/public/mod.rs`: `workspace_http`/`command_http` routers, `command`, `workspace`, `benefit_work`, `payroll_source`, `benefits_plan_execute`, `native_lane_32`, `native_settlement_events`; UI `BenefitsConsole` and `BenefitEditor` (`modules/benefits/ui/src/components/benefit-editor.tsx`).
## Dependencies
`erpx-platform-shared-server`, `erpx-platform-runtime-server`, `sqlx`, `serde`, `base64`; ports for People worker/name, package entitlement, Files evidence and Learning eligibility supplied by composition (`platform/composition/src/benefits.rs`); missing evidence/learning ports return unavailable errors, never fabricated bindings.
## Business invariants
Company scope only (branch/department do not scope workspace elections); `records.read`+`benefits` module to read, `records.write` to write, `benefits.review` to review, `benefits.documents.manage` for documents; money parsed to integer minor units; elections require a published plan, open window and verified dependents, submit only by owner; exact transition matrix (e.g. plan draft→published, election elected→submitted→acknowledged→released), independent review, optimistic `expectedVersion`, exact idempotency replay.
## Transaction boundaries
One serializable Holding transaction supplied by composition/adapter; application order is actor policy, replay, entitlement, worker/source facts, version, independent review, persisted readback and payroll handoff row (`modules/benefits/server/src/command/application.rs`); mounted Files/Learning ports lend the same connection, unmounted they fail closed; workspace/work reads write nothing.
## Relevant tests
`tests/unit/benefits/rust-benefits-workspace.test.rs`, `tests/unit/benefits/rust-benefits-command.test.rs`; `tests/integration/benefits/rust-benefits-workspace-http.test.rs`, `rust-benefits-command-http.test.rs`, `rust-benefits-workspace-postgres.test.rs`, `rust-benefits-command-postgres.test.rs`; `modules/benefits/server/tests/benefits-plan-execute-postgres.test.rs`; inline money/transition tests in `command/domain.rs`.
## How to extend
Add the rule in the feature's `domain.rs`, orchestration in its `application.rs` behind a consumer port, SQL/HTTP in its `postgres.rs`/`http.rs`, re-export via the feature's `public.rs` and `public/mod.rs`, mirror the action in `modules/benefits/ui/src/lib/command.ts`/`presentation.ts`, wire only in composition, and add a focused test under `tests/unit/benefits/` or `tests/integration/benefits/`.
