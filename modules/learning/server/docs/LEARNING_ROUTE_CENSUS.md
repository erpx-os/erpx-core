# Learning route census: retained Next families vs native Rust routes

Owner-local census for `modules/learning/server`. Next families are the
route files actually mounted for Learning (`apps/learn/.../learning/route.ts`
delegating to `products/learn/ui/src/routes/api/v1/holdings/[holdingSlug]/learning/route.ts`,
whose GET/POST dispatch is translated by `native-learning-command.ts` onto
the native subpath client). No Next route was deleted.

| Next family | Native Rust route(s) | Status |
|---|---|---|
| `GET .../learning` bare (workspace) | Was only `GET .../learning/workspace`; exact path now `GET .../learning` (`learning_http_router` → `Workspace`, SQL `PgLearning`/`learning_workspace`) | Closed by exact-path dispatch |
| `GET .../learning?id=<assignment>` (detail) | Was only `GET .../learning/assignments/{assignment_id}`; exact path now `?id=` incl. `personal` superset | Closed by exact-path dispatch |
| `POST .../learning` `entity=course`, no `id` (create) | `POST .../learning/courses` (`CreateCourse`); exact path now translates the browser body in `exact_command` | Covered + exact dispatch |
| `POST .../learning` `entity=course` + `id`/`action` | `POST .../learning/courses/{course_id}` (`ChangeCourse`) | Covered + exact dispatch |
| `POST .../learning` `entity=certificate` + `id` (revoke) | `POST .../learning/certificates/{certificate_id}/revoke` (`RevokeCertificate`) | Covered + exact dispatch |
| `POST .../learning` assignment create (no `id`) | `POST .../learning/assignments` (`CreateAssignment`) | Covered + exact dispatch |
| `POST .../learning` assignment change (`start`/`complete`/`waive`/`cancel`) | `POST .../learning/assignments/{assignment_id}` (`ChangeAssignment`); `attachmentSetIds` now carried into the command for `complete`/`waive` (backend binds through the Files evidence port or fail-closed `LEARNING_EVIDENCE_PORT_REQUIRED`; `start`/`cancel` with ids are refused by domain validation) | Covered + exact dispatch + full payload |
| Eligibility facts (Benefits/platform callers) | `GET .../learning/eligibility/{person_id}?code=&effectiveDate=` (`EligibilityFacts`) | Covered |
| Executive metric (platform native SDK) | `POST .../learning/executive-metric` (`ExecutiveMetric`); evidence detail/search `POST .../learning/evidence-detail`, `.../evidence-search` (`native_lane_31`) | Covered |
| Benefit consumption (Benefits elections) | `POST .../learning/benefits/consumption` (`ConsumeBenefit`, `PgBenefitLearning`) | Covered |
| `GET|POST .../people/learning-worker-startup/**` | Owned by `people-payroll` (its route imports that owner); no Learning route family | Out of owner scope |

Internal caller-unit families (`learningPurchaseControls`/`requireLearningPurchasedRead`,
record-read scope, attachment purchase/read/sensitive facts, people-evaluation
facts, package obligations, benefit-source facts, metric history/source) are
not HTTP routes: their SQL statements are registered in `native_plan_sql`
(`LEARNING_RD_*`/`LEARNING_LOCK_*`/`LEARNING_GUARD_*` kinds) and executed by
callers on their own transaction. The `command-plan` route also executes
every registered kind in Rust when composition mounts
`PgLearningPlanExecutor` (`learning_http_router_with_plan_executor`), returning
the executed `rows` alongside the exact `statements` payload: reads and
guards return row sets (`allowed` for guards), locks run inside a
transaction and return `locked`, version-step writes run inside a
transaction and return `affected` (`0` affected is `404 NOT_FOUND` with
rollback, preserving CAS/not-found semantics), and the `sourceScope`
fragment executes as a surface probe over `workspace_records` /
`staff_notifications` (inbox `e` columns aliased from `staff_notifications`).
Unknown Holding targets refuse with `404` before any execution. The
synchronous TS lock/guard/write builders (`nativeLearningLock`/
`nativeLearningGuard`/`nativeLearningWrite`) stay statement builders:
cross-owner TS consumers batch them on a caller-open unit whose transaction
scope, lock order and assertion key they own, so executing them on a
separate Rust connection would lose that atomicity; the route execution is
the standalone direct-consumer path. The two `learning_segment_*_built`
templates are not executable kinds: the Rust scheduled planners splice them
into the `learning_rd_*_scheduled_built_*` kinds. Without a mounted
`PgLearningPlanExecutor` the route stays statement-only, so composition
must mount the executor for execution. All text bounds in this owner count
Unicode scalars; HTTP `content-length` and streamed response byte counts
are transport sizes, not text bounds. Composition still owns target registration,
session/scope and mounting; root-read purchase preflight is fused in the
owner reads (below) and command purchase admission stays backend-side.

Workspace/detail root reads now fuse the retained purchase controls
owner-locally (`learning_workspace`/`learning_detail` over `PgLearning`):
disabled mode omits `purchases` and redacts nothing; shadow/enforced run
the `records.read` current-assignment probe (`LEARNING_ACCESS_CHANGED`),
share one Commercial purchase snapshot across the five capabilities, refuse
without `learn.assignments` history (`PACKAGE_REQUIRED`), and project
exactly like the retained TS page readers (courses/people/history/result
fields/handoff/certificate gated per capability, controls under
`purchases`). Command-route purchase admission stays with composition.

The exact POST dispatch id mirrors the retained bridge `optionalString`:
only a JSON string counts as an id (absent/null/non-string ids take the
create branch), and a string id the subpath handlers would refuse is
`404 NOT_FOUND` here as well.

The exact-path gap was only the `GET|POST .../learning` dispatch itself.
`learning_http_router` now owns it by translating the browser body into the
existing `LearningHttpCommand` variants and delegating to the same backend,
so no SQL was duplicated: workspace/detail still run `PgLearning`, commands
still run the owner command repository, and workspace/detail purchase
preflight is fused in those owner reads (see above). Parity is pinned by
`modules/learning/server/tests/learning-route-compat.test.rs`
(`learning_route_compat`) over real HTTP.
