# ai-platform
## Purpose
Standalone AI billing attribution: turns usage, eval and provider-statement records into per-extension/provider/provider-class totals in satang, with statement reconciliation (`modules/ai-platform/server/src/public/billing.rs`).
## Business owner
`modules/ai-platform` (crate `erpx-ai-platform-server`), single feature `billing` in `domain|application|adapters|public/billing.rs`.
## Feature map
Billing only: `attribute_usage` groups usage+evals; `attribute_reconciled` demotes ERPX-AI records whose flagged sum ≠ statement total (`modules/ai-platform/server/src/domain/billing.rs`).
## Public interfaces
Queries (no store mutation): `attribute_usage`, `attribute_reconciled`, `attribute_tenant`, `attribute_tenant_reconciled`. Commands (validate, then mutate through `BillingStore`): `record_usage`, `record_evals`, `record_statements`. Re-exported types/stores at `modules/ai-platform/server/src/public/billing.rs:1`: `BillingStore`, `MemoryStore`, `FileStore`, `UsageRecord`, `EvalRecord`, `StatementRecord`, `BillingAttribution`, `BillingError`, `Totals`, `ProviderClass`, `ExtensionAttribution`, `ExtensionProviderAttribution`, `ProviderAttribution`, `ProviderClassAttribution`. No in-workspace caller found; retained callers: none.
## Dependencies
Std only — no `[dependencies]` in `modules/ai-platform/server/Cargo.toml`; no HTTP, SQL, or platform crates.
## Business invariants
Bounded non-blank ids (tenant ≤120 chars), amounts `0..=9_007_199_254_740_991` with checked-add overflow → `BillingError::Overflow`, `passed ≤ requests` (`…/domain/billing.rs`). Only `ErpxAi` + succeeded + reconciled counts verified/rated cost; other ERPX-AI cost is `unverified_erpx_cost_satang`; Community/BYOK/Local never count cost.
## Transaction boundaries
None. No actor, permission, or Holding check — `tenant_id` shape is the only gate, so callers must authorize and isolate tenants. `MemoryStore` appends in-process; `FileStore` rewrites all tenants via temp-file + rename per record call (`…/adapters/billing.rs`); no idempotency, so re-recording double-counts.
## Relevant tests
Inline `#[cfg(test)]` only: `modules/ai-platform/server/src/domain/billing.rs`, `…/application/billing.rs`, `…/adapters/billing.rs` (attribution, reconciliation, overflow, file parse/corruption). No `tests/` directory.
## How to extend
Add fields/rules + `Totals` handling in `domain/billing.rs`, a port method in `application/billing.rs`, implement it in both `MemoryStore` and `FileStore` in `adapters/billing.rs` (including render/parse), then re-export from `public/billing.rs`. For a second feature, add `<feature>.rs` under each of `domain|application|adapters|public` in `modules/ai-platform/server/src/`, register it in the four matching `mod.rs` files, and keep the same layering (domain std-only; application depends only on domain; adapters implement the application port).
