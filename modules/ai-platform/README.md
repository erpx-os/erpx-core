# ai-platform
## Purpose
Standalone AI billing attribution: turns usage, eval and provider-statement records into per-extension/provider/provider-class totals in satang, with statement reconciliation (`modules/ai-platform/server/src/public/billing.rs`).
## Business owner
`modules/ai-platform` (crate `erpx-ai-platform-server`), single feature `billing` in `domain|application|adapters|public/billing.rs`.
## Feature map
Billing only: `attribute_usage` groups usage+evals; `attribute_reconciled` demotes ERPX-AI records whose flagged sum ≠ statement total (`modules/ai-platform/server/src/domain/billing.rs`).
## Public interfaces
`attribute_usage`, `attribute_reconciled`, `record_usage|record_evals|record_statements`, `attribute_tenant|attribute_tenant_reconciled`, `BillingStore`, `MemoryStore`, `FileStore` (`modules/ai-platform/server/src/public/billing.rs`). No in-workspace caller found; retained callers: none.
## Dependencies
Std only — no `[dependencies]` in `modules/ai-platform/server/Cargo.toml`; no HTTP, SQL, or platform crates.
## Business invariants
Bounded non-blank ids (tenant ≤120 chars), amounts `0..=9_007_199_254_740_991` with checked-add overflow → `BillingError::Overflow`, `passed ≤ requests` (`…/domain/billing.rs`). Only `ErpxAi` + succeeded + reconciled counts verified/rated cost; other ERPX-AI cost is `unverified_erpx_cost_satang`; Community/BYOK/Local never count cost.
## Transaction boundaries
None. No actor, permission, or Holding check — `tenant_id` shape is the only gate, so callers must authorize and isolate tenants. `MemoryStore` appends in-process; `FileStore` rewrites all tenants via temp-file + rename per record call (`…/adapters/billing.rs`); no idempotency, so re-recording double-counts.
## Relevant tests
Inline `#[cfg(test)]` only: `modules/ai-platform/server/src/domain/billing.rs`, `…/application/billing.rs`, `…/adapters/billing.rs` (attribution, reconciliation, overflow, file parse/corruption). No `tests/` directory.
## How to extend
Add fields/rules + `Totals` handling in `domain/billing.rs`, a port method in `application/billing.rs`, implement it in both `MemoryStore` and `FileStore` in `adapters/billing.rs` (including render/parse), then re-export from `public/billing.rs`.
