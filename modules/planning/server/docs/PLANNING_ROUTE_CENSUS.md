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
| `nativePlanningReadAll/First/Guard/Write` kinds (27 reads, 13 guards, 1 write) | `public/read_source.rs` registry (47 plans) served by lane-36 `read-plan`, which now executes the registered statement in Rust (`LaneRead::execute_plan`, Pg-backed per Holding) and returns rows/guard value/affected alongside the statement; TS execution on the caller unit remains only until the lead retires the bridge | Covered (executing) |
| `productionCommandSources` reads (`scenarios`, `scenario`, `scopedRecommendation`, `comparison`, `resources`, `calendar`) | `native_lane_36` kinds + `postgres.rs` | Covered |
| Attachment facts (`policyPlanningFacts`, `OperationalAttachmentPlanningFacts`, `attachmentServicePlanningFacts`) | `read_source` kinds `attachments.planning-scenario-{descriptor,operational,version-guard,version-step}` via `read-plan` | Covered |
| `manufacturingPlanningPackageObligations` + `lockManufacturingPlanningPackageObligationSources` | was registry SQL only (`package.obligations` plan) | **Added `domain/application/adapters/package_obligations.rs` + `package_obligations_http.rs` POST `/planning/package-obligations`; revision reproduces the TS `sha256(JSON.stringify({companyId,packageVersion,facts}))`, lock executor mirrors `planningPurchaseSourceReadLocks`** |
| `planningPurchaseSourceReadLocks` | `planning_read_tail_sources.rs` lock statements | Covered by the new lock executor above |
| Full cross-owner `productionWorkspace` aggregate (specifications/orders/products/warehouses/accounting/demand/accounts) | slices owned by Manufacturing/Commerce/Finance/Inventory owners; Planning slices above | Composition-owned, not a Planning handler |

Composition mounting of the new obligations router is out of scope here
(platform/composition untouched); the TS settlement caller still runs the
registered plan on its own locked transaction until composition rewires it.
Next routes were not deleted (none exist under Planning).
