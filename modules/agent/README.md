# agent
## Purpose
Owns Agent catalogue/version approval, pools, assignments, private sessions, AI provider settings, per-Company quota, assistant ask/view, gateway billing, and supplementary-menu/workspace generation (`modules/agent/server/src/lib.rs`).
## Business owner
`modules/agent` (crate `erpx-agent-server`); the platform-owned Agent evidence audit read stays in `platform_administration`, not here.
## Feature map
Governance `modules/agent/server/src/domain/governance.rs`; providers `…/domain/providers.rs`; quota `…/domain/quota.rs`; gateway `…/domain/gateway.rs`; assistant `…/application/assistant_ask.rs`; transport `…/domain/transport.rs`; owner-write/plan `…/public/plan_execute.rs`; menus/workspace `…/application/supplementary_menu.rs`, `…/application/workspace_generation.rs`.
## Public interfaces
Only `modules/agent/server/src/public/mod.rs` facades (HTTP routers, `Pg*` adapters, application commands, domain rules per feature). Retained callers: `platform/composition/src/agent_ai_transport.rs`, `agent_menu_generation.rs`, `agent_supplementary_menu.rs`, `assistant.rs`, `media_r3.rs`; legacy TS in `modules/agent/ui/src/components/agent-governance-console.tsx`.
## Dependencies
`erpx-platform-shared-server`, `erpx-platform-runtime-server`, `erpx-contracts`, `erpx-workflow-server`, `sqlx` (`modules/agent/server/Cargo.toml`); domain has no HTTP/SQL. Co-located `*.ts` files are the retained legacy specification.
## Business invariants
Trimmed bounded inputs, positive versions, 1–30 sources per version, assignment names exactly one pool or user, lifecycle valid only per record kind (`…/domain/governance.rs`). Record approval requires creator ≠ approver (`assert_independent_review`). Only succeeded+reconciled ERPX-AI usage counts as verified/rated cost; the rest is unverified (`…/domain/gateway.rs`, `…/domain/quota.rs`).
## Transaction boundaries
Application layer never opens a transaction; ports own SQL/commit and the caller owns the transaction (`…/application/governance.rs`, `…/application/gateway.rs`). Quota port owns the `ai-request-budget:<company>` advisory lock and exactly-once ledger finish (`…/application/quota.rs`). Assistant-ask reserves a running turn, generates via port, rechecks source drift, then completes (`…/application/assistant_ask.rs`).
## Relevant tests
Inline fake-port tests in application modules; Cargo targets in `modules/agent/server/Cargo.toml` → `tests/unit/agent/rust-agent-*.test.rs`, `tests/integration/agent/rust-*-postgres.test.rs`, `modules/agent/server/tests/assistant-ask-http.test.rs`, `modules/agent/server/tests/plan-execute-postgres.test.rs` (isolated Postgres via `ERPX_TEST_ADMIN_URL`).
## How to extend
Add the rule in `domain/<feature>.rs`, the command/query behind a port in `application/<feature>.rs`, a `Pg*`/HTTP adapter, export via `public/<feature>.rs`, wire in `platform/composition`, and add a Cargo test target. Authorization is real but split: governance/provider ports call `authorize()` plus `ai.manage`/`records.read`/owner checks; gateway commands check only non-empty actor/reason, so Composition must enforce permission there.
