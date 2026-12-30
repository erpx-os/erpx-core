# records

## Purpose
Records owner for generic workspace records and employee requests; entry `modules/records/server/src/lib.rs`. Registry/details/search read `workspace_records`, native command writes generic records, self-service and request-access support workplace requests. UI in `modules/records/ui/` (`@erpx/records-ui`).
## Business owner
`modules/records/` owns rules in `modules/records/server/src/domain/`, orchestration in `modules/records/server/src/application/`, SQL/HTTP in `modules/records/server/src/adapters/`; other owners use only `modules/records/server/src/public/`, wired by `platform/composition/src/records.rs`.
## Feature map
- Registry/context/details/search: `modules/records/server/src/domain/record_registry.rs`, `modules/records/server/src/domain/record_context.rs`, `modules/records/server/src/domain/record_details.rs`, `modules/records/server/src/domain/record_search.rs`, used via `modules/records/server/src/application/record_registry.rs`.
- Writes/requests/evidence: `modules/records/server/src/domain/record_write.rs`, `modules/records/server/src/domain/native_command.rs`, `modules/records/server/src/domain/request_access.rs`, `modules/records/server/src/domain/self_service.rs`, `modules/records/server/src/domain/business_evidence.rs`, `modules/records/server/src/domain/request_ai_drain.rs`.
## Public interfaces
`modules/records/server/src/public/mod.rs` re-exports `record_registry` (`record_registry_page`), `record_context`, `record_details`, `native_command` (`execute_native_command`), `business_evidence`, `request_access`, `self_service`. Callers: `platform/composition/src/records.rs`, `platform/composition/src/records_search.rs`, `platform/composition/src/commerce_request_linkage.rs`.
## Dependencies
Crate `erpx-records-server` in `modules/records/server/Cargo.toml`: `erpx-platform-runtime-server`, `erpx-platform-shared-server`, `erpx-workflow-server`, `sqlx`. Cross-owner visibility comes only through injected guard ports (`RecordRegistryGuard` in `modules/records/server/src/application/record_registry.rs`), never cross-owner SQL.
## Business invariants
Registry pages are bounded (page 30, fetch 100, opaque cursor in `modules/records/server/src/domain/record_registry.rs`); reads require `records.read` and an unexpired work context (`modules/records/server/src/domain/record_context.rs`); write transitions run `draft` to `in_review` to `approved`/`rejected` to `completed`, reopen to draft, review requires owner/manager (`modules/records/server/src/domain/record_write.rs`); self-service four sources settle independently (`modules/records/server/src/domain/self_service.rs`).
## Transaction boundaries
This crate opens no transaction. Composition supplies the serializable read-only unit for reads and the caller-owned serializable connection for `execute_native_command` (`modules/records/server/src/application/native_command.rs`); the adapter requires an existing transaction (`modules/records/server/src/adapters/native_command_postgres.rs`). Atomicity is the caller's, absent here.
## Relevant tests
`tests/unit/shared.records/rust-record-registry.test.rs`, `tests/unit/shared.records/rust-record-context.test.rs`, `tests/unit/shared.records/rust-business-evidence.test.rs`, `tests/integration/shared.records/rust-record-context-postgres.test.rs`, as registered in `modules/records/server/Cargo.toml`.
## How to extend
Add the domain rule in `modules/records/server/src/domain/`, the use case in `modules/records/server/src/application/`, SQL/HTTP in `modules/records/server/src/adapters/`, a minimal re-export in `modules/records/server/src/public/`, and a focused test. Keep authorization in actor/guard checks, never in request labels.
