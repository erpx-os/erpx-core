# Benefits route census: retained TS families vs native Rust routes

Owner-local census for `modules/benefits/server`. Next families are the
retired `benefits/route.ts` GET/POST dispatch (deleted at cutover; the dev
proxy in `scripts/local/native-api-paths.json` still routes the `benefits`
prefix, including `GET ?id=`, to the native owner) plus the retained TS
client/bridge callers under `modules/benefits`. No Next route was deleted
by this change; SQL stays in `PgBenefitsWorkspaceRead` / `PgBenefitsCommand`
and the `native_owner_read_sql` / `native_benefit_lock_sql` registries.

| TS family | Native Rust route(s) | Status |
|---|---|---|
| `GET .../benefits` bare (workspace, optional personal header) | `GET .../benefits` (`benefits_workspace_http_router` → workspace backend) | Covered |
| `GET .../benefits?id=<election>` (retired Next dispatch) | Was rejected as malformed query; exact-path `?id=` now dispatches to the detail backend in `workspace_http` | Closed by `?id=` dispatch |
| `GET .../benefits/{id}` (native workspace client detail) | `GET .../benefits/{id}` (same router, query-free) | Covered |
| `POST .../benefits` (browser command, `Idempotency-Key`) | `POST .../benefits` (`benefits_command_http_router`) | Covered |
| `POST .../benefits/command-plan` (owner read/lock/write/ENG plans) | `POST .../benefits/command-plan` (same router; 169 TS kinds verified registered; with a plan executor mounted (`PgBenefitsPlanExecutor` per Holding pool behind `PlanDispatch`, via `benefits_command_http_router_for_holdings`), only the 115 registered reads/guards + 48 ENG reads execute server-side and return `rows` (`command_plan_executes` in `benefits_plan_execute`). Locks, writes, the 48 direct `scope_fragment` kinds, their 48 ENG templates, and structured `sourceScope` plans stay plan-only at this HTTP layer: locks and writes execute on the caller's own unit under its scope locks/guards (the write binds carry no Company scope, so server-side execution would bypass tenant checks and double-execute through the TS caller-unit bridge), and fragments are predicate text the caller splices into its own statement, not standalone statements. The executor port itself (`execute_plan_statement` / `PgBenefitsPlanExecutor`) still executes locks and writes on a caller-supplied connection) | Covered in owner (per-Holding executor dispatch ready; composition mount adoption pending) |
| `GET .../benefits/payroll-inputs` (lane-32 client) | `GET .../benefits/payroll-inputs` (`native_lane_32::router_for_holdings`) | Covered |
| `GET .../benefits/settlement-events` (settlement client) | `GET .../benefits/settlement-events` (`native_settlement_events::router_for_holdings`) | Covered |
| `POST .../benefits/executive-evidence/{search,open}` (platform native SDK) | `POST .../benefits/executive-evidence/{action}` (`benefits_executive_evidence_http_router`) | Covered |

Internal caller-unit families (`benefitWork`, attachment/record purchase
scopes, executive metric projections, package obligations) are not HTTP
routes: they execute Rust-planned statements on the caller's transaction
via `command-plan` kinds, all registered. Composition still owns target
registration, session/scope/purchase admission and mounting.

Parity is pinned by `modules/benefits/server/tests/benefits-route-compat.test.rs`
(`benefits_route_compat`) over real HTTP for every family above: workspace and
detail dispatch, command (origin and `Idempotency-Key` fail-closed) and
command-plan, payroll-inputs and settlement-events (required context headers),
and executive-evidence `search`/`open`. Census result: no retained TS handler
family lacks a native Rust route; the 166 TS plan kinds all resolve in the
Rust read/lock/write/ENG registries.
