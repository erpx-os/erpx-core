# CRM

## Purpose
Owns the lead/opportunity pipeline read and native lead/opportunity commands plus account, activity, and lead-intake HTTP ingress; per `modules/crm/server/src/lib.rs` the intake ingress still needs Finance/Commerce/Sales/Notification/Workflow Composition mounts, so no completed migration is claimed; no Dioxus UI crate exists (legacy TS only in `modules/crm/ui/src/lib/`).

## Business owner
CRM owner; crate `erpx-crm-server` (`modules/crm/server/Cargo.toml`).

## Feature map
Pipeline read in `modules/crm/server/src/domain/pipeline.rs`; native commands in `modules/crm/server/src/domain/leads_native.rs` and `modules/crm/server/src/domain/native_command.rs` (reassign/disqualify/qualify/reopen; link-quote/negotiate/lose/reopen/win/win-pms); accounts/activities/intake, activity workspace, sales projection/report, identities, guest history, and `vip_reward` each keep domain/application/adapters files under `modules/crm/server/src/` — use those listings as the map.

## Public interfaces
Only `modules/crm/server/src/public/mod.rs` is public (e.g. `pipeline`, `native_command`, `leads_native`, `accounts_http`, `activities_native`, `vip_reward`); representative caller: `platform/composition/src/crm_attachment_policy.rs` (also locks Commercial authority sources before CRM reads).

## Dependencies
`erpx-identity-access-server`, `erpx-platform-shared-server`, `erpx-platform-runtime-server`, `sqlx`, `serde`/`serde_json`; generated SQL lives beside adapters (e.g. `modules/crm/server/src/adapters/sales_report_sources.sql`).

## Business invariants
Pipeline reads require `commerce.read`, the `crm` module, an unexpired work context, and Company/branch/department scope (`require_pipeline`); creation requires `commerce.sales` (`can_create`); inputs are bounded (page 30, search 200, cursor 4096, title/name/text/ID/date/value checks in `leads_native`); reads are projections only and never qualify, reassign, or close records.

## Transaction boundaries
Native commands run on a caller-owned serializable connection and never open a transaction (`modules/crm/server/src/adapters/native_command_postgres.rs` requires `is_in_transaction`); `execute_native_command` in `modules/crm/server/src/application/native_command.rs` plans then executes through the `NativeCommandRepository` port, so atomicity is the caller's transaction or absent.

## Relevant tests
Registered `[[test]]` entries in `modules/crm/server/Cargo.toml` are authoritative; representatives: `tests/unit/crm/rust-crm-pipeline.test.rs`, `tests/unit/crm/rust-crm-leads.test.rs`, `tests/integration/crm/rust-crm-pipeline-postgres.test.rs`, `tests/integration/crm/rust-crm-command-http.test.rs`.

## How to extend
Add the slice as domain validation + application use case + adapter in this owner, export it from `public/mod.rs`, mount HTTP/Composition wiring separately, and register its test in `Cargo.toml`; keep reads side-effect free and commands behind the native-command plan.
