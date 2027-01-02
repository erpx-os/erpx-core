# Quality
## Purpose
Inspection holds, specs, measurements, dispositions/releases/cancellation, alerts, purchase lineage and inspection-evidence search (`modules/quality/server/src/lib.rs`, `evidence/domain.rs`). Evidence slice integrated: tracked `evidence/{domain,mod,read}.rs` (`lib.rs:4` `mod evidence`; `public/quality_evidence.rs:13-16` re-exports `crate::evidence::*`); base `domain/quality_evidence.rs` + `application/quality_evidence.rs` gone.
## Business owner
Quality bounded context, `modules/quality/server/`; composition callers e.g. `platform/composition/src/quality_alert_worker.rs`, `platform/composition/src/native_lane_mounts.rs`.
## Feature map
Reads/cancel: `modules/quality/server/src/application/quality.rs`. Commands/effects (primary): normalizers `application/quality_commands.rs` (`normalize_quality_{hold,spec_save,spec_action,inspection,release,disposition}`) paired with effects `prepare_quality_spec_save` in `adapters/quality_spec_save.rs` and `prepare_quality_{spec_transition,inspection,release,hold}`, `plan_quality_scrap`, `lock_quality_{command_sources,hold_create_sources,scrap_writes}` in `adapters/quality_commands.rs`, behind facade `public/quality_commands.rs`; also `application/quality_alerts.rs`, `application/quality_alert_queue.rs`. Evidence: `evidence/{domain,read}.rs` (integrated, see Purpose); rules: `domain/quality.rs`.
## Public interfaces
`modules/quality/server/src/public/mod.rs` declares 23 Rust facades (incl. primary `quality_commands`, plus `quality_http`, `quality_read`, `quality_work`, `quality_evidence`, `native_quality_read`, `goods_receipt_hold`, `portal_commerce_locks`); use the per-feature facade file for its exact re-exports. Retained TS beside Rust in `public/*.ts`.
## Dependencies
`erpx-platform-shared-server`, `erpx-platform-runtime-server`, `erpx-files-server`, `sqlx`, `serde`, `serde_json`, `futures-util`, `hex`, `sha2`, `time`, `url` (`modules/quality/server/Cargo.toml`).
## Business invariants
Reads require `quality.read` and Company/Branch scope, department scope denied (`application/quality.rs:require_read`); cancel needs per-action `quality.hold`/`quality.release` (`domain/quality.rs:CancellationAction::permission`); terminal holds not inspectable; measurement pass, disposition scaling and reason rules in `domain/quality.rs`.
## Transaction boundaries
Application normalizers are pure; adapters bind values to caller's serializable Holding transaction (`adapters/quality_commands.rs`, spec-save in `adapters/quality_spec_save.rs`); `quality_plan_execute` lock SQL rejects no-transaction. Evidence read is query-only via composition-supplied `QualityEvidenceReader`, fails closed on malformed rows.
## Relevant tests
`tests/unit/quality/rust-quality-{decisions,hold,alert-sweep,work-projection}.test.rs`; Postgres `tests/integration/quality/rust-quality-{commands,hold-create,http,read-cancel,alert-sweep}-postgres.test.rs`; `modules/quality/server/tests/quality_{plan_execute,work_context_backend}_postgres.rs`.
## How to extend
Add near feature: `domain/` decision, `application/` actor/port/normalizer, `adapters/` SQL+HTTP, export in `public/mod.rs`, register `[[test]]` in `Cargo.toml`; preserve permission/scope checks and Holding-transaction atomicity.
