# Planning handlers census vs Rust

Scope: `modules/planning/server/src/**/*.ts` public handlers (there is no
Next `route.ts` under Planning; the TS files are transport/read adapters over
the native owner routes). `native_lane_36` executive-metric is excluded here
(already done).

| TS handler | Rust owner | Status |
| --- | --- | --- |
| `productionWorkspace` (bounded native workspace client) | `planning_http.rs` GET `/planning/workspace` + `planning_read.rs` | Covered |
| `planningExecutiveEvidenceRow` via `executiveShortage`/`executiveRecommendation` | `native_lane_36` kinds `executive-shortage` / `executive-recommendation` | Covered |
| `createPlanningScenario` / `cancelPlanningScenario` / `reviewPlanningRecommendation` | `planning_command_http.rs` POST scenarios, scenarios/{id}, recommendations/{id} + `scenario.rs` | Covered |
| `saveProductionResource` / `saveProductionResourceCalendar` | `planning_command_http.rs` POST resources, resources/{id}, resources/{id}/calendar + `resources.rs` | Covered |
| `calculateProductionCapacity` | `application/capacity.rs` + `adapters/capacity.rs`, inside scenario calculate | Covered (internal, no route in TS either) |
| `nativePlanningEvidenceSources.searchRows0` | `evidence_http.rs` POST `/planning/evidence/search` + `evidence_postgres.rs` | Covered |
| `readExecutiveMetricProjection` | `native_lane_36` kind `executive-metric` | Excluded (done) |
| `nativePlanningReadAll/First/Guard/Write` kinds (27 reads, 13 guards, 1 write) | `public/read_source.rs` registry (47 plans) served by lane-36 `read-plan`, which executes the registered statement in Rust (`LaneRead::execute_plan`, Pg-backed per Holding) and returns rows/guard value/affected alongside the statement; the TS bridge now consumes the executed rows for reads and the executed affected count for the one write without re-executing. Guards stay caller-unit plans: the Workflow assertion writer embeds the guard predicate in its own `command_assertions` INSERT on the caller's unit, and Rust also evaluates the predicate standalone (value returned, read-only). The version-step UPDATE carries the Company predicate in its registered SQL (`WHERE id=? AND company_id=? AND version=?`); its fence is the Company predicate plus the version CAS, binds are `[Now, RecordId, CompanyId, Version]`, and a foreign Company affects zero rows | Covered (executing; guards caller-unit by design) |
| `productionCommandSources` reads (`scenarios`, `scenario`, `scopedRecommendation`, `comparison`, `resources`, `calendar`) | `native_lane_36` kinds + `postgres.rs` | Covered |
| Attachment facts (`policyPlanningFacts`, `OperationalAttachmentPlanningFacts`, `attachmentServicePlanningFacts`) | `read_source` kinds `attachments.planning-scenario-{descriptor,operational,version-guard,version-step}` via `read-plan` | Covered |
| `manufacturingPlanningPackageObligations` + `lockManufacturingPlanningPackageObligationSources` | was registry SQL only (`package.obligations` plan) | **Added `domain/application/adapters/package_obligations.rs` + `package_obligations_http.rs` POST `/planning/package-obligations`; revision reproduces the TS `sha256(JSON.stringify({companyId,packageVersion,facts}))`, lock executor mirrors `planningPurchaseSourceReadLocks`** |
| `planningPurchaseSourceReadLocks` | `planning_read_tail_sources.rs` lock statements | Covered by the new lock executor above |
| `planningPurchaseSourceReadLocks` TS bridge + `lockAllocatedResource` (`scenarios.ts`) | `planning-read-tail-sources.json` contract (`LOCK TABLE ... IN SHARE MODE`, `SELECT ... FOR UPDATE`) | Remaining caller-unit plans by design: table/row locks only fence the caller's own transaction, so they must execute on that unit; the Rust lock executor above runs the same closed statements inside the obligations transaction |
| `read_source::bind` / `planning_read_tail_sources::render_*` (Rust helpers) | `adapters/read_source.rs`, `adapters/planning_read_tail_sources.rs` | Pure bind/render helpers, not routes: they return the registered SQL and ordered binds for callers that execute on their own unit (composition generic bind, parity harness). Executing routes for the same kinds are lane-36 `read-plan` and the Pg adapters above |
| Text bounds | stored-JSON parsers (`planning_read.rs`), lane-36 plan values, TS bridge validators, domain zod schemas (`reason`/`code`/`name`), executive evidence row schema, workspace stored-row validator (`domain/planning.rs` `text`: at least 1 code point and at most max UTF-8 bytes, the TS `trimmed(1, max)` dual metric), HTTP bodies (`evidence_http.rs`, `package_obligations_http.rs`, `planning_command_http.rs`, lane-36 `read-plan`) | Counted in Unicode scalars (`chars().count()` / `[...value].length` / zod scalar `refine`) except the workspace stored-row validator; HTTP handlers read at most 4x the scalar limit in transport bytes (the maximum UTF-8 bytes per scalar) and then enforce the scalar count on the decoded text, rejecting invalid UTF-8 |
| Full cross-owner `productionWorkspace` aggregate (specifications/orders/products/warehouses/accounting/demand/accounts) | slices owned by Manufacturing/Commerce/Finance/Inventory owners; Planning slices above | Composition-owned, not a Planning handler |

Composition mounting of the new obligations router is out of scope here
(platform/composition untouched); the TS settlement caller still runs the
registered plan on its own locked transaction until composition rewires it.
Next routes were not deleted (none exist under Planning).

Owner-local Pg backends behind the same HTTP traits now also exist in
`adapters/workspace_backend.rs` (`PgPlanningHttpBackend`), `adapters/evidence_backend.rs`
(`PgEvidenceHttpBackend`) and `adapters/command_backend.rs`
(`PgPlanningCommandHttpBackend`, with optional `PlanningReleaseFactory` for review):
each pins the target Company, resolves the current actor through its session port
(deny-by-default) and runs the existing use cases on one serializable Holding
transaction. Composition mounting of these backends (authorizer-backed session
resolvers) remains a lead integration step; the composition backends above stay
the production wiring until then.

Executed-plan coverage: `tests/plan_execute_postgres.test.rs` runs the
lane-36 executor against leased Postgres (allocated-minutes NUMERIC sum,
Company-scoped descriptor isolation, guard true/false, version-step
foreign-Company affected 0, own-Company affected 1 then replay 0,
composite-value rejection).
