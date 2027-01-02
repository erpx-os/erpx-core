# Learning
## Purpose
Courses, eligible-worker assignments, learner start/completion evidence, reviewer waiver/cancellation, certificates and eligibility handoff (`modules/learning/server/src/lib.rs`).
## Business owner
Owner crate `erpx-learning-server` in `modules/learning/server/` (domain/application/adapters/public); no owner UI — Dioxus UI is `products/learn/ui-dioxus/`.
## Feature map
`courses`: `create_course`/`change_course`; `assignments`: `create_assignment`/`change_assignment`; `certificates`: `revoke_certificate`; scoped reads: `learning_workspace`/`learning_assignment_queue`/`learning_course`/`learning_detail` — all in `modules/learning/server/src/application/learning.rs`, rules/plans in `modules/learning/server/src/domain/learning.rs`.
Eligibility handoff and Benefits consumption: `modules/learning/server/src/application/eligibility_facts.rs` (`learning_eligibility_facts`, `consume_benefit` prepare/validate/finalize).
## Public interfaces
`pub mod public` (`modules/learning/server/src/public/`) re-exports mirrors of application/domain/adapters. Callers: `platform/composition/src/learning.rs`, `PgLearning` in `platform/composition/src/work_probe.rs`, router in `platform/composition/src/private_development_api.rs`, planned SQL in `platform/composition/src/executive_reads.rs`.
## Dependencies
Cargo: `erpx-platform-shared-server`, `erpx-platform-runtime-server`, `erpx-benefits-server`, `erpx-commercial-server`. Runtime facts via ports only: People/IAM current facts, Commercial purchase-controls probe, Files/Records evidence (`LearningEvidencePort`).
## Business invariants
Only eligible workers (`learner_ineligible`); reviewer actions need review authority; certificate/expiry dates validated; every command carries `CommandKey`+request hash — replay mismatch is `idempotency_conflict`; optimistic version/state rechecked (`state_changed`, `source_changed`); purchase admission gates before replay/row work/commit.
## Transaction boundaries
Application never opens a transaction. Adapter `modules/learning/server/src/adapters/learning.rs` requires caller serializable Holding tx (`is_in_transaction` + `SHOW transaction_isolation`), `pg_advisory_xact_lock`, `FOR UPDATE` rows; commit/readback stay on that unit — caller owns commit.
## Relevant tests
`tests/unit/learning/rust-learning.test.rs`, `tests/unit/learning/rust-learning-http.test.rs` (registered in `modules/learning/server/Cargo.toml`); `modules/learning/server/tests/learning-route-compat.test.rs`; Postgres: `tests/integration/learning/rust-learning-postgres.test.rs`, `modules/learning/server/tests/learning-plan-postgres.test.rs`.
Authorization: `LearningActor::require_read/write/review` in `modules/learning/server/src/domain/learning.rs` — unexpired context, `learning` module, `records.read|write|review`, company/branch/department `in_scope`.
## How to extend
Add domain validate/plan in `modules/learning/server/src/domain/learning.rs`, an application use case (auth + purchase probe before port calls) in `modules/learning/server/src/application/learning.rs`, a commit method on the adapter port in the same serializable tx, export via `modules/learning/server/src/public/`, wire in composition, and add a unit test beside `tests/unit/learning/`. Never write another owner's rows.
