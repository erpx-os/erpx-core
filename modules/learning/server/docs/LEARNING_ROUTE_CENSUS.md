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
| `POST .../learning` assignment change (`start`/`complete`/`waive`/`cancel`) | `POST .../learning/assignments/{assignment_id}` (`ChangeAssignment`); non-empty `attachmentSetIds` on `complete` still refused at this ingress (`LEARNING_ATTACHMENTS_UNAVAILABLE`, mirroring the retained bridge) | Covered + exact dispatch |
| Eligibility facts (Benefits/platform callers) | `GET .../learning/eligibility/{person_id}?code=&effectiveDate=` (`EligibilityFacts`) | Covered |
| Executive metric (platform native SDK) | `POST .../learning/executive-metric` (`ExecutiveMetric`); evidence detail/search `POST .../learning/evidence-detail`, `.../evidence-search` (`native_lane_31`) | Covered |
| Benefit consumption (Benefits elections) | `POST .../learning/benefits/consumption` (`ConsumeBenefit`, `PgBenefitLearning`) | Covered |
| `GET|POST .../people/learning-worker-startup/**` | Owned by `people-payroll` (its route imports that owner); no Learning route family | Out of owner scope |

Internal caller-unit families (`learningPurchaseControls`/`requireLearningPurchasedRead`,
record-read scope, attachment purchase/read/sensitive facts, people-evaluation
facts, package obligations, benefit-source facts, metric history/source) are
not HTTP routes: their SQL statements are registered in `native_plan_sql`
(`LEARNING_RD_*`/`LEARNING_LOCK_*`/`LEARNING_GUARD_*` kinds) and executed by
callers on their own transaction. The `command-plan` route now also executes
registered `learning_rd_*` reads in Rust when composition mounts
`PgLearningPlanExecutor` (`learning_http_router_with_plan_executor`), returning
the executed `rows` alongside the exact `statements` payload; lock, guard and
write kinds and the `sourceScope` fragment stay statement-only for the
caller's unit, and unknown Holding targets refuse with `404` before any
execution. Composition still owns target registration,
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
