# manage-erpx
## Purpose
Current Company beta-policy facts (explicitly not the complete Manage ERPX owner, `modules/manage-erpx/server/src/lib.rs`), pre-Company onboarding slot/read and provisioning command, owner-wide write, email delivery, and beta HTTP/settings/uploads. Entry: `modules/manage-erpx/server/src/public/mod.rs`.
## Business owner
`modules/manage-erpx/` (`erpx-manage-erpx-server`); no `modules/manage-erpx/ui/` directory exists.
## Feature map
Beta policy `modules/manage-erpx/server/src/domain/beta_policy.rs`; onboarding view/slot `modules/manage-erpx/server/src/domain/onboarding.rs`, provisioning command `modules/manage-erpx/server/src/domain/onboarding_command.rs`; owner write `modules/manage-erpx/server/src/application/owner_write.rs`; email delivery `modules/manage-erpx/server/src/application/email_delivery.rs`; HTTP/settings `modules/manage-erpx/server/src/adapters/beta_settings/`, `modules/manage-erpx/server/src/adapters/native_lane_34/`.
## Public interfaces
`modules/manage-erpx/server/src/public/mod.rs` exports beta-policy boundary/locking/readers, `company_storage_limit`, `read_onboarding_view`, `manage_erpx_router`, onboarding command, `email_delivery`, `owner_write`. Callers: `platform/composition/src/manage_erpx_wave2.rs`, `platform/composition/src/native_lane_mounts.rs`, `platform/composition/src/private_development_api.rs`, `platform/composition/src/support_files.rs`.
## Dependencies
`modules/manage-erpx/server/Cargo.toml`: platform shared/runtime, `serde`/`serde_json`, `sqlx`, `sha2` only; no other owner crates. IAM/Account verification stays with the caller.
## Business invariants
A Company beta policy never grants an IAM permission (`modules/manage-erpx/server/src/domain/beta_policy.rs`); onboarding requires a verified actor (`VERIFY_EMAIL`) and grants no Holding/Company/Platform authority; slot slugs/names are strictly validated, malformed rows fail rather than default, and `available` is never returned for a bound owner.
## Transaction boundaries
No single atomic onboarding transaction: application layer leaves the transaction to the caller — Holding bootstrap (idempotent receipt) must commit before the separate control-plane activation transaction (`modules/manage-erpx/server/src/application/onboarding_command.rs`); `owner_write` likewise states the caller owns the transaction. Beta-policy reads use locked sources via `lock_beta_policy_sources`.
## Relevant tests
`tests/unit/manage_erpx/rust-onboarding-command.test.rs`, `tests/integration/manage_erpx/rust-onboarding-postgres.test.rs` (registered in `modules/manage-erpx/server/Cargo.toml`); inline unit tests in `modules/manage-erpx/server/src/domain/onboarding_command.rs`.
## How to extend
Add domain rules in `modules/manage-erpx/server/src/domain/`, orchestration in `application/` with explicit caller-owned transaction ports, Postgres/HTTP in `adapters/`, minimal re-exports in `public/mod.rs`, and Composition wiring; never present beta-policy presence as authorization.
