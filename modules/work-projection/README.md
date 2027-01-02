# work-projection
## Purpose
Cross-owner read projection for Shell/Front: work summary/reports/navigation, calendar, home unread, quick-access, staff, page layouts, daily plan, account switcher, intake review. Entry: `modules/work-projection/server/src/lib.rs`.
## Business owner
Work Projection (shared Shell). Domain in `modules/work-projection/server/src/domain/`, use cases in `modules/work-projection/server/src/application/`, Postgres/HTTP in `modules/work-projection/server/src/adapters/`; UI in `modules/work-projection/ui/src/components/`.
## Feature map
- Work summary/reports/navigation/handover: `domain/work_summary.rs`, `domain/work_reports.rs`, `adapters/work_report_read.rs`, `adapters/work_navigation_read.rs`.
- Calendar read: `domain/calendar/`, `application/calendar/`, `adapters/calendar_read.rs`, `adapters/calendar/`; UI `ui/src/components/calendar/`.
- Quick-access + preferences: `domain/quick_access_preferences.rs`, `adapters/quick_access_preferences.rs`; UI `ui/src/components/quick-access/`.
- Front/Shell: `domain/front_app.rs`, `application/front-app.ts` (retained legacy TS), `adapters/front_catchall_http.rs`, `adapters/product-launcher.ts`; UI `ui/src/components/home/`, `ui/src/components/today/`.
- Daily plan, staff, intake review, account switcher: `adapters/daily_plan.rs`, `adapters/staff_api.rs`, `adapters/work_intake_review_backend.rs`, `adapters/account_switcher_postgres.rs`.
- Owner-write bridge (WP-owned allow-listed kinds; this crate's adapter holds all SQL, executes in caller transaction and writes receipt/audit/outbox — not delegation to owner-module code): `domain/owner_write_registry.rs`, `adapters/owner_write_postgres.rs`.
## Public interfaces
`modules/work-projection/server/src/public/mod.rs` (illustrative, non-exhaustive): `calendar_read*`, `work_report_read*`, `work_navigation_*`, `work_summary_*`, `quick_access_preferences`, `front_*`, `daily_plan`, `staff_*`, `owner_write*`, `home_read_cursor*`, `work_home_unread_http`, `work_intake_review_*`, `handover_snapshot`, `self_service_work`, `page_layouts_*`, `work_snapshot_*`, `work_reports_http`, `identity_selection_preferences`, `workspace_preference`. Callers: `platform/composition/src/work_projection_wave2.rs`, `native_work_summary.rs`, `native_work_reports.rs`, `native_work_snapshot.rs`, `front_catchall.rs`, `native_lane_mounts.rs`.
## Dependencies
Cargo `erpx-work-projection-server` depends on owner servers (`finance`, `field-service`, `collaboration`, `operations`, `identity-access`, `people-payroll`, `commercial`, `files`, etc.), `platform-shared/runtime`, `workflow`, `sqlx`. Reads facts via owner ports; direct Holding writes only via WP-owned `owner_write` adapter (allow-listed kinds, all SQL here, caller transaction).
## Business invariants
Reads are projection-only; owned state is user preferences (quick-access, work-card, page layouts, workspace) plus allow-listed `owner_write` kinds (registry: calendar/page-layout/inbox/daily-plan/quick-access etc., written to Holding tables by WP adapter). Rows filtered by caller context/purchases/capabilities (`work_capabilities.rs`, `work_card_availability.rs`); denied reads return empty/filtered, never leaked rows.
## Transaction boundaries
Reads execute on caller `PgConnection` (`adapters/work_report_read.rs`); no commit. Preference/owner-write adapters take `&mut PgConnection` under caller transaction (`PgTransactionError`); WP adapter writes receipt/audit/outbox in that unit. Composition `work_projection_wave2.rs` builds routers the lead mounts; its owner-write executor opens one transaction and injects `PgOwnerWrite` (no SQL there).
## Relevant tests
Registered in `modules/work-projection/server/Cargo.toml`: `tests/unit/shared.work/rust-work-*.test.rs`, `tests/unit/work_projection/rust-*-http.test.rs`, `rust-work-projection-calendar-*.test.rs`; Postgres: `tests/integration/shared.work/rust-quick-access-preferences-postgres.test.rs`, `rust-work-navigation-postgres.test.rs`, `tests/integration/work_projection/rust-calendar-read-postgres.test.rs`.
## How to extend
Add domain rule + application query + adapter read on caller connection; export via `public/mod.rs`; bind in composition. New writes only as WP-owned allow-listed `owner_write` kinds (registry entry + adapter SQL here, receipt/audit/outbox in caller transaction) — not delegation to owner-module code and no ad-hoc business writes outside that bridge. Retained legacy TS in `application/*.ts`/`adapters/*.ts` stays until its Rust slice is wired.
