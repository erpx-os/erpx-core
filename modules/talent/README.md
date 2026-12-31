# talent
## Purpose
Recruitment owner: requisition lifecycle, candidate consent/privacy, application/proposal, offer and hire handoff, executive evidence, work-queue read. Entry: `modules/talent/server/src/lib.rs`; legacy TS adapters/UI retained alongside Rust.
## Business owner
Talent (People hiring). Domain rules in `modules/talent/server/src/domain/`; orchestration in `modules/talent/server/src/application/`; SQL/HTTP in `modules/talent/server/src/adapters/`.
## Feature map
- Requisition draft/approve/reject/open/close/cancel + workspace/detail: `domain/requisition.rs`, `application/requisition.rs`, `adapters/requisition.rs`.
- Candidate privacy hold/release/withdraw/erase: `domain/candidate.rs`, `application/candidate.rs`; UI `modules/talent/ui/src/components/candidate-privacy-page.tsx`.
- Application interview/select/reject/withdraw/reassign; proposal submit/accept/reject; offer draft/approve/send/accept/decline/withdraw: `domain/{talent_application,offer}.rs`, `application/{talent_application,offer}.rs`.
- Hire handoff to People intake (owner retains contract, not intake): `modules/talent/ui/src/components/hire-handoff-page.tsx`, `domain/offer.rs`.
- Executive evidence/metric + detail reads: `public/native_talent_evidence.rs`, `public/native_talent_detail.rs`.
- Work-queue read for Work Projection: `public/talent_work.rs` (`PgTalentWork`, `talent_work`, `talent_work_items`).
- Caller-unit read plans (91 allow-listed kinds): `adapters/native_talent_read_sql.rs` (`STATEMENTS`/`GUARDS`/`WITNESS_GUARDS`, `read_statement`/`guard_condition`/`witness_guard_condition`); cross-owner facade only `public/native_talent_read_sql.rs`, internal callers `adapters/plan_execute.rs`, `adapters/requisition_http.rs`, `adapters/native_talent_owner_read/exec.rs`.
## Public interfaces
`modules/talent/server/src/public/mod.rs` only cross-owner surface: `requisition`, `requisition_http`, `candidate`, `talent_application`, `offer`, `talent_http`, `talent_dispatcher_http`, `talent_workspace`, `talent_work`, `talent_purchase`, `native_talent_*` (`detail`/`evidence`/`owner_read`/`read_sql`), `native_lane_38`, `attachment_lease`, `plan_execute`. Callers: `platform/composition/src/talent.rs`, `talent_attachment_*` (composition supplies actor/service; caller/coordinator owns transaction/commit and route mounting).
## Dependencies
Cargo `erpx-talent-server`: `erpx-finance-server` (Money snapshot port), `erpx-platform-shared-server`, `erpx-platform-runtime-server`, `serde`, `sqlx`. No HTTP/SQL in domain. UI: `modules/talent/ui/src/components/talent-console.tsx`, `use-talent-command.ts`.
## Business invariants
Pinned requisition/candidate versions on proposal; owner eligibility; candidate consent/retention evidence before privacy actions; branch/department scope via `TalentActor::in_scope` (`domain/requisition.rs:133`) and `require_scope` (`application/requisition.rs:62`); purchase-history gate hides work rows (`purchase_visible`).
## Transaction boundaries
Commands require caller's serializable Holding transaction, no commit in owner adapters (`adapters/requisition.rs` header). `talent_work` runs on caller `PgConnection`, returns empty rows on refusal. Caller/coordinator owns transaction/commit and route mounting; composition (`platform/composition/src/talent.rs`) supplies `TalentService`/`TalentBackend` and no-op `TalentSources::prepare` (`Ok(())` over caller `&mut PgConnection`) under `HoldingWorkAuthorizer` — no commit/Router/begin there. Read plans carry no receipt/audit/outbox: the `talent/command-plan` caller executes the resolved statement on its already-open unit with exact `bind_count` positional values (`adapters/native_talent_read_sql.rs` header, `NativeTalentReadStatement`).
## Relevant tests
`tests/unit/talent/rust-talent-requisition.test.rs`, `rust-talent-lifecycle-http.test.rs`, `rust-talent-candidate-privacy.test.rs`, `rust-talent-application-proposal.test.rs`, `rust-talent-offer-handoff.test.rs`, `rust-talent-work.test.rs`, `rust-talent-evidence-read.test.rs`; Postgres: `tests/integration/talent/rust-talent-*-postgres.test.rs` (registered in `modules/talent/server/Cargo.toml`).
## How to extend
Add slice `domain/<feature>.rs` + `application/<feature>.rs` + `adapters/<feature>.rs`, export only via `public/mod.rs`, register test in `Cargo.toml` `[[test]]`, bind service in composition (caller/coordinator owns route/transaction/commit). Do not move intake, interview material or attachments here. For a new read kind, add its `RD_*`/`SQL_*`/`READ_*` block plus one `STATEMENTS` entry in `adapters/native_talent_read_sql.rs` and export the kind via `public/native_talent_read_sql.rs` only when composition needs it; do not accept SQL from the wire.
