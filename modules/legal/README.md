# Legal
## Purpose
Legal records, retention/destruction, signing, sources/citations/law corpus, AI, uploads/downloads, and offline PDF verification/document extraction (`modules/legal/server/src/lib.rs`: "PDF verification is offline and requires explicit operator trust").
## Business owner
Owner crate `erpx-legal-server` in `modules/legal/server/`; legacy TS UI `modules/legal/ui/src/`; product assembly `products/legal/ui/`. Optional bins `erpx-validate-pdf`/`erpx-extract-document` in `modules/legal/server/Cargo.toml`.
## Feature map
Records: `modules/legal/server/src/domain/legal_records.rs` + writes `execute_settings/create/update_command` in `modules/legal/server/src/application/legal_records_write.rs`; retention/destruction `modules/legal/server/src/application/retention.rs`; signing `modules/legal/server/src/application/signing.rs`.
PDF/trust/processing: `modules/legal/server/src/application/pdf_verification.rs`, `trust_management.rs`, `processing.rs`, `document_extraction.rs`. Corpus/features/governance/operations/AI in `modules/legal/server/src/application/{lawcorpus,features,governance,operations,legal_ai,auxiliary,references}.rs`.
## Public interfaces
`modules/legal/server/src/public/mod.rs` re-exports domain/application symbols plus submodules (`legal_records`, `*_http`, `native_lane_26`, `native_r3_legal_portal`, destruction bridge/fence). Callers: `platform/composition/src/legal.rs`, `legal_pdf_worker.rs`, `legal_document_worker.rs`, `records_search.rs` (`legal_source_read_scope`).
## Dependencies
Cargo: `erpx-platform-runtime-server`, `erpx-platform-shared-server`, `erpx-identity-access-server`, `erpx-files-server`, `erpx-commercial-server`. Feature-gated: `pdf-verifier` (openssl/lopdf/cms/x509), `document-provider` (docx-rs/zip), `trust-materials`. Destruction Files byte store and IAM/Commercial fence are supplied by composition; fail-closed defaults in `modules/legal/server/src/adapters/postgres_destruction_bridge.rs`.
## Business invariants
Company scope enforced (`company_scoped`, source company must match actor); legal hold blocks destruction; independent approval required (`require_independent_review`); version optimistic recheck; replay idempotency checked before ports; PDF jobs bounded by budget/output/deadline limits in `modules/legal/server/src/domain/pdf_verification.rs`.
## Transaction boundaries
Application ports run on the caller's connection and open no transaction. Postgres adapters require serializable tx + `pg_advisory_xact_lock` + `FOR UPDATE`, writing receipt/audit/outbox in the same tx (`modules/legal/server/src/adapters/postgres_legal_records_write.rs`). Exception: destruction journals in one committed tx, then executes irreversible deletion in a new non-retrying tx (`modules/legal/server/src/adapters/postgres_destruction.rs`) — no cross-phase atomicity.
## Relevant tests
Registered in `modules/legal/server/Cargo.toml`: `tests/unit/legal/rust-{pdf-validation,processing,document-extraction,record-policy}.test.rs` (inline unit tests also in application modules); Postgres: `tests/integration/legal/rust-{legal-records,record-policy,trust,pdf-verification,processing}-postgres.test.rs`; `modules/legal/server/tests/legal_destruction_fence_postgres.test.rs`.
Authorization: `LegalRecordsActor`/`LegalAuxiliaryActor::can(permission)` (`legal.manage|create|edit|destroy`…), `transition_permission(role,state)` in `modules/legal/server/src/domain/legal_records.rs`; signing requires purchased read via port.
## How to extend
Add the domain rule in `modules/legal/server/src/domain/`, an application command (permission+scope+replay before any port call) in `modules/legal/server/src/application/`, the Postgres commit in `modules/legal/server/src/adapters/postgres_*.rs` inside the caller's serializable tx, export from `modules/legal/server/src/public/mod.rs`, wire composition, and add unit + Postgres tests under `tests/{unit,integration}/legal/`. Put PDF/document work behind existing features.
