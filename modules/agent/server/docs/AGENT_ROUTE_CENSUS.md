# Agent route census: retained Next families vs native Rust routes

Owner-local census for `modules/agent/server/src`. The only Next route file
mounted for the Agent owner is the shared assistant route
(`platform/workplace/.../holdings/[holdingSlug]/assistant/route.ts`, re-exported
by every app), delegating to `askAssistant` / `assistantView` in
`adapters/workspace-assistant.ts`. No Next route was deleted. Other Agent
families are consumed through the native private routers below (governance
console, provider settings, quota) rather than a dedicated Next file.

| Next / UI family | Native Rust route(s) | Status |
|---|---|---|
| `GET .../assistant?path=&mode=` (`assistantView`) | `GET .../assistant` (`native_r3_assistant_get::assistant_get_router_for_holdings`); SQL `PgAssistantView` | Covered |
| `POST .../assistant` (`askAssistant`, Idempotency-Key, 24_000-byte cap) | Was only `POST .../assistant/view` (the view read). Exact path now `POST .../assistant` (`assistant_ask_http_router_for_holdings` -> `ask_assistant` application -> `PgAssistantAsk` SQL) | Closed by `assistant_ask` |
| `GET|POST .../assistant/intake` (UI guided intake) | `erpx_operations_server::public::guided_intake` router; Agent side is the SQL port bundle in `guided_intake_ports` (governance context/guards, provider resolve, usage, invocation evidence) bound by composition | Covered (operations-owned HTTP, agent-owned SQL) |
| `GET .../assistant/sources` | `GET .../assistant/sources` (`native_assistant_sources::router_for_holdings`) | Covered |
| `GET .../agents` (governance console read) | `GET .../agents` (`governance_http`, `native_r3_agents_read`, `agents_public_read`) | Covered |
| `POST .../agents` (governance command) | `POST .../agents` (`agent_governance_command_http_router`); SQL `governance_postgres` | Covered |
| `GET .../agents/evidence`, `GET .../agents/evidence/{kind}/{id}` (evidence page/record) | Platform-administration-owned `agent_evidence_http_router` (`erpx_platform_administration_server`); SQL `PgAgentEvidenceRead` there over `ai_invocation_evidence` / private sessions. Agent crate supplies the sibling record read (`agent_evidence_record_read`, `PgAgentWorkspaceRead`) for the read-plan path only | Covered (platform-owned HTTP+SQL; not duplicated in this crate — see `lib.rs`) |
| `GET|POST .../ai-providers[/{*path}]` (incl. `discover`) | `ai_provider_http_router`; SQL `provider_postgres` | Covered |
| `.../agent/ai/quota` | `agent_quota_http_router`; SQL `quota_postgres` | Covered |
| `.../agent/workspace-read`, `.../agent/read-plan` | `workspace_read_http::router_for_holdings`; SQL `workspace_read_postgres` / `native_read_sql`; read-plan executes every registered kind in Rust through `owner_write_router_with_plan_executor` with the tenant-scoped `PgAgentPlanExecutor::scoped` (pool selected by Holding slug, control pool on control targets, unknown slug fails closed; the single-pool `new` executor keeps its legacy selection) (guard expressions evaluate standalone as `SELECT (<guard>)` and the exact statement is still returned for the caller's transaction); the production mount stays lead-owned composition | Covered |
| `.../agent/owner-write`, `.../agent/owner-write-control`, `.../agent/lock-plan` | `owner_write_router` / `owner_write_router_with_plan_executor`; SQL `owner_write_postgres` (incl. `ag_workspace_turn_*`, `ag_provider_usage_insert`, `ag_invocation_evidence_insert`); lock-plan executes through the same plan executor when mounted and always returns the caller-unit statement; pooled lock execution without a caller transaction fails `AGENT_PLAN_EXECUTE_TRANSACTION_REQUIRED`; owner-write turn updates affecting zero rows fail `NOT_FOUND` (missing or wrong-tenant target) or `CONFLICT` (already-final turn) and roll back the receipt/audit/outbox ledger with the caller unit | Covered |
| `/api/v1/platform/billing/ai-gateway[/{*path}]` | `ai_gateway_http_router`; SQL `gateway_postgres` | Covered |

The single exact-path gap was `POST .../assistant`. `assistant_ask_http` owns
it at the exact path by mirroring the retained route's transport fences
(registered Origin, `Idempotency-Key` shape, 24_000-byte cap,
`assistantAskSchema` bounds) and delegating to the `ask_assistant`
application over `PgAssistantAsk`, which reuses the guided-intake SQL ports
(governance context/validate, provider snapshot, rate/quota predicates,
`ag_workspace_turn_insert|ready|failed`, `ag_provider_usage_insert`,
invocation evidence) on the caller's connection. Source derivation and AI
transport remain composition-bound seams, as in the assistant-view read.
Parity is pinned by `modules/agent/server/tests/assistant-ask-http.test.rs`
(`assistant_ask_http`) and the `assistant_ask` domain/application unit tests.
Composition still owns target registration, session/scope admission and
mounting (outside this crate's scope).

Remaining-family verification (post-`assistant_ask`): every row above has a
native router plus owner SQL in this crate, except the intake HTTP (operations)
and evidence HTTP (platform-administration) rows noted as covered elsewhere.
All `ag_*` guard/read/lock/write statement ids used by the retained TS
adapters resolve in `native_read_sql` / `native_lock_sql` /
`owner_write_postgres`; no TS-only id remains. The legacy
`POST .../assistant/view` router (`assistant_view_http`) has no retained Next
consumer and is not the canonical read; the exact-path `GET .../assistant`
above is. Guided-intake port contracts are pinned in this crate by the
`agent_guided_intake_ports` test target; the remaining families are pinned by
their adapter unit tests and the targets in `modules/agent/server/Cargo.toml`
(postgres targets need `ERPX_TEST_ADMIN_URL`, unset in this workspace).
