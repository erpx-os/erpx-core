# sessions

## Purpose
Auth session token lifecycle (create, list active, renew-if-due, revoke, revoke-others) for one user; crate `erpx-sessions-server` in `modules/sessions/server/Cargo.toml`, contract notes in `modules/sessions/server/docs/token-contract.md`.

## Business owner
`modules/sessions/` only. No UI, no Holding/company concept, no product assembly.

## Feature map
Single feature in `modules/sessions/server/src/domain/session.rs`, `modules/sessions/server/src/application/session.rs`, adapters `postgres.rs`/`memory.rs` under `modules/sessions/server/src/adapters/`; use-case tests in `modules/sessions/server/tests/session_use_cases.rs`.

## Public interfaces
Only `pub mod public` in `modules/sessions/server/src/lib.rs`. `modules/sessions/server/src/public/session.rs` re-exports commands `create_session`, `list_sessions`, `renew_session_if_due`, `revoke_session`, `revoke_other_sessions`, port `SessionRepository`, domain plans/views, `PgSessions`/`MemorySessions`, SQL constants, and platform pool types. Scoped grep found no Cargo/Rust caller outside this crate, so callers must be confirmed before any contract change.

## Dependencies
Domain: `erpx-platform-shared-server` (`BusinessError`, `RecordId`), `sha2`, `getrandom`, `serde`. App depends only on domain + port. Adapters use `erpx-platform-runtime-server` `PgUnitOfWork` and `sqlx`. No HTTP, Axum, or Dioxus dependency.

## Business invariants
Only digests are stored: `plan_create` sets `id = digest_token(token)` (32-byte token, 12 h sliding, 24 h absolute expiry), plaintext returned once. `validate_actor`/`validate_row` bound version, timestamps, user-agent (≤1024). Status is revoked > expired > active; `project` drops non-active, rejects duplicate ids, caps 2000 rows. Renewal only when due (30 min) and active, never past absolute expiry. Revoke is version-checked and idempotent via `revoke_applied`.

## Transaction boundaries
Application layer opens no transaction. `PgSessions` runs each repository call in one `PgUnitOfWork` transaction: insert, list, load, revoke, renew. Revoke/renew take a `SessionLock` on the session id and CAS on `version`; `save_revoke_others` applies all plans in one transaction, so partial revoke-others does not commit. `MemorySessions` mirrors this with a mutex for tests.

## Relevant tests
`modules/sessions/server/tests/session_use_cases.rs` (use cases incl. ownership, renewal, revoke-others), `modules/sessions/server/tests/session_postgres.rs` (Postgres adapter/schema), inline domain tests in `modules/sessions/server/src/domain/session.rs` (digest known-answer, token redaction).

## How to extend
Add the rule as a pure plan in `domain/session.rs`, orchestrate it in `application/session.rs` behind `SessionRepository`, implement memory + Postgres together, re-export via `public/session.rs`, and cover ownership failure (other user's session returns `SESSION_NOT_FOUND`) in `session_use_cases.rs`. Never store or log plaintext tokens.
