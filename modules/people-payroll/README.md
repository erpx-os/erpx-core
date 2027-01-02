# people-payroll
## Purpose
Holding-scoped people, leave, overtime, roster, expense and payroll runs: directory/lifecycle, time-off, claims and deterministic pay calculation with posting.
## Business owner
People & Payroll owner in `modules/people-payroll/server/`; composition in `platform/composition/` binds ports and mounts routes, never owns pay rules.
## Feature map
Directory/lifecycle `src/domain/people-lifecycle.ts`, leave `src/domain/leave.rs`, expense `src/domain/expense.rs`, payroll run `src/domain/payroll_run.rs`, summary/accounting and workforce/roster; adapters under `src/adapters/native_r3_*`.
## Public interfaces
Only `src/public/mod.rs` is external; entry `src/public/payroll_run.rs` (`PgPayrollCommand`, `require_payroll_run_access_on`) and HTTP `src/public/payroll_run_http.rs`, commands `people.payroll.create/calculate/approve/post` in `src/domain/payroll_run.rs`.
## Dependencies
Deps in `server/Cargo.toml`: `erpx-platform-shared-server`, `erpx-platform-runtime-server`, `erpx-commercial-server`, `erpx-benefits-server`, `erpx-records-server`, `erpx-workflow-server`, `sqlx`; dev adds identity-access/organization/collaboration.
## Business invariants
Separate prepare/approve/post duties, company scope + currency check on every actor gate (`require_prepare/approve/post/read` in `src/domain/payroll_run.rs`), calculation-ready and statutory-basis checks; leave/expense never read other owners' tables directly.
## Transaction boundaries
Payroll domain never reads foreign tables; adapter receives one serializable Holding transaction and Finance journal persists via composition port in the same unit (`src/application/payroll_run.rs` for create/cancel/approve/post, `src/application/payroll_calculate.rs` for calculate); no remote call inside the transaction. Absence is explicit: unbound ports fail loud.
## Relevant tests
`tests/unit/people_payroll/rust-payroll-run-command.test.rs`, `rust-payroll-accounting.test.rs`, `rust-leave.test.rs`, `rust-expense.test.rs`; Postgres `tests/integration/people_payroll/rust-payroll-run-postgres.test.rs`, `rust-people-lifecycle-drain-postgres.test.rs` (registered in `server/Cargo.toml`).
## How to extend
Add the use case beside its feature in `src/domain/`, orchestrate in `src/application/`, persist in `src/adapters/`, expose in `src/public/`; keep authorization on the command, queries read-only, and register tests in `server/Cargo.toml`.
