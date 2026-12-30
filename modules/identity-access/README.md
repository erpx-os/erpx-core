# identity-access
## Purpose
Owns who may act, in which Holding/work scope, with which permissions: account sign-in/profile/security, work-context selection, effective authority, IAM roles/grants/reviews, invitations, SSO/MFA/recovery/revocation, directory sync and position GPO. Mixed Rust/TS tree; not a completed Rust migration.
## Business owner
`modules/identity-access/` — server crate `erpx-identity-access-server` (`modules/identity-access/server/Cargo.toml`); reusable UI in `modules/identity-access/ui/src/`, legacy console UI in `modules/identity-access/iam-ui/src/components/`.
## Feature map
Domain rules in `modules/identity-access/server/src/domain/` (`effective_authority.rs`, `permission_catalog.rs`, `account_auth.rs`, `directory.rs`, `iam_roles.rs`); use cases in `modules/identity-access/server/src/application/` (`account_auth.rs`, `effective_authority.rs`, `work_context.rs`, `iam_roles.rs`); Postgres/HTTP/crypto/LDAP/OIDC/mail adapters in `modules/identity-access/server/src/adapters/`. Catalogue data: `modules/identity-access/server/resources/permissions.v1.json`, `business-role-modules.v1.json`.
## Public interfaces
Rust entry is `pub mod public` only (`modules/identity-access/server/src/lib.rs`, `src/public/mod.rs`): e.g. `public::effective_authority::AuthorizedWorkContext`, `public::work_context`, `public::account_sessions::verify_session_in_transaction`, `public::selected_command_authority`. Callers sit in `platform/composition/src/` (e.g. `crm_attachment_policy.rs`, `finance_workspace_reads.rs`, `front_catchall.rs`); UI ports in `modules/identity-access/ui/src/application/account-auth-port.ts`.
## Dependencies
In-crate: `erpx-organization-server`, `erpx-people-payroll-server`, `erpx-platform-shared-server`, `erpx-platform-runtime-server`, `erpx-manage-erpx-server`, `erpx-workflow-server` (`Cargo.toml`). Runtime: PostgreSQL via `sqlx`, Axum HTTP adapters, optional features `directory-oidc`, `directory-ldaps`, `position-gpo-connector`, `mail-providers`, `contracts`.
## Business invariants
Authorization is issued as `AuthorizedWorkContext` bound to holding, user, session, person and identity/HR-appointment versions, with expiry (`domain/effective_authority.rs`); permission checks use `require_permission`/`has_permission` against `PermissionCatalog`, including edition and `identity_based` gating. Work-context selection must match assignment scope (branch-scoped login requires its branch node; expired selection/assignment/session is refused) — see `application/work_context.rs`.
## Transaction boundaries
Atomic only inside the owning Postgres adapter transaction (e.g. `adapters/account_revocation_postgres.rs` locks `iam_revoked_sessions`+`active_work_contexts`; callers may join via `verify_session_in_transaction`). No single cross-owner transaction: directory/LDAP, OIDC, mail and HTTP effects sit outside the DB transaction, so those flows must not be described as atomic.
## Relevant tests
Registered in `modules/identity-access/server/Cargo.toml` `[[test]]` entries pointing at `tests/unit/identity_access/` and `tests/integration/identity_access/` (e.g. `rust-account-auth.test.rs`, `rust-permission-catalog.test.rs`, `rust-effective-authority-postgres.test.rs`, `rust-work-context.test.rs`, `rust-iam-roles-reviews.test.rs`) plus local `modules/identity-access/server/tests/` (`iam_console.rs`, `member_directory.rs`).
## How to extend
Add the rule in `domain/`, orchestration in `application/` beside the named feature, persistence/transport in `adapters/`, and export the minimum from `public/mod.rs`; add a `[[test]]` registration and a matching business-named test. Do not add HTTP/SQL/Axum/Dioxus types to domain code, and keep queries read-only.
