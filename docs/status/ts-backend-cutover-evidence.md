# TypeScript backend API cutover evidence

Source: `3ab50d548d96df27c54268da04c6a0d0a6c89bb4` (HEAD at refresh; counted from this Git tree).
Evidence ledger: this file is committed on `origin/codex/rust-backend-migration`.

This record separates **Next API route retirement** from **TypeScript SQL execution retirement**. Both are required for G5; neither substitutes for the other.

## Tracked Next API route files

Counted from Git trees, not the working tree:

| Surface | `90c79de52` baseline | current | delta |
| --- | ---: | ---: | ---: |
| `apps/*/src/app/api/**/route.ts` | 1,044 | 695 | **-349** |
| `platform/workplace/src/routes/api/**/route.ts` | 72 | 60 | **-12** |
| `products/*/ui/src/routes/api/**/route.ts` | 78 | 58 | **-20** |
| **Total** | **1,194** | **813** | **-381** |

Per-app counts below are the pre-refresh snapshot; totals above are refreshed at the source SHA. The shared-handler register (`next-api-route-retirement.json`, 2026-12-02) is stale and needs a full reclassification wave before its class counts are cited again.

| App | baseline | current | delta |
| --- | ---: | ---: | ---: |
| compat | 176 | 155 | -21 |
| launcher | 78 | 66 | -12 |
| admin | 70 | 59 | -11 |
| people | 64 | 56 | -8 |
| sales | 56 | 48 | -8 |
| supply | 56 | 48 | -8 |
| finance | 55 | 47 | -8 |
| assets | 50 | 43 | -7 |
| manufacturing | 49 | 42 | -7 |
| projects | 49 | 41 | -8 |
| learn | 48 | 41 | -7 |
| recruit | 47 | 40 | -7 |
| legal | 46 | 39 | -7 |
| service | 45 | 38 | -7 |
| support | 45 | 38 | -7 |
| pms | 37 | 33 | -4 |
| pos | 34 | 30 | -4 |
| account | 13 | 10 | -3 |
| portal | 10 | 9 | -1 |

## Shared handler deletion register

`docs/status/next-api-route-retirement.json` tracks the 250 shared/package handlers:

| Class | Count |
| --- | ---: |
| retired | 60 |
| remaining | 190 |
| R1-native | 0 |
| R2-native-exec | 7 |
| R3-ts-read | 160 |
| R4-transport | 0 |
| R5-provider | 23 |
| deleteReady | 0 |

The register was reconciled at `440f4ad65`: 13 additional handlers whose shared handler and every app re-export are absent at HEAD are now marked `retired`. The Git-tree numbers above remain the independent route-retirement measure.

## Representative cutovers

| Commit | Next routes removed | Rust owner replacement | Mount / verification |
| --- | ---: | --- | --- |
| `a49d527ed` People Public Directory | 16 | `HoldingDirectoryBackend` + `composed_directory_router` (`modules/people-payroll/server/src/adapters/holding_directory`, `platform/composition/src/people_payroll.rs`) | `platform/composition/src/private_development_api.rs:3505,3565`; signed integration 14/14 |
| `c3f1d5afd` Leave Calendar | 4 | `LeaveCalendarHttpBackend` + `composed_calendar_router` (`native_leave_calendar`) | `platform/composition/src/private_development_api.rs:3508,3551`; gateway `leave/calendar` direct read |
| `d5acfe173` Social follow/reaction | 6 | native Social command (`social.post.follow`, `social.topic.follow`) | `collaboration.rust-social-postgres` 18/18; supervisor 17/17 |
| `069fd4ea9` Supplier bill policy | 3 | `supplier_bill_policy_http` / `supplier_bill_policy_read` | Procurement native command suite 10/10 |
| `3b6461c45` Account Security | 3 | `account_security_http` (`/api/v1/account/security`) | Account security PostgreSQL 11/11 |
| `2059e413b` Portal ticket acknowledgement | 3 | Customer 360 native ticket/acknowledgement read | Portal transport and gateway probes |
| `39fedb764` People Workspace / Move directory | 0 | native People directory reads | legacy People Workspace/Move SQL removed |
| `440f4ad65` Finance Stock Transit oracle | 0 | native Stock Transit owner reads | TypeScript Finance SQL used only by the oracle removed |
| `e080a0c2f` Sales customer review counts | 1 | Sale review counts selected Company, branch and department from signed authority | Full composed PostgreSQL 1/1; registered gateway and transport 38/38 |
| `00eeb0468` Finance root GET | 2 | Signed Finance root aggregate with legacy report wire shape; one shared UI route also removed | Leased PostgreSQL 4/4; registered gateway and Finance unit tests 148/148 |
| `e0ad342d7` Agent governance root | 3 | Signed Agent workspace, dedicated evidence owner, idempotent commands; obsolete command bridge also removed | Composed and owner PostgreSQL 4/4; registered gateway 17/17 |
| `12469a314` Staff Work | 4 | Signed Holding/Company Staff Work workspace and commands via Axum | Dev and compiled gateway, leased PostgreSQL creation/replay, browser envelope and private reroute denial |
| `43aafbd34` Admin Branding | 3 | Signed Axum Branding workspace/commands and restricted internal alias. Three unused TypeScript bridges also removed | Leased PostgreSQL GET/HEAD and three PATCH targets with scope, validation and replay; gateway, route absence and live anonymous parity |
| `d7d43f5c7` Admin customer Billing forecast | 3 | Signed Admin authority and in-process Rust Billing control read for the selected customer Holding | Mounted PostgreSQL authority and forecast results, gateway and route-absence checks |
| `683f8509b` Admin operations provision | 3 | Signed Admin provision projection and command on the canonical Holding host | Mounted PostgreSQL authority and replay tests, gateway test and route-absence checks |
| `e9cc8260d` Files attachment withdrawal | 18 | Signed same-transaction Rust dispatcher for Generic Files, Field, Finance Journal and Finance Payment | Leased PostgreSQL real withdrawals and replay; registered gateway and retain-bind unit suites |
| `3b663bc77` + `113dff0f6` Finance reporting reads | 0 | `finance_rd_report_chart`, `_chart_exists`, `_existing_closing`, `_period` | Finance owner SQL 1075 -> 1071 |

The deleted paths are absent at HEAD; for example:

```bash
test ! -e 'platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/people-public-directory/route.ts'
test ! -e 'platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/leave/calendar/route.ts'
test ! -e 'products/apps/ui/src/routes/api/v1/holdings/[holdingSlug]/posts/[id]/follow/route.ts'
```

## Execution KPI (separate from route count)

```text
bun scripts/testing/ts-execution-kpi.ts
executeCommand + nativeExecuteCommand call sites = 0
```

Strict SQL execution audit on the clean pushed source:

```text
bun scripts/testing/ts-sql-execution-audit.ts --check
TS_SQL_EXECUTION_AUDIT:4400
```

The route inventory is **166 files lower** and the strict SQL audit has dropped from 4,448 to **4,392**. The latest Git-tree comparisons remove three unused Finance Customer Authority readers at `5881400ca` and three readers for Field Service pickers and PMS report balances at `6965e428f`. Earlier reductions include the Legal portal witness and Finance Parts lock. All six current deletions remove owner SQL whose callers had already moved to Rust. `audit.runtime` and `integration.final` still require verified global retirement.

## Commands used

```bash
git ls-tree -r --name-only 90c79de52 | grep -E '^(apps/[^/]+/src/app/api|platform/workplace/src/routes/api|products/[^/]+/ui/src/routes/api)/.*route\.ts$' | wc -l
git ls-tree -r --name-only HEAD | grep -E '^(apps/[^/]+/src/app/api|platform/workplace/src/routes/api|products/[^/]+/ui/src/routes/api)/.*route\.ts$' | wc -l
git log --oneline --diff-filter=D --name-only HEAD -- 'apps/*/src/app/api/**/route.ts' 'platform/workplace/src/routes/api/**/route.ts' 'products/*/ui/src/routes/api/**/route.ts'
bun scripts/testing/ts-execution-kpi.ts
bun scripts/testing/ts-sql-execution-audit.ts --check
```
