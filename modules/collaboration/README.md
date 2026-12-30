# collaboration
## Purpose
Workplace collaboration inside one Company/Holding: social feed and comments, direct/group messaging, calendar and daily plan, handbook publication, shared work cards/relations, unified inbox notices, and push sessions.
## Business owner
`erpx-collaboration-server` (`modules/collaboration/server/`); retained TypeScript lives beside Rust in `domain/`, `application/`, `adapters/`, `public/` and `modules/collaboration/ui/src/` — migration is partial, not complete.
## Feature map
Social posts/drafts/comments/mentions/follows: `modules/collaboration/server/src/domain/social.rs` + `application/social.rs` + `adapters/social_pg.rs`.
Messaging rooms/files/teams: `modules/collaboration/server/src/domain/messaging_native.rs`, `messaging_teams.rs`, `messaging_file_discard.rs` + `adapters/messaging_pg.rs`.
Calendar announcements/appointments/tasks/shifts: `modules/collaboration/server/src/domain/calendar_command.rs` + `calendar_recurrence.rs`; handbook articles/revisions: `domain/handbook.rs`; work cards/relations: `domain/collaboration_work.rs`.
Inbox and notifications: `domain/field_inbox.rs`, `domain/inbox_write.rs`, `adapters/inbox_pg.rs` and per-source `adapters/*_notification*.rs` reading other owners' facts read-only.
Push/web-push and staff/push sessions: `domain/push_session.rs`, `domain/web_push.rs`, `adapters/generic_push_queue.rs`, `generic_push_worker.rs`.
## Public interfaces
Crate root exposes only `pub mod public` (`modules/collaboration/server/src/lib.rs`); the full HTTP/Postgres/wire surface is enumerated in `modules/collaboration/server/src/public/mod.rs` — use it as the pointer list instead of re-inventoried copies.
Representative entry: social write command in `modules/collaboration/server/src/application/social.rs` (`Access::Write`, `CommandKey` replay, `expected_version` checks) over pure plans in `domain/social.rs` (`OwnerPlan`, `plan_receipt`).
Callers wire it only as `erpx-collaboration-server` from `platform/composition/Cargo.toml` (optional `push-provider` feature: `ring`/`base64`/`reqwest`/`rustls`/`webpki-roots`).
## Dependencies
`modules/collaboration/server/Cargo.toml`: `erpx-platform-shared-server`, `erpx-platform-runtime-server`, `erpx-commercial-server`, `erpx-organization-server`, `erpx-identity-access-server`, `erpx-agent-server`, `sqlx`/`serde`/`serde_json`/`sha2`/`url`.
UI is retained TypeScript only (`modules/collaboration/ui/src/components/`, `lib/`); no Rust UI crate exists for this owner yet.
## Business invariants
Domain code grants no authority: membership/room/handbook authority are composition-supplied ports (`domain/handbook.rs`, `domain/messaging_native.rs` headers); application `authorize(Access::Read|Write)` builds the actor first.
Social audience is enforced in `domain/social.rs`: `require_audience` (Holding needs `can_share_company`, Branch needs actor branch), `can_read_post` scopes by company/branch/department/author; comment edit is author-only, removal is author or `can_moderate`.
Optimistic concurrency everywhere: `expected_version` must be a safe positive version and match the stored version, else conflict; writes replay by `CommandKey`.
Messaging caps: `MAX_MEMBERS = 100`, `MAX_BODY = 5000`; calendar writes mirror the retained zod bounds field-by-field (`domain/calendar_command.rs`, UTF-16 length, ISO dates, `endDate >= startDate`).
## Transaction boundaries
Mixed, stated per adapter: `adapters/social_pg.rs` and `adapters/collaboration_work_pg.rs` run inside the caller's serializable transaction and never commit or open one.
Backends `adapters/calendar_backend.rs`, `adapters/daily_plan_pg.rs`, `adapters/push_session_backend.rs` own `PgUnitOfWork` transactions instead. No adapter waits on a remote service mid-write; push delivery is queued (`generic_push_queue.rs`).
## Relevant tests
Registered in `modules/collaboration/server/Cargo.toml` `[[test]]` entries — treat that list as canonical. Representative: `tests/unit/collaboration/rust-social.test.rs`, `tests/unit/collaboration/rust-collaboration-work.test.rs`, `tests/unit/collaboration/rust-messaging.test.rs`, `tests/unit/collaboration/rust-handbook.test.rs`.
Postgres/HTTP counterparts sit beside them: `tests/integration/collaboration/rust-social-postgres.test.rs`, `tests/unit/collaboration/rust-social-http.test.rs`, `tests/unit/collaboration/rust-inbox-http.test.rs`.
## How to extend
Add one feature file in `domain/` (pure rules, no HTTP/SQL), orchestrate in `application/`, implement Postgres/HTTP in `adapters/`, re-export from `public/mod.rs`, and register unit + Postgres tests in `Cargo.toml`. Reuse `CommandKey` replay and `expected_version`; authorize through the existing port before any replay/apply step.
