# support

## Purpose
Customer-support desk: tickets, support sessions (service visits, not login sessions), incidents, SLA, evidence, attachments, portal, service teams. Mixed estate: Rust crates under `modules/support/server/src/{domain,application,adapters,public}/*.rs` coexist with retained TypeScript in the same folders (`*.ts`); do not assume migration is complete. Legacy UI remains in `modules/support/ui/`.

## Business owner
`modules/support/`. Composition in `platform/composition/src/support_*.rs` wires authority, transactions and HTTP; it must not own ticket rules.

## Feature map
One feature per pair of files in `modules/support/server/src/domain/` + `application/` + `adapters/` + `public/`; authoritative list is `modules/support/server/src/public/mod.rs` (ticket, session, incident, sla*, support_evidence, support_attachment, ticket_portal, service_teams, field_service*, support_event_history, record_source, rfq_request_access). Exception: ticket/incident/session PostgreSQL work ports share `modules/support/server/src/adapters/support_work_ports.rs` behind `modules/support/server/src/public/support_work_ports.rs` (`PgTicketPorts`/`PgIncidentPorts`/`PgSessionPorts`; no `adapters/ticket.rs`); `platform/composition/src/work_probe.rs` binds ticket/incident, session has no composition caller at HEAD. Pending reconciliation, not at HEAD: extract the ticket block to `adapters/support_ticket_ports.rs` behind the same facade (support51913 grant) and update this map when it lands. Representative vertical slice: ticket.

## Public interfaces
Only `pub mod public` in `modules/support/server/src/lib.rs`. E.g. `modules/support/server/src/public/ticket.rs` re-exports domain `plan_create`/`plan_change`/`work_items`, actor/permission types, and app commands `create_ticket`, `change_ticket`, `get_ticket`, `workspace`, `work`, `closed_rows` with port `TicketPorts`. Callers: `platform/composition/src/support_ticket_command.rs`, `support_workspace.rs`, `work_probe.rs`, `support_sla_command.rs`, `support_evidence_command.rs`, `products/support/ui/` (port in `products/support/ui/src/port.rs`).

## Dependencies
Rust domain/app: `erpx-platform-shared-server`, `serde`/`serde_json`, `time`, `jiff` (in `domain/business_time.rs`). Adapters: `sqlx`, `erpx-platform-runtime-server`; retained TS uses the platform runtime. Dev/test only: `tokio`, `uuid` (Cargo dev-dependencies); `#[cfg(test)]` fixture `tests/support/rust-postgres.rs` (`pg_fixture` in `lib.rs`). Composition supplies Identity authority (`HoldingWorkAuthorizer`), Workflow command ledger/outbox, Commercial purchase witness (see header of `platform/composition/src/support_ticket_command.rs`).

## Business invariants
Ticket (`modules/support/server/src/domain/ticket.rs`): statuses triage→open→in_progress/waiting_customer→resolved→closed, cancelled terminal-rejectable; general reports start in triage, order-backed start open with owner+due date; manage actions (triage/reassign/confirm/reopen/cancel) need `can_manage`, work actions need `can_work`+ownership, reporting actions only the original reporter in triage; resolver ≠ confirmer independence; `expected_version` optimistic concurrency; company scope enforced (`snapshot.company_id == actor.company_id`); title ≤160, text ≤4000 (Unicode scalars), valid dates.

## Transaction boundaries
Application (`modules/support/server/src/application/ticket.rs`) opens no transaction and no HTTP: authorize → replay-check by command key → `plan_create`/`plan_change` → `ports.commit_*`. The owning transaction, receipt/audit/outbox and notifications live in composition (`platform/composition/src/support_ticket_command.rs` command-ledger path; `platform/composition/src/support_workspace.rs` begins `SERIALIZABLE`); adapters such as `modules/support/server/src/adapters/support_plan_execute.rs` fail closed outside a caller transaction. Duplicate keys return the original result without re-committing.

## Relevant tests
Inline domain tests in `modules/support/server/src/domain/ticket.rs` and fake-port tests in `modules/support/server/src/application/ticket.rs` (replay-once, authority denial); `tests/integration/support/rust-support-ticket-command-postgres.test.rs`, `rust-support-ticket-read-postgres.test.rs`, `rust-support-session-command-postgres.test.rs`, `rust-support-sla-command-postgres.test.rs`; `tests/unit/support/rust-ticket-portal-rules.test.rs`, `rust-sla-workspace.test.rs`. Cargo `[[test]]` targets in `modules/support/server/Cargo.toml` (also registered in `tests/catalogue/suite-manifest.json`) add integration `rust-rfq-request-access-postgres`, `rust-support-record-source-postgres` and unit `rust-service-teams`, `rust-support-record-source`, `rust-sla-policy-read`, `rust-sla-alert-work`, `rust-support-event-history`; inline PG tests in `adapters/support_work_ports.rs` cover the `Pg*Ports` commit paths. No `modules/support/server/tests/` directory.

## How to extend
Add domain plan + application command + port in the owning feature files, implement persistence/replay inside the composition-owned transaction (see Transaction boundaries), re-export from the matching `public/<feature>.rs` (and `public/mod.rs` only for a new feature), keep the TS/`modules/support/ui/` counterpart in step, and add domain + fake-port + Postgres tests beside the ticket examples above.
