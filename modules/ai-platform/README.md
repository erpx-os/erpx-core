# ai-platform
## Purpose
Standalone AI billing attribution: turns usage, eval and provider-statement records into per-extension/provider/provider-class totals in satang, with statement reconciliation (`modules/ai-platform/server/src/billing/public.rs`).
## Business owner
`modules/ai-platform` (crate `erpx-ai-platform-server`), single feature `billing` in `billing/{domain,application,adapters,public}.rs`.
## Feature map
Billing only: `attribute_usage` groups usage+evals; `attribute_reconciled` demotes ERPX-AI records whose flagged sum ≠ statement total (`modules/ai-platform/server/src/billing/domain.rs`).
## Public interfaces
Queries (no store mutation): `attribute_usage`, `attribute_reconciled`, `attribute_tenant`, `attribute_tenant_reconciled`. Commands (validate, then mutate through `BillingStore`): `record_usage`, `record_evals`, `record_statements`. Re-exported types/stores at `modules/ai-platform/server/src/billing/public.rs:1`: `BillingStore`, `MemoryStore`, `FileStore`, `UsageRecord`, `EvalRecord`, `StatementRecord`, `BillingAttribution`, `BillingError`, `Totals`, `ProviderClass`, `ExtensionAttribution`, `ExtensionProviderAttribution`, `ProviderAttribution`, `ProviderClassAttribution`. No in-workspace caller found; retained callers: none.
## Dependencies
Std only — no `[dependencies]` in `modules/ai-platform/server/Cargo.toml`; no HTTP, SQL, or platform crates.
## Business invariants
Bounded non-blank ids (tenant ≤120 chars), amounts `0..=9_007_199_254_740_991` with checked-add overflow → `BillingError::Overflow`, `passed ≤ requests` (`…/billing/domain.rs`). Only `ErpxAi` + succeeded + reconciled counts verified/rated cost; other ERPX-AI cost is `unverified_erpx_cost_satang`; Community/BYOK/Local never count cost.
## Transaction boundaries
None. No actor, permission, or Holding check — `tenant_id` shape is the only gate, so callers must authorize and isolate tenants. `MemoryStore` appends in-process; `FileStore` rewrites all tenants via temp-file + rename per record call (`…/billing/adapters.rs`); no idempotency, so re-recording double-counts.
## Relevant tests
Inline `#[cfg(test)]` only: `modules/ai-platform/server/src/billing/domain.rs`, `…/billing/application.rs`, `…/billing/adapters.rs` (attribution, reconciliation, overflow, file parse/corruption). No `tests/` directory.
## How to extend
Add fields/rules + `Totals` handling in `billing/domain.rs`, a port method in `billing/application.rs`, implement it in both `MemoryStore` and `FileStore` in `billing/adapters.rs` (including render/parse), then re-export from `billing/public.rs`. For a second feature, add a `<feature>/` directory under `modules/ai-platform/server/src/` holding `domain.rs`, `application.rs`, `adapters.rs` and `public.rs`, declare its modules in `<feature>/mod.rs`, register `mod <feature>;` in `lib.rs`, and keep the same layering (domain std-only; application depends only on domain; adapters implement the application port).
