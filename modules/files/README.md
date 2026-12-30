# files

## Purpose
Attachment/file platform for every owner record: reserve an upload slot, store bytes, scan/sanitize, bind the file to its owner record for a stated purpose, then read or withdraw it. Entry `modules/files/server/src/lib.rs` exposes only `pub mod public`.
## Business owner
`modules/files/` (`erpx-files-server`) owns bytes, attachment sets/links, scan state, and per-purpose descriptor policies. The linked business record stays in its owner module; files never owns that record's lifecycle.
## Feature map
- Intake: `domain/attachment_reserve.rs`, `application/attachment_upload.rs` (bare upload), and `attachment_create_set` in `domain/attachment_create_set.rs` + `public/attachment_create_set.rs` + `adapters/attachment_create_set_use_cases.rs` (no `application/` file; one upload creates a set bound to one target).
- Scan/sanitize: `application/attachment_scan.rs`, `application/malware_scan.rs`, quarantine/local stores and ClamAV in `adapters/clamav.rs` and `adapters/local_quarantine_store.rs`.
- Bind/read/withdraw: `application/attachment_bind_assembly.rs`, `application/generic_attachment_bind.rs`, `application/attachment_command.rs` (`withdrawal_decision`); `domain/attachment_link.rs` + `public/attachment_link.rs`; `domain/attachment_read.rs` (+ `public/attachment_read.rs`).
- Derivatives: `document_derivative` and `preview` (optional `libvips` provider) produce previews from canonical originals.
- Descriptor policies: `*_policy.rs` per owner purpose, keyed by `target_type`, usually in domain/application/public (`brand_policy`, `product_policy`, `finance_operations_policy`, `leave_request_policy`, `legal_item_policy` — there is no `finance_policy.rs`); `count_evidence_policy` is domain+public only (no `application/count_evidence_policy.rs`).
## Public interfaces
- Key exports in `public/mod.rs`: `attachment_command`, `attachment_content`, `attachment_create_set`, `attachment_link`, `attachment_reserve`, `attachment_scan`, `attachment_upload`, `attachment_read`, `asset_descriptor_binding`, `asset_descriptor_policy`, `document_derivative`, `malware_scanner`, `preview`, plus the per-owner `*_policy` modules.
- Retained callers: `platform/composition/src/files_scan_native.rs`, `field_attachment_intake.rs` and its `*_command`/`*_http`/`*_contracts` siblings, `records_read.rs`.
## Dependencies
- Crate `erpx-files-server`: `sqlx`, `futures-util`, `time`, `uuid`, `serde`, `serde_json`, `sha2`, `hex`, `tokio`, `reqwest`, `ring`, `rustls`, `webpki-roots`, `url`, `nix` (`dir` feature), platform shared/runtime, identity-access, organization, workflow, records, learning, benefits, projects, collaboration, commercial; dev-deps `tempfile`, `erpx-finance-server`.
- Optional feature `preview-provider` pulls `libvips`/`pkg-config` plus `erpx-platform-runtime-server/owned-process`; byte stores are local or MinIO adapters under `adapters/` (`local_original_store.rs`, `minio_destruction_store.rs`).
## Business invariants
- Content: `MAX_CONTENT_BYTES`/`ATTACHMENT_MAX_BYTES` = 10 MiB, valid hash required (`domain/attachment_content.rs` `valid_hash`, `select`).
- Idempotency: command keys 8-180 bytes (`valid_command_key`); stable ids derive from company+user+key (`stable_id` in `domain/attachment_create_set.rs:77`).
- Withdrawal: reason 3-1000 units (`normalize_withdrawal_reason`) and a `withdrawal_decision`; `withdraw_owner_access` decides deny/allow per `target_type`, and `has_native_owner_command` keeps native owners on their own path.
- Safety gates: reservations live 15 min, drafts 7 days (`ATTACHMENT_RESERVATION_MS`, `ATTACHMENT_DRAFT_MS`); `requires_sanitization_attestation` types need attestation before bind/publication; frozen v2 intake/binding/publication are refused by `require_attachment_uploads_not_frozen_*`.
- Authorization: read/reserve use-case adapters (`adapters/attachment_read_use_cases.rs`, `adapters/attachment_reserve_use_cases.rs`) check the acting user before any byte or link access; domain policies never grant access by themselves.
## Transaction boundaries
- Reserve/create-set Postgres adapters refuse to run outside the caller's serializable transaction (`attachment_reserve_postgres.rs`, `attachment_create_set_postgres.rs` check `is_in_transaction` and `SHOW transaction_isolation`); the caller (composition) owns commit/rollback.
- Guidance, not evidenced behaviour in the cited files: byte-store writes and scan-provider calls happen outside that transaction, so a rolled-back bind must compensate the stored object; do not hold the caller transaction open across store or ClamAV calls. No compensation symbol was found in the create-set application/adapters path; scanner use there is a readiness gate in `adapters/attachment_create_set_use_cases.rs`.
## Relevant tests
- Unit: `tests/unit/files/rust-attachment-scan-policy.test.rs`, `rust-attachment-read-policy.test.rs`, `rust-media-validation.test.rs`, `rust-canonical-original.test.rs`, `rust-asset-descriptor-binding.test.rs`, `rust-finance-attachment-command.test.rs`.
- Integration: `tests/integration/files/rust-attachment-command-postgres.test.rs`, `rust-attachment-scan-postgres.test.rs`, `rust-attachment-read-postgres.test.rs`, `rust-canonical-original-postgres.test.rs`.
- Provider: `tests/provider/files/rust-clamav.test.rs`, `rust-preview-provider.test.rs`, `rust-preview-process.test.rs`; verification-roots in `Cargo.toml`: `fixtures/files/{rust-media,preview,scan-lifecycle}`, their generators `scripts/testing/fixtures/{generate-files-media-goldens.ts,generate-files-preview-goldens.ts,generate-files-scan-intents.mjs}`, and `tests/support/files/scan-facts.rs`.
## How to extend
- New owner attachment: add `domain/<owner>_policy.rs` rule, `application/<owner>_policy.rs` orchestration only where that layer already exists for the owner (e.g. brand/product/`finance_operations`; `count_evidence` is domain+public only), minimal `public/` export, and owner facts only in adapters; wire in composition and add unit + Postgres tests beside the existing policy tests. Never move the owner record's rules into files.
