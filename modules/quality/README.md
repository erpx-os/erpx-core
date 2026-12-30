# Quality
## Purpose
Inspection holds, specs, measurements, dispositions/releases/cancellation, alerts, purchase lineage and inspection-evidence search (`modules/quality/server/src/lib.rs`, `evidence/domain.rs`). Evidence slice integrated: tracked `evidence/{domain,mod,read}.rs` (`lib.rs:4` `mod evidence`; `public/quality_evidence.rs:13-16` re-exports `crate::evidence::*`); base `domain/quality_evidence.rs` + `application/quality_evidence.rs` gone.
## Business owner
Quality bounded context, `modules/quality/server/`; composition callers e.g. `platform/composition/src/quality_alert_worker.rs`, `platform/composition/src/native_lane_mounts.rs`.
## Feature map
Reads/cancel: `modules/quality/server/src/application/quality.rs`. Commands/normalizers: `application/quality_commands.rs`, `application/quality_alerts.rs`, `application/quality_alert_queue.rs`. Evidence: `evidence/{domain,read}.rs` (integrated, see Purpose); rules: `domain/quality.rs`.
## Public interfaces
`modules/quality/server/src/public/mod.rs` re-exports `quality_http`, `quality_commands`, `quality_read`, `quality_work`, `quality_evidence`, `native_quality_read`, `goods_receipt_hold`, `portal_commerce_locks`; retained TS beside Rust in `public/*.ts`.
## Dependencies
`erpx-platform-shared-server`, `erpx-platform-runtime-server`, `erpx-files-server`, `sqlx`, `serde`, `sha2`, `time` (`modules/quality/server/Cargo.toml`).
## Business invariants
Reads require `quality.read` and Company/Branch scope, department scope denied (`application/quality.rs:require_read`); cancel needs per-action `quality.hold`/`quality.release` (`domain/quality.rs:CancellationAction::permission`); terminal holds not inspectable; measurement pass, disposition scaling and reason rules in `domain/quality.rs`.
## Transaction boundaries
Application normalizers are pure; adapters bind values to caller's serializable Holding transaction (`adapters/quality_commands.rs`); `quality_plan_execute` lock SQL rejects no-transaction. Evidence read is query-only via composition-supplied `QualityEvidenceReader`, fails closed on malformed rows.
## Relevant tests
`tests/unit/quality/rust-quality-{decisions,hold,alert-sweep,work-projection}.test.rs`; Postgres `tests/integration/quality/rust-quality-{commands,hold-create,http,read-cancel,alert-sweep}-postgres.test.rs`; `modules/quality/server/tests/quality_{plan_execute,work_context_backend}_postgres.rs`.
## How to extend
Add near feature: `domain/` decision, `application/` actor/port/normalizer, `adapters/` SQL+HTTP, export in `public/mod.rs`, register `[[test]]` in `Cargo.toml`; preserve permission/scope checks and Holding-transaction atomicity.
