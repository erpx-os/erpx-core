# platform-administration
## Purpose
Control plane: Holding provisioning, platform operations/executive, releases, engineering verification/enrolment, agent evidence, owner-write. Entry `modules/platform-administration/server/src/lib.rs`; UI `modules/platform-administration/ui/src/components/platform-holding-provisioning.tsx`.
## Business owner
`modules/platform-administration/server/src/domain/` owns rules; cross-owner use only via `modules/platform-administration/server/src/public/mod.rs`.
## Feature map
- Operations/executive: `modules/platform-administration/server/src/domain/platform_operations.rs`, `modules/platform-administration/server/src/application/platform_operations.rs`.
- Release: `modules/platform-administration/server/src/domain/release_command.rs`, `modules/platform-administration/server/src/application/release_command.rs`, `modules/platform-administration/server/src/domain/production_release.rs`, `modules/platform-administration/server/src/domain/legal_release.rs`.
- Engineering/agent: `modules/platform-administration/server/src/domain/engineering_enrollment.rs`, `modules/platform-administration/server/src/domain/agent_evidence.rs`, `modules/platform-administration/server/src/adapters/native_system_evidence/domain.rs`.
## Public interfaces
`pub mod public` exports http/postgres-backed slices in `modules/platform-administration/server/src/public/mod.rs` (e.g. `release_command`, `owner_write`, `platform_executive`, `pms_rollout_guards`); rollout-guard implementation `modules/platform-administration/server/src/adapters/pms_rollout_guards.rs`, re-exported by `modules/platform-administration/server/src/public/pms_rollout_guards.rs` (`public/mod.rs:13`); retained TS caller `modules/pms/server/src/adapters/hospitality-rollout.ts` via `@erpx/platform-administration-server/public/pms-rollout-guards`; composition caller: `platform/composition/src/native_lane_mounts.rs`.
## Dependencies
`modules/platform-administration/server/Cargo.toml`: `erpx-platform-shared-server`, `erpx-platform-runtime-server`, `erpx-organization-server`, `erpx-identity-access-server`, `erpx-files-server`, `sqlx`. Retained TS adapters coexist in `modules/platform-administration/server/src/adapters/*.ts`.
## Business invariants
Domain never mints session/Platform role/Holding binding/permission (`modules/platform-administration/server/src/domain/platform_operations.rs`); composition resolves Account/assignment/scope first. Release commands: owner allow-list only, no caller SQL, bounded values (`modules/platform-administration/server/src/domain/release_command.rs`).
## Transaction boundaries
Release path atomic: `modules/platform-administration/server/src/adapters/release_command_postgres.rs` runs statements + receipt/audit/outbox in one serializable `PgUnitOfWork` unit, never opens second tx. Other slices: caller-owned unit or read-only queries; no blanket atomicity claim.
## Relevant tests
`tests/unit/platform_administration/rust-legal-release.test.rs`, `tests/integration/platform_administration/rust-platform-administration-postgres.test.rs`, `modules/platform-administration/server/tests/native_release_acceptance_write.rs`; registered in `modules/platform-administration/server/Cargo.toml`.
## How to extend
Add domain rule in `modules/platform-administration/server/src/domain/`, orchestrate in `application/`, persist in `adapters/*_postgres.rs`, export minimally from `public/mod.rs`, add focused test; grep composition callers before changing exports.
