# CRM route census: retained Next families vs native Rust routes

Owner-local census for `modules/crm/server`. Next families are the route
files actually mounted for CRM (`apps/sales/.../crm/route.ts` delegating to
`modules/sales/ui/src/routes/api/v1/holdings/[holdingSlug]/crm/route.ts`,
plus the `reports/crm-marketing` sibling). No Next route was deleted.

| Next family | Native Rust route(s) | Status |
|---|---|---|
| `GET .../crm?view=guest-history&id=<contact>` | `GET .../crm` (`guest_history_http_router`); SQL `PgGuestHistory` (`CONTACT_SQL`, `STAYS_SQL`) | Covered |
| `GET .../crm` bare (workspace) | Was only `GET .../crm/workspace`; exact path now `GET .../crm` (`crm_route_http_router` → workspace backend, `PgCrmWorkspaceDetail` plans) | Closed by `crm_route_http` |
| `GET .../crm?id=<lead>` (detail) | Was only `GET .../crm/workspace/{lead_id}`; exact path now `GET .../crm?id=` incl. `support=0\|1` | Closed by `crm_route_http` |
| `POST .../crm` identity branch | `POST .../crm/identity/changes` (`accounts_http`) | Covered |
| `POST .../crm` create-lead branch | `POST .../crm/leads` (`leads_intake_http`) | Covered |
| `POST .../crm` lead-change branch | `POST .../crm/leads/{lead_id}/changes`; qualify via `.../qualification/changes` | Covered |
| `POST .../crm` opportunity branch | `POST .../crm/leads/{lead_id}/opportunity/changes` | Covered |
| `POST .../crm` native fence (reassign/disqualify/qualify/reopen, link-quote/negotiate/lose/reopen/win/win-pms) | `POST .../crm/native-command` (+ `command-plan`, `lock-plan`, company-keyed router) | Covered |
| Activity commands from CRM UI (`crm/activities` base) | `POST .../crm/activities`, `POST .../crm/activities/{activity_id}/changes`; reads `GET .../crm/activities`, `.../activities/work` | Covered |
| Pipeline / activities reads | `GET .../crm/leads`, `GET .../crm/activities[/work]` | Covered |
| `GET .../reports/crm-marketing` (`kind` dispatch) | `GET .../reports/crm-marketing` (`crm_marketing_report_router`, empty targets rejected) | Covered in-crate: `read_crm_marketing_report` executor (CRM via `read_sales_report`, marketing via `PgCrmMarketingReport` over `crm_rd_analytics_*` plans); composition backend binding + mount pending |
| Reports sibling | `GET .../reports/sales-crm` (`sales_report_http`) | Covered (Rust-only) |

Other owner-local GET slices with no separate Next file (consumed through
the bridges above): `case-events`, `calendar-lead-facts`,
`collaboration-lead`, `attachment-policy/{account,opportunity}`,
`sales-projection/{opportunity-counts,open-opportunities}` — all covered.

The single exact-path gap was the `GET .../crm` workspace/detail dispatch.
`crm_route_http_router` owns it at the exact path by delegating to the two
existing backend ports, so no SQL was duplicated: guest history still runs
`PgGuestHistory` and workspace/detail still run `PgCrmWorkspaceDetail` over
the `native_read_*_sql` plans. Composition still owns target registration,
session/scope/purchase admission and mounting (outside this crate's scope).
Parity is pinned by `modules/crm/server/tests/crm-route-compat.test.rs`
(`crm_route_compat`) and the `crm_route_http` unit tests.

Composition mounts (platform/composition, outside this crate) still
pending at census time: `crm_marketing_report_router`, the identity
router (`crm_account_command_http_router`) and the lead-intake router
(`crm_lead_intake_http_router`). Their ports and SQL executors
(`read_sales_report`, `PgCrmAccountCreate`/`PgCrmIdentityFamily`,
`PgCrmLeadCommands`) are owner-complete in-crate; only target
registration and backend assembly remain.

The marketing half of the retired `crmAnalytics`/`marketingAnalytics`
application computation is now native-owned in-crate: the CRM half
already lived in `domain::sales_report::report`, and the marketing
candidate/first-touch/last-touch/ROI reduction now lives in
`domain::crm_marketing_analytics::marketing_report` behind the
access-gated `MarketingAnalyticsRepository` port
(`application::crm_marketing_analytics`). Its SQL row families remain
the existing `crm_rd_analytics_*` plans in
`native_read_analytics_sql`; only composition binding of that port to
the plans remains outstanding. The TypeScript stack is retained while
its Next-route consumers remain mounted.
