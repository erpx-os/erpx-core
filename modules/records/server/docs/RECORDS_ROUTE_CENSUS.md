# Records route census vs Rust

Census method: `server-only` TS adapters in `modules/records/**` (excluding
`request_preview*` and `request_administration*`, already done) checked for
SQL literals, `records_*` plan kinds, and `/api/v1/...` fetch paths against
the Rust crate in `modules/records/server`. No TS SQL literal remains in
scope: every `records_*` kind used by TS resolves in
`native_records_read_sql.rs` / `native_records_guard_sql.rs` /
`caller_unit_plans.rs`, and every fetch path resolves to a Rust owner below.

| Route family | Methods | Rust owner | Status |
| --- | --- | --- | --- |
| `/api/v1/holdings/{slug}/records/command-plan` | POST | `record_registry_http.rs` + `native_records_read_sql.rs` / `native_records_guard_sql.rs` | Covered |
| `/api/v1/holdings/{slug}/records/native-command`, companies variant | POST | `native_command_http.rs` + `native_command_sql.rs` | Covered |
| `/api/v1/holdings/{slug}/records/native-lane-35/work-report` | POST | `native_lane_35/http.rs` + `postgres.rs` | Covered |
| `/api/v1/holdings/{slug}/records/native-lane-35/attachment-owner-scope` | POST | `native_lane_35/owner_scope.rs` | Covered |
| `/api/v1/holdings/{slug}/records/department-override-pending-requests` | POST | `native_department_override_read/` (domain/application/postgres/http) | Covered |
| `/api/v1/holdings/{slug}/records/{module}/{record}` and `/detail` | GET/POST | `record_context_http.rs`, `record_details_http.rs` | Covered |
| `/api/v1/holdings/{slug}/records/native-search` | POST | `record_search_http.rs` | Covered |
| `/api/v1/holdings/{slug}/requests/{id}/override` | POST | SQL+handler were composition-only (`records_override.rs`); **added owner-local `native_employee_request_override_read/`** (projection-scoped sqlx row read, `canOverride` step predicate, `StaffOverrideCheck` port bound by default to the owner PostgreSQL check delegating to the Workflow staff-override port; composition may inject its own check via `with_staff_check`) | Added |
| `/api/v1/holdings/{slug}/work/intake` | GET | `request_page_http.rs` router existed with only test backends; **added `application/request_page.rs` (`RequestPageApplication` over `ActorPort`/`StaffScopePort`/`RequestPageRepository`), `adapters/request_page.rs` (`PgRequestPageRepository`: company-bound organization nodes + Commerce currency reads; `PgStaffScope`: exactly-one active-engagement staff scope with `STAFF_LINK_REQUIRED` gate and service-workspace containment) and pool-based `router_for_holdings` in `request_page_http.rs`**; composition still supplies the session `ActorPort` and mounts the router | Added |
| `/api/v1/holdings/{slug}/requests`, `/{id}`, `/{id}/actions`, `/{id}/detail` | GET/POST/PUT | Composition ingress (`records_requests_http.rs`, backend trait); SQL in this crate (`native_command_sql.rs`, command-plan kinds); employee-request access route derivations bound records-locally in `adapters/request_access.rs` (`PgEmployeeRequestAccessPorts` over Identity/Organization/People plan SQL) | Covered (composition ingress; IMPL-RECORDS-04 closes the former route-unbound refusal in-crate) |
| `/api/v1/holdings/{slug}/requests/{id}/ai` | GET/POST | Composition service (authority + command ledger); drain/quota SQL in this crate (`request_ai_drain_*`, `assistant_quota_sql.rs`) | Covered (composition service, unchanged) |
| Maintenance/assets/field-service source reads (in `source-record-policy.ts`) | GET | Owning crates' Rust routes, not Records SQL | Covered (external owners) |

TS bridges in `adapters/*.ts` and `ui/src/adapters/server/*.ts` are
transport-only clients of the Rust routes above and emit no SQL. Next routes
were not touched. Composition mounting of the new owner router is out of
scope here (platform/composition untouched); the retained composition
override ingress keeps serving the TS client until composition binds the
owner router. The owner reader binds `PgStaffOverrideCheck` by default, so
an actor-supplied verdict no longer fails unavailable on the owner router.
