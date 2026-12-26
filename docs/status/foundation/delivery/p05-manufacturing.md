# P05-MANUFACTURING scope

Scope definition for `P05-MANUFACTURING-01` on `codex/erpx-dioxus-foundation` (queue baseline `d1f9fee6ee`, checkout HEAD `032d25f17f` at discovery). The [queue](../queue.json) tracks `P05-MANUFACTURING-01` through `-05` as `planned`. This document defines scope only; it cites no Dioxus code, because none exists for Manufacturing or Planning yet (no `dioxus` reference under `modules/manufacturing/`, `modules/planning/`, or `apps/manufacturing/src/` at discovery). Every journey below traces to a legacy intent row with `owner=manufacturing` in [sales.csv](../intents/sales.csv) (272 rows total, 31 manufacturing rows) and to a Next.js file read in this checkout.

There is no dedicated manufacturing intent CSV. `docs/status/foundation/intents/` holds `account.csv`, `finance.csv`, `it.csv`, `people.csv`, `pms.csv`, `pos.csv`, and `sales.csv` only; the manufacturing family is the `owner=manufacturing` slice of `sales.csv`. The other six files contain zero manufacturing-owner rows (verified by owner count in §6).

GOAL.md delivery sequence, P05 row: run all registered product families in parallel where independent; for each family complete its five tasks in order from scope through standalone use, Shell integration, correctness and release review; trace real user journeys to legacy intent, test allowed and denied roles and verify data round trips; a scaffold or screenshot alone cannot close a product.

## 1. Family-to-owner mapping

The family spans two backend owners. [production-plan.md](../../../production-plan.md) S08 ("Production planning", owners `planning` + `manufacturing`) and the product-shell note ("Manufacturing contains Manufacturing/Planning") define the pairing; there is no separate `P05-PLANNING` queue family.

| Layer | Path | Role |
| --- | --- | --- |
| App | `apps/manufacturing/` (`@erpx/app-manufacturing`) | Next.js app shell. Entry re-exports: `src/app/page.tsx` → `@erpx/platform-workplace/entries/workspace`, `login/page.tsx` → workplace login, `layout.tsx` → workplace layout, `holdings/[holdingSlug]/layout.tsx` → workplace holding layout, `launch/route.ts` → workplace launch (`GET, POST`), `account/continue/route.ts` → `@erpx/work-projection-server/public/account-switcher`. Holding production routes are thin re-exports of `@erpx/manufacturing-ui/routes/holdings/[holdingSlug]/production/...`. 27 `page.tsx` files, 2 `route.ts` files (`launch`, `account/continue`). |
| Owner UI (manufacturing + planning screens) | `modules/manufacturing/ui/` (`@erpx/manufacturing-ui`) | Canonical routes: `modules/manufacturing/ui/src/routes/holdings/[holdingSlug]/production/...` (22 `page.tsx`: production home, manufacturing list/detail/section, specification records, settings incl. posting and initial-stock, planning list and scenario records, plus `@record/` drawer mirrors). Exports in `package.json` also name two API routes (`production/initial-physical-stock/[[...path]]`, `production/posting-setup/[...path]`), but the directories under `src/routes/api/v1/holdings/[holdingSlug]/production/` are empty at discovery — no `route.ts` exists there or under `apps/manufacturing/src/app/api/` (see Gaps). 9 components under `src/components/` (`production-console`, `posting-setup`, `posting-preparation`, `existing-posting-setup`, `planning-recommendation-reviews`, `draft-boundary`, `use-order-command`, `use-production-command`, `production-messages-context`) and 10 lib modules (order/planning-review/posting command clients over `@erpx/work-projection-ui/lib/work-fetch`). |
| Planning UI | *(inside manufacturing-ui)* | There is no `modules/planning/ui/`; `modules/planning/` contains `server/` only. Planning screens live in `@erpx/manufacturing-ui` (`native-planning-workspace*.ts` public adapters, `native-planning-types.ts`, planning routes above) and the Planning presenter below. `-02` must not assume a separate planning UI package. |
| Owner server: manufacturing | `modules/manufacturing/server/` (`@erpx/manufacturing-server`, crate `erpx-manufacturing-server`, root workspace member) | `src/adapters/` (51 TS files, 91 Rust files under `src/`; `lib.rs` exposes `adapters`, `application`, `domain`, `public`). Public entry `src/public/production.ts` re-exports `productionWorkspace` from `@erpx/planning-server/public/scenarios` and `productionDetail` / `changeManufacturingOrder` / `manufacturingWork` from `adapters/production`. Rust command/read slices include `production_order_command_*`, `bom_*`, `specification`, `lots`, `planning_*`, posting-setup/prerequisite HTTP+Postgres adapters. |
| Owner server: planning | `modules/planning/server/` (`@erpx/planning-server`, crate `erpx-planning-server`, root workspace member) | 26 TS files, 46 Rust files under `src/`. `src/lib.rs` documents native slices: scenario workspace read, calculate with persisted allocations, cancel, recommendation approve/reject with version/CAS guards, replay, receipts, audit and outbox; production resource and calendar-override commands; Manufacturing package-obligation snapshot. Planning releases Manufacturing orders only through the `ManufacturingRelease` port ("Planning never writes a Manufacturing-owned row"). |
| Presenters (shared workplace) | `platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/manufacturing/` and `.../_presenters/planning/` | 3 `screen.tsx` files total: `manufacturing/screen.tsx` (list; imports `productionWorkspace`, `ProductionConsole`, `ownedManufacturingBom`, `requireWorkContext`/`publicScope`), `manufacturing/[id]/screen.tsx` (detail; `productionDetail`, order actor `{userId, companyId, assignmentId, branchId, departmentId}`, `records.read`/`records.write` gates for attachments), `planning/screen.tsx` (list; `productionWorkspace(a, "planning")` overlaid with native `ownedPlanningWorkspace` scenarios). |
| Workplace API stub | `platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/` | No `production/`, `manufacturing/`, or `planning/` directory exists (siblings are `attachments`, `commerce`, `companies`, `finance`, `hospitality`, `media-publications`, `overtime-requests`, `people`, `record-details`, `requests`, `self-service`, `staff-tasks`, `stock-counts`, `work`). Manufacturing reads flow server-side through presenters; manufacturing commands flow through the generic work-projection `workFetch` transport (see J10 note and Gaps). Verify the live mount before `-02`. |
| Product assembly | *(none)* | There is no `products/manufacturing/` (and no planning product). `products/` holds `account`, `admin`, `apps`, `booking`, `forms`, `learn`, `legal-portal`, `people`, `portal`, `recruit`, `service`, `supply` only. Assembly today is `apps/manufacturing` + `modules/manufacturing/ui` routes + workplace presenters. `-02`/`-03` must create or explicitly waive a product assembly entry; do not assume one exists. |
| Contracts | owner `public/` modules only | There is no `contracts/next/` directory (`contracts/` holds only `modules/` and `plugins/`), and `platform/contracts/src/` contains no manufacturing/planning/production generated contract (grep empty at discovery). The contract surface is the owner public TS/Rust modules above plus `modules/manufacturing/ui/src/lib/native-manufacturing-types.ts` and `native-planning-types.ts`. Recorded as a gap, not guessed. |
| Cross-owner | `modules/inventory/`, `modules/finance/`, `modules/commerce/`, `modules/records/`, `modules/files/` (consumers and producers) | Initial-stock screens are Inventory-owned (see J16); posting settings consume Finance prerequisites and Commerce existing-posting (J15); attachment panels target `production_run` records (J10). Full importer list in §4. |

## 2. User-journey inventory

Counts from `docs/status/foundation/intents/sales.csv` manufacturing slice (31 rows): 23 holding-data intents and 8 entry/shell intents. Holding-data permissions split into three tiers: 16 rows `signed-in member of the target holding authorised for production and manufacturing`, 4 rows `... authorised to administer manufacturing initial-stock settings`, 2 rows `... authorised to administer manufacturing posting settings`, and 1 row `... authorised to administer manufacturing settings` (16 + 4 + 2 + 1 = 23). The 8 entry/shell rows use anonymous, any-visitor-shell, workspace-member, work-role, account-continue, and launch permissions. Allow means the authorized holding member sees only that holding's data; deny means signed-out, unauthorized, or wrong-holding users see no Manufacturing/Planning data; failure means missing record/section shows not-found or an error and changes nothing, or list load failure shows an error and changes nothing. Record rows repeat one record noun across presentation variants — full page, drawer/record pane, and full page/drawer at a requested record section — so the 17 principal journeys below group those variants (31 rows = J01–J17 as listed).

| # | Journey | Legacy intent source ([sales.csv](../intents/sales.csv), `owner=manufacturing`) | Current Next.js implementation |
| --- | --- | --- | --- |
| J01 | Sign-in form; anonymous visitor authenticates into the Manufacturing app host; already signed-in users are redirected onward | `T-0fdc22eca2df` | `apps/manufacturing/src/app/login/page.tsx` → `@erpx/platform-workplace/routes/login/page` |
| J02 | Continue signed-in user after account-switcher handoff into the chosen workspace | `T-8bfebe0c28a9` | `apps/manufacturing/src/app/account/continue/route.ts` (`accountContinueRequest` from `@erpx/work-projection-server/public/account-switcher`) |
| J03 | Product-entry workspace entry; signed-in members are routed onward to their holding workspace | `T-febe90ede982` | `apps/manufacturing/src/app/product-entry/page.tsx` |
| J04 | Launch handler (`GET`/`POST`); signed-in browser routes to its workspace or work-role recovery page; failed lookup keeps the original error status and grants no redirect | `T-db8f572ded43` | `apps/manufacturing/src/app/launch/route.ts` → `@erpx/platform-workplace/routes/launch/route` |
| J05 | Work-role picker; signed-in user chooses the work role and product surface to enter | `T-259e712c5503` | `apps/manufacturing/src/app/choose-work-role/page.tsx` |
| J06 | App root workspace entry; signed-in workspace member opens this app for their workspace and holding | `T-3b9ad98a12ea` | `apps/manufacturing/src/app/page.tsx` → `@erpx/platform-workplace/entries/workspace` |
| J07 | App shells: root layout (shared shell/metadata/providers, no business data) and holding layout (frames all holding pages for the target holding only) | `T-28613f3786c2`, `T-013729854ec3` | `apps/manufacturing/src/app/layout.tsx` → `@erpx/platform-workplace/routes/layout`; `apps/manufacturing/src/app/holdings/[holdingSlug]/layout.tsx` → workplace holding layout |
| J08 | Production home; destination index for `path="production"` | `T-44c24d563049` | `modules/manufacturing/ui/src/routes/holdings/[holdingSlug]/production/page.tsx` → `DestinationIndex` (`path="production"`); app re-export at `apps/manufacturing/src/app/holdings/[holdingSlug]/production/page.tsx` |
| J09 | Manufacturing orders list (holding-scoped) | `T-0504916893f0` | `modules/manufacturing/ui/src/routes/holdings/[holdingSlug]/production/manufacturing/page.tsx` → presenter `_presenters/manufacturing/screen.tsx` (`productionWorkspace(a, "manufacturing")`, `ProductionConsole`, native BOM overlay) |
| J10 | Manufacturing order record — full page, requested section, record pane, and record-pane section variants | `T-1c399df5358e`, `T-a2dfe6358144`, `T-162a47a47d89`, `T-237880944067` | `modules/manufacturing/ui/src/routes/holdings/[holdingSlug]/production/manufacturing/[id]/page.tsx` + `[id]/[recordSection]/page.tsx` (validates `recordSections["manufacturing_order"]`, else `notFound()`) → presenter `_presenters/manufacturing/[id]/screen.tsx` (`productionDetail`); `@record/production/manufacturing/[id]/...` mirrors render the same presenter inside `RecordDetailBoundary` |
| J11 | Manufacturing specification record — full page, requested section, record pane, and pane-section variants | `T-4ecbd60df581`, `T-1ff6b6290a2d`, `T-90c5476d5e58`, `T-7c0d44408c5a` | `modules/manufacturing/ui/src/routes/holdings/[holdingSlug]/production/manufacturing/records/manufacturing_spec/[id]/page.tsx` + `[id]/[recordSection]/page.tsx` (+ `@record/` mirrors). At discovery these routes validate the section (`recordSections["manufacturing_spec"]`) and render `DestinationIndex path="production/manufacturing"` — there is no specification presenter; `-02` must verify where specification record content actually renders before scoping a screen |
| J12 | Production planning list (holding-scoped) | `T-8fdf3f660247` | `modules/manufacturing/ui/src/routes/holdings/[holdingSlug]/production/planning/page.tsx` → presenter `_presenters/planning/screen.tsx` (`productionWorkspace(a, "planning")` overlaid with native `ownedPlanningWorkspace` scenarios) |
| J13 | Planning scenario record — full page, requested section, record pane, and pane-section variants | `T-4ced73429caa`, `T-cd245293b3e8`, `T-5c24ccaa48b1`, `T-4b99374128cc` | `modules/manufacturing/ui/src/routes/holdings/[holdingSlug]/production/planning/records/planning_scenario/[id]/page.tsx` + `[id]/[recordSection]/page.tsx` (+ `@record/` mirrors). As with J11, these routes validate the section (`recordSections["planning_scenario"]`) and render `DestinationIndex path="production/planning"` at discovery |
| J14 | Manufacturing settings configuration for the target holding | `T-6b14462ac317` | `modules/manufacturing/ui/src/routes/holdings/[holdingSlug]/production/manufacturing/settings/page.tsx` — delegates to the posting-settings page ("The breadcrumb parent opens its existing authorized owner workflow") |
| J15 | Manufacturing posting settings — full page and record-pane variants | `T-48a93ab3dfa3`, `T-aa3a2b03307e` | `modules/manufacturing/ui/src/routes/holdings/[holdingSlug]/production/manufacturing/settings/posting/page.tsx` (+ `@record/` mirror): `requireWorkContext`, `nativeManufacturingPostingSetup`, `manufacturingPostingPrerequisites` (Finance), `manufacturingPostingProfiles` (Manufacturing), `manufacturingExistingPostingSetup` (Commerce) → `ManufacturingPostingSetup` component; initial-stock preparation additionally requires `inventory.read` + `inventory.prepare` and no department scope |
| J16 | Manufacturing initial-stock settings — configuration, record-pane variant, single settings record, and pane detail | `T-6ff227b344ba`, `T-cc239c4d1dd3`, `T-17e3ecc68dcf`, `T-46fd861681c5` | `modules/manufacturing/ui/src/routes/holdings/[holdingSlug]/production/manufacturing/settings/initial-stock/page.tsx` + `initial-stock/[id]/page.tsx` (+ `@record/` mirrors). Inventory-owned: component `ManufacturingInitialPhysicalStockCount` from `@erpx/inventory-ui`, workspace/flow reads from `@erpx/inventory-server/public/manufacturing-initial-physical-stock-count`. Dioxus scope must name Inventory as the owning server for this journey |
| J17 | Production and manufacturing record-pane catch-all; unmatched record paths under the holding resolve to their record or an unavailable notice | `T-a75f78d56b7e` | `apps/manufacturing/src/app/holdings/[holdingSlug]/@record/[...path]/page.tsx` → `@erpx/platform-workplace/routes/holdings/[holdingSlug]/@record/[...path]/page` (+ `default.tsx`, `error.tsx`) |

No journey above is invented: each cites an intent `case_id` read from [sales.csv](../intents/sales.csv) (`owner=manufacturing`) and a route/presenter file present in this checkout. The 31 rows map onto J01–J17 with no remainder (presentation variants grouped under J10/J11/J13/J15/J16).

### Write commands with no intent rows (scope input for `-02`, not journeys)

The CSV covers open/list/entry only. The following write surface exists in components/lib and owner servers at discovery and must be scoped from those files in `-02`; no journey above claims it:

- Manufacturing order actions `reserve | issue | complete-operation | report | pass-qc | fail-qc | rework | scrap | cancel` with expected-version/CAS and idempotency keys: `modules/manufacturing/ui/src/lib/order-command.ts` (`ManufacturingOrderAction`, `createManufacturingOrderCommands` over `workFetch`), driven by `production-console.tsx` (draft retention: a retained uncertain command blocks newer production work until recovered). Server side: `production_order_command_*` Rust adapters and `changeManufacturingOrder`.
- Planning recommendation review `approve | reject` with expected version and reason: `modules/manufacturing/ui/src/lib/planning-review-command.ts`; scenario calculate/cancel/release, resource and calendar decisions are documented in `modules/planning/server/src/lib.rs` and the S08 row in [production-plan.md](../../../production-plan.md) ("port calculate/cancel/release/resource/calendar decisions and persisted results. Finish Manufacturing orders/material readiness/quality/labor/output/costs/genealogy against Inventory, Planning and Finance ports").
- Posting setup and posting preparation commands: `modules/manufacturing/ui/src/lib/posting-setup-command.ts`, `posting-preparation-command.ts`, `existing-posting-setup-command.ts` with components `posting-setup.tsx`, `posting-preparation.tsx`, `existing-posting-setup.tsx`.

### Gaps and conflicts in intent sources

- **No dedicated intent file.** Manufacturing coverage is a 31-row `owner=manufacturing` slice inside `sales.csv`, shared with sales (87), supply (81), assets (28), service (24), and projects (21) owners. Any `-02` intent sweep must filter by owner, not by file; a future dedicated `manufacturing.csv` split would change the §6 counts and must be reconciled, not assumed.
- **No write/command intents.** Create/reserve/issue/complete/QC/cancel/review/posting-setup commands have no intent rows (see above). J09–J13 assert viewing only; `-02` must derive command permission (e.g. `canWrite`, `canReview`, purchase controls) from `order-command.ts`/`production-console.tsx` and presenter `hasPermission` sites before claiming denied-role coverage for writes.
- **Only three permission tiers for data rows.** The 16-row production/manufacturing tier covers orders, specifications, planning scenarios, and both lists with a single permission string; finer splits (operator vs reviewer vs settings administrator) appear only as the three administer-settings tiers (J14–J16) and as code-level gates (`records.read`/`records.write` for attachments, `inventory.read`/`inventory.prepare` in J15, `canWrite`/`canReview` in order commands). `-04` needs the code-derived matrix, not the CSV strings alone.
- **Specification and scenario records render `DestinationIndex`.** J11/J13 routes validate `recordSection` then render the destination index for the parent path at discovery. Whether record content is index-driven, drawer-driven, or missing is unresolved from the tree; `-02` entry criteria include verifying the rendered record surface live instead of building a guessed detail screen.
- **API mount unclear.** No production `route.ts` exists under `apps/manufacturing/src/app/` (only `launch` and `account/continue`), `platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/`, or `modules/manufacturing/ui/src/routes/api/...` (empty directories despite `package.json` exports). Commands use the generic `@erpx/work-projection-ui/lib/work-fetch` transport and reads are server-rendered through presenters. Whether the production gateway additionally mounts the two exported production API routes elsewhere must be verified live; this doc claims no REST contract the tree does not show.
- **Dated migration-plan notes conflict.** [production-plan.md](../../../production-plan.md) history (migration-first section) records older manufacturing notes ("the Manufacturing read-plan still sends SQL for TypeScript to run"; a production oracle keeping six owners' `production-command-sources` alive). At this discovery HEAD the runnable checks report `executeCommand: 0` for both owners and `TS_SQL_EXECUTION_AUDIT:0` globally (§6), so those notes are treated as dated history to re-verify in `-02`, not as current state.

## 3. Dioxus scope for `-02` to `-05`

Shared constraints for all four tasks: one Dioxus business UI for standalone and Shell; company, branch, department and role independent per window (the order actor carries `{userId, companyId, assignmentId, branchId, departmentId}`); preserve user outcomes, permissions, links and data; long forms use a right drawer in the legacy UI and must keep deep links (`/holdings/[holdingSlug]/production/...`, `@record` drawer paths, `[recordSection]` forms) working in Dioxus navigation. Data round trip for every mutation means: Dioxus command → existing Rust Manufacturing/Planning owner (`erpx-manufacturing-server` / `erpx-planning-server`, or the Inventory owner for J16) → PostgreSQL → re-read shows the change, with expected-version/CAS and idempotency/replay safety matching `order-command.ts` and Planning `lib.rs` semantics. A screenshot or in-memory fixture cannot close any task (GOAL.md P05 row).

### `-02` Standalone use

- Surfaces: J01–J09 entry, shells, production home, orders list, and planning list as standalone Dioxus screens (web + macOS, Blitz primary, DOM fallback), plus J10 order record and J13 planning scenario record in both full-page and drawer presentations for at least one record each, after the J11/J13 `DestinationIndex` question (Gaps) is resolved live. J14–J16 settings screens follow once their cross-owner reads (Commerce existing-posting, Finance prerequisites, Inventory initial-stock) are bound; `-02` proves the pattern per family, not every variant.
- Data round trips: sign-in → return destination (J01/J02); launch/role choice → holding production home (J03–J08); orders list → order record → one order command (e.g. `reserve` then `issue` via the work-projection transport successor) → list and record re-read (J09/J10); planning list → scenario record → recommendation review (`approve`/`reject` with expected version) → re-read (J12/J13). Each round trip must work against the real Holding upstream on an isolated dev port, never the active gateway.
- Allowed/denied: authorized holding production/manufacturing member allowed (sees only that holding); settings journeys allowed only for the administer-settings tiers (J14–J16 permissions in §2); signed-out redirected to sign-in with sanitized return; wrong-holding or unauthorized role denied with no Manufacturing/Planning data leaked; under-privileged writer/reviewer denied by the code-derived `canWrite`/`canReview` matrix with no partial write; missing record/section shows not-found and writes nothing; list load failure shows error and writes nothing.

### `-03` Open in ERPX (Shell integration)

- Surfaces: J07 app shells replaced by the shared Shell host; J08 production home as a role-allowed start page (Tiles + Inbox deep link); J17 record-pane catch-all resolution inside Shell windows; J10/J13 records opened in detached windows from Shell Inbox items.
- Data round trips: Shell launch with selected company/branch/department/role context → production home → open order or scenario record in a detached window → mutate (e.g. report operation output, or approve a planning recommendation) → close and reopen from Shell Inbox shows persisted state, including retained-draft recovery if a command was left uncertain; window context switches do not leak company/branch/department/role across windows.
- Allowed/denied: only role-allowed start pages offered; a role without production/manufacturing entitlement gets no Manufacturing tile/link and direct deep link denies without data; settings-admin journeys deny for ordinary production members even inside Shell; revoked/expired grant denies even with a stale Shell cache (trust freshness per P03-CAT in [p03.md](p03.md)).

### `-04` Verify correctness

- Surfaces: complete J10/J11/J13 record matrix (full page, section, drawer, pane-section for order, specification, scenario), all lists (J09, J12), all settings journeys (J14–J16 including Inventory-owned initial-stock detail), J17 catch-all, and the full write-command surface listed in §2 (order actions, QC pass/fail/rework/scrap, unissued-order cancellation, planning calculate/cancel/release/review, resource/calendar commands, posting setup/preparation), at narrow/medium/wide widths with keyboard, screen-reader, reduced-motion, empty, error, and offline states (GOAL.md P05 evidence rule).
- Data round trips: for each command family, create/update via Dioxus, verify by independent re-read (SQL or legacy Next read of the same holding), verify stale-version rejection (`expectedVersion` mismatch writes nothing), verify replay of the same command (same idempotency key) creates no duplicate and follows the retained-draft recovery rule, and verify Planning release creates the Manufacturing order only through the `ManufacturingRelease` port (no Planning write to Manufacturing rows). Quantities and costs round-trip against Inventory/Finance ports without reformatting (material readiness, labor, output, genealogy per S08).
- Allowed/denied: matrix per journey and per command — authorized role allowed; signed-out, wrong-holding, ordinary-member-on-settings, and under-privileged writer/reviewer roles denied; every denied case asserts both the refusal and the absence of data/write side effects (including no version step, no receipt, no outbox event for Planning decisions).

### `-05` Submit for release review

- Surfaces: per-product readiness matrix row for Manufacturing (install, N/N−1 upgrade, restore/data comparison covering both `erpx-manufacturing-server` and `erpx-planning-server` crates), release notes, known issues, support instructions. No new screens; `-05` packages `-02`–`-04` evidence.
- Data round trips: rerun the `-04` round-trip suite on the release candidate binary against a restored backup; compare row counts and key sums for orders, operations, lots, specifications, scenarios and recommendations before/after upgrade.
- Allowed/denied: reviewer reruns one allowed and one denied case per tier from §2 (production member, each administer-settings tier, signed-out) on the candidate; any gap keeps the task open. `-05` records readiness and approval status separately and never infers release authorization (GOAL.md P08 rule applied early).

## 4. Retained TypeScript consumers and retirement criteria

Retained TS that must keep working until Dioxus proves replacement, per GOAL.md ("Retire a legacy route only after proving its replacement"):

- `apps/manufacturing/` (27 pages, 2 route handlers) and `modules/manufacturing/ui/src/routes/` (22 pages) — the entire legacy Manufacturing/Planning UI. Retire per journey, never wholesale.
- `platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/manufacturing/` (2 screens) and `_presenters/planning/` (1 screen) — server-rendered lists/records calling `@erpx/manufacturing-server/public/production` and the native BOM/planning adapters.
- `modules/manufacturing/server/src/**/*.ts` (51 files) and `modules/planning/server/src/**/*.ts` (26 files) — TS adapters/public barrels. `bun scripts/testing/ts-execution-kpi.ts` reports `executeCommand: 0` for both owners and `bun scripts/testing/ts-sql-execution-audit.ts --check` reports `TS_SQL_EXECUTION_AUDIT:0` at discovery, so owner writers are already native-planned/executed; the TS files remain as transport and public API. Deleting them before Dioxus parity would break every presenter.
- Cross-owner consumers importing `@erpx/manufacturing-server`, `@erpx/manufacturing-ui`, or `@erpx/planning-server` outside the two owners and the app (35 files at discovery; full list reproducible by the §6 grep). Grouped: `modules/commerce/server/src/adapters/` (expense posting prerequisites, manufacturing existing-posting setup), `modules/finance/server/src/adapters/` (attachment/document purchases, manufacturing existing-posting/package-obligations/posting-prerequisites), `modules/inventory/server/src/adapters/` (manufacturing initial-physical-stock count + sources, package obligations), `modules/quality/server/src/adapters/manufacturing-package-obligations.ts`, `modules/records/server/src/{adapters,application}/record-domain-details.ts` (+ UI loader `modules--production-console.tsx`), `modules/files/server/src/adapters/attachments/*` (hospitality purchases, policy, operational policy, service), `modules/collaboration/server/src/{adapters,application}/staff-notifications.ts`, `modules/commercial/server/src/adapters/owner-package-obligations.ts`, `modules/identity-access/server/src/{adapters,application}/product-workspace.ts`, `modules/work-projection/server/src/{adapters,application}/product-launcher.ts` and `adapters/work-items.ts` (product entry/launch wiring for J03/J04), and `platform/runtime/server/src/{adapters,application}/executive/*` (evidence/metrics/planning-evidence). These must keep working through `-05`.

Retirement criteria (all required per journey before its Next route/presenter may be deleted):

1. Dioxus replacement passes the §3 round trip for that journey on the same holding data, including allowed, denied (signed-out/wrong-holding/under-privileged/settings-tier), not-found/error, stale-version, and replay cases where the journey has commands.
2. Deep links preserved: legacy `/holdings/[holdingSlug]/production/...` URLs (including `@record` drawer, `[recordSection]`, specification and scenario record forms) resolve in Dioxus or redirect without data loss; J17 catch-all behavior is preserved or explicitly replaced.
3. At least one independent re-read (legacy Next or SQL) confirms Dioxus writes; fixture/screenshot evidence alone never retires a route.
4. No remaining importer of the specific TS symbol (grep evidence attached); shared symbols (e.g. `@erpx/manufacturing-server/public/production`, the three presenters, Inventory initial-stock reads) retire only when their last consumer retires.
5. `bun run typecheck`, `bun run structure:check`, and the owner audits (`TS_SQL_EXECUTION_AUDIT:0`, `executeCommand: 0` for `manufacturing` and `planning`) still pass after deletion.

## 5. Entry criteria for `-02`, blockers and risks

Entry criteria (all must hold before `-02` dispatch):

- [ ] **P04-READY gate (GOAL.md P04 row):** reviewed P04-READY evidence exists before dispatching product implementation. In the queue, `P04-READY` ("Certify the shared base for per-app teams") is still `planned`, as are `P04-LOGIN`, `P04-SHELL`, and `P04-LOCAL`. `-02` must not start until P04-READY is reviewed and closed; this scope doc (`-01`) is the only Manufacturing task allowed before the gate.
- [ ] First-administrator bootstrap, branch/organization login, offline expiry, role-specific Tiles/Inbox, deep links and isolated window contexts verified under P04 (GOAL.md P04 row); macOS Local, Server and free LAN modes exercised.
- [ ] P03 runtime proven for the Shell host Manufacturing will open in (gateway auth/denial/replay/logout, signed install/trust, Blitz + DOM fallback) per [p03.md](p03.md); open P03 items there remain blockers for `-03` even if `-02` standalone proceeds.
- [ ] Family claim covers both owners: the lead confirms `-02` owns `modules/manufacturing/**` and `modules/planning/**` together (S08 pairing) and records whether a `products/manufacturing/` assembly entry is created or waived, since neither exists today.
- [ ] Live command/read mount verified (see §2 API gap): reviewer confirms how presenters' `@erpx/manufacturing-server/public/production` reads and `workFetch` order/planning commands resolve in the running dev gateway (port 3100), and whether the two exported manufacturing-ui API routes are mounted anywhere, before Dioxus clients are pointed anywhere.
- [ ] J11/J13 record surface verified live (specification and planning-scenario records render `DestinationIndex` in the tree at discovery) and the code-derived denied-role/command matrix (`canWrite`, `canReview`, `records.read`/`records.write`, `inventory.prepare`, settings tiers) is recorded; the CSV permission strings alone are insufficient for `-04`.

Blockers at discovery: P04-READY `planned` (hard gate); no `products/manufacturing` assembly entry; no Manufacturing/Planning Dioxus crate or screen exists yet; J11/J13 record rendering unresolved from the tree.

Risks:

- **Two-owner split.** Planning has no UI package and no queue family of its own; treating `P05-MANUFACTURING` as manufacturing-only would orphan scenario/capacity/release decisions, while treating planning as free-standing would duplicate the manufacturing-ui routes. Mitigate by claiming both owners in one `-02` scope (§1).
- **Write surface dwarfing the intent map.** 31 read-oriented intent rows sit in front of a large command surface (9 order actions, QC paths, cancellation, planning calculate/cancel/release/review, posting setup). A read-only Dioxus port that replays screens without CAS/idempotency/retained-draft semantics will corrupt orders or double-post. `-04` must assert version, replay, and recovery behavior per command.
- **Cross-owner settings.** J15 needs Finance prerequisites + Commerce existing-posting; J16 is Inventory-owned end to end. Manufacturing-only Dioxus settings screens that reimplement those reads will drift from the owners. Bind the existing public ports instead.
- **Drawer/section deep links.** `@record` parallel routes, `[recordSection]` segments, and the J17 catch-all are load-bearing URLs; losing them breaks bookmarks, Inbox links, and cross-app record references even if screens look identical.
- **Uniform-permission trap (partial).** Sixteen rows share one permission string across orders/specs/scenarios/lists. Treating it as the whole policy would under-test denials for writers, reviewers, and settings administrators; the code-derived matrix is an entry criterion above.

## 6. Evidence commands

Rerun from the repository root to confirm today's claims. Bun is at `~/.bun/bin/bun` (1.4.3).

```bash
# Queue state: P04-READY and P05-MANUFACTURING-01..05 all planned; baseline/branch
python3 -c "import json; q=json.load(open('docs/status/foundation/queue.json')); print(q['branch'], q['baseline']); [print(t) for t in q['tasks'] if t['id']=='P04-READY' or t['id'].startswith('P05-MANUFACTURING')]"
git rev-parse --short HEAD && git branch --show-current

# Intent inventory: sales.csv has 272 rows; the manufacturing slice has 31
# (16 production-tier, 4 initial-stock-admin, 2 posting-admin, 1 settings-admin, 8 entry/shell).
# The other six intent CSVs have zero manufacturing-owner rows.
wc -l docs/status/foundation/intents/sales.csv
python3 -c "
import csv, collections, pathlib
for p in sorted(pathlib.Path('docs/status/foundation/intents').glob('*.csv')):
    rows = list(csv.DictReader(open(p)))
    mfg = [r for r in rows if r['owner'] == 'manufacturing']
    print(p.name, len(rows), 'manufacturing:', len(mfg))
    if mfg: print(collections.Counter(r['permission'] for r in mfg))
"

# Route/presenter/server counts: 27 app pages, 22 UI pages, 3 presenters,
# manufacturing server 51 TS + 91 RS, planning server 26 TS + 46 RS; no planning UI, no product.
find apps/manufacturing/src/app -name 'page.tsx' | wc -l
find modules/manufacturing/ui/src/routes -name 'page.tsx' | wc -l
find "platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/manufacturing" "platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/planning" -name 'screen.tsx' | wc -l
find modules/manufacturing/server/src -name '*.ts' | wc -l; find modules/manufacturing/server/src -name '*.rs' | wc -l
find modules/planning/server/src -name '*.ts' | wc -l; find modules/planning/server/src -name '*.rs' | wc -l
ls modules/planning/      # server/ only, no ui/
ls products/              # no manufacturing/ entry
ls platform/contracts/src/ | grep -i "manufact\|planning\|production"   # empty: no generated contract

# API gap: exported production API route directories are empty; no production workplace API dir
ls -R modules/manufacturing/ui/src/routes/api
ls "platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/"

# Native execution state: executeCommand 0 for manufacturing and planning; strict audit 0
bun scripts/testing/ts-execution-kpi.ts
bun scripts/testing/ts-sql-execution-audit.ts --check

# Cross-owner TS consumers of Manufacturing/Planning (outside the two owners and the app): 35 files
grep -rl "@erpx/manufacturing-server\|@erpx/manufacturing-ui\|@erpx/planning-server" --include="*.ts" --include="*.tsx" modules apps platform products | grep -v node_modules | grep -v "/.next/" | grep -v "^modules/manufacturing/" | grep -v "^modules/planning/" | grep -v "^apps/manufacturing/" | sort

# Spot-check the J08/J09/J11 wiring claimed in §1-2
cat "modules/manufacturing/ui/src/routes/holdings/[holdingSlug]/production/page.tsx"
cat "modules/manufacturing/ui/src/routes/holdings/[holdingSlug]/production/manufacturing/records/manufacturing_spec/[id]/page.tsx"
head -25 "platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/manufacturing/screen.tsx"
head -25 "platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/planning/screen.tsx"
```

Expected results at discovery HEAD `032d25f17f`: queue lines show `P04-READY` and all five `P05-MANUFACTURING-*` tasks `planned` on branch `codex/erpx-dioxus-foundation`; `sales.csv` has 272 data rows with 31 `owner=manufacturing` rows and the permission split 16/4/2/1/8; the other six intent CSVs report `manufacturing: 0`; route counts 27/22/3; server counts 51/91 (manufacturing) and 26/46 (planning); no `manufacturing` entry under `products/` and no `ui/` under `modules/planning/`; the contracts grep is empty; the manufacturing-ui API directories contain no files; KPI rows show `manufacturing ... 0` and `planning ... 0` for `executeCommand`; audit prints `TS_SQL_EXECUTION_AUDIT:0`; the importer grep lists 35 cross-owner files. Any mismatch falsifies the corresponding claim in this document and must be reconciled before `-02`.

## 7. Release review submission (P05-MANUFACTURING-05)

Refreshed for `P05-MANUFACTURING-05` ("Submit for release review") on branch `codex/erpx-dioxus-foundation`, checkout HEAD `6777bc0fd5` at refresh. This section replaces the earlier submission in full; the earlier `## 5` entry-criteria section above and the `## 2026-12-17 lead acceptance update` below are unchanged. Queue at refresh: `P05-MANUFACTURING-01` done, `-02` review, `-03` review, `-04` done, `-05` review. Submission for review is not certification and not release authorization (see §3 `-05`): anything marked unproven below must be treated as unproven by the reviewer.

Live-evidence caveat: the port/screen expansion in `products/manufacturing/ui/src/port.rs` (1826 lines) and `screens.rs` (4389 lines) is committed, but three wiring/test files are uncommitted working-tree changes at refresh (`apps/launcher/src/manufacturing.rs` +236, `platform/ui/src/foundation.rs` +569, `products/manufacturing/ui/tests/screen_tests.rs` +1015; 1808 insertions, 12 deletions across the three). The test run and wiring inspection below therefore describe the live checkout, not HEAD alone. The lead must integrate those three files before any count here can be cited as committed evidence.

The crate is no longer the read-only four-method slice described in the superseded text. `ManufacturingPort` (`products/manufacturing/ui/src/port.rs`) now declares `access`, the four reads `list_specs`/`get_spec`/`list_scenarios`/`get_scenario`, spec create/review, scenario calculate/cancel, recommendation list/list-by-scenario/get/review, order-events list, and nine order writes (`reserve_order`, `issue_order`, `report_order`, `pass_qc_order`, `fail_qc_order`, `rework_order`, `complete_order_operation`, `cancel_order`, `scrap_order`), each command carrying an expected version and an idempotency key. Trait defaults return `ManufacturingError::Invalid` ("unavailable here"); `HttpManufacturingPort` implements the real `GET`/`POST` paths. Record reads are selector reads, not list derivations: `get_spec` uses `/manufacturing/specifications?specification={id}`, `get_scenario` uses `/planning/workspace?scenario={id}`, and `get_recommendation` uses `/planning/workspace?recommendation={id}`, with mismatched or wrong-count replies rejected. Screens (`products/manufacturing/ui/src/screens.rs`, exported from `lib.rs`) are `ManufacturingHome`, `SpecList`, `SpecRecord`, `ScenarioList`, `ScenarioRecord`, and `OrderRecord` (built on the internal `OrderPanel`), with right-drawer forms for new specification and new planning scenario and status/access-gated action panels. There is still no sign-in form, entry/launch handler, orders list, or settings (configuration/posting/initial-stock) port kind or screen in this crate. Errors are now distinct variants — `Unauthorized`, `Forbidden`, `NotFound`, `Unavailable`, `Invalid`, `Conflict` — mapped by `map_status` from 401/403/404/409/400|422.

Standalone wiring as it exists now: `apps/launcher/src/main.rs` dispatches `Product::Manufacturing` to `manufacturing::ManufacturingStandalone`, and `apps/launcher/src/select.rs` maps the `manufacturing` slug both ways. `ManufacturingStandalone` builds one `HttpManufacturingPort` over `erpx_ui::live_transport()` (with `select::stand`/`select::context` for base, slug, headers and window context) behind six tabs — Home, Specifications, Specification, Scenarios, Scenario, Work order — where record tabs take a typed ID through the `lookup` helper (Enter or Open, `ready()` = trimmed, non-blank, ≤180 chars, no whitespace/control) and mount `SpecRecord`/`ScenarioRecord`/`OrderRecord`. The launcher file carries 2 unit tests (`every_screen_has_unique_key_and_label`, `lookup_ready_needs_short_nonblank_text`); those were inspected here, not run in this lane.

Shell wiring as it exists now: `platform/ui/src/foundation.rs` builds `live_manufacturing_port()` the same HTTP way (cookie/`ERPX_INBOX_COOKIE` header, live config base/slug, non-wasm `host` header, `live_context()`), rebuilds it on confirmed-company change, and mounts `ManufacturingPanel` only when `manufacturing_active(area, sections, tiles)` holds (area `manufacturing` plus a manufacturing section or tile). The panel embeds exactly three screens — `ManufacturingHome`, `SpecList`, `ScenarioList`. `SpecRecord`, `ScenarioRecord`, and `OrderRecord` are not mounted in Shell, and no settings surface is mounted anywhere. Source tests for `manufacturing_active` and port rebuild exist in that file; they were inspected here, not run in this lane.

Verbatim `screen_tests` result, run in the Foundation container (`colima-erpx-foundation`, key `checkout-arch-rust1.99.1`, service `workspace`, container `erpx-foundation-checkout-arch-rust1991-workspace-1`) with `ERPX_BUN_BIN=/usr/local/bin/bun CARGO_BUILD_JOBS=1 cargo test --locked -p erpx-manufacturing-product-ui --test screen_tests` from `/workspace/erpx`. The run waited on the shared build-directory lock behind other lanes (`Finished` line reports 11m 13s); test execution itself reports 0.01s:

```text
running 69 tests
test css_uses_horizon_pulse_tokens_and_reduced_motion ... ok
test access_gating_helpers_follow_server_permissions ... ok
test draft_calculate_validates_dates_quantities_and_capacity ... ok
test draft_report_complete_and_allocations_validate ... ok
test draft_spec_validates_and_builds_command ... ok
test empty_pages_have_no_rows ... ok
test error_lines_and_retry_flags ... ok
test http_access_defaults_to_none_without_permissions ... ok
test http_access_does_not_leak_between_ports ... ok
test http_cancel_order_write_paths ... ok
test http_cancel_scenario_write_paths ... ok
test http_command_validation_stays_local ... ok
test http_complete_order_operation_write_paths ... ok
test http_context_sends_branch_and_department ... ok
test http_calculate_scenario_write_paths ... ok
test http_contexts_do_not_leak_between_ports ... ok
test http_create_and_calculate_post_real_commands ... ok
test http_create_spec_write_paths ... ok
test http_fail_qc_order_write_paths ... ok
test http_get_recommendation_reads_record_by_id ... ok
test http_get_records_denied_is_error_not_none ... ok
test http_get_records_missing_id_is_none ... ok
test http_get_records_transport_failure_is_error ... ok
test http_get_scenario_reads_record_by_id ... ok
test http_get_spec_reads_record_by_id ... ok
test http_issue_order_write_paths ... ok
test http_list_order_events_rejects_foreign_order_rows ... ok
test http_list_scenario_recommendations_reads_by_scenario ... ok
test http_list_scenarios_parse_page ... ok
test http_list_specs_parse_page ... ok
test http_list_specs_request_shape ... ok
test http_malformed_rows_are_unavailable ... ok
test http_missing_collection_is_unavailable ... ok
test http_not_found_list_maps_to_error ... ok
test http_order_events_carry_review_only_access_gate ... ok
test http_order_execution_validation_stays_local ... ok
test http_pages_carry_context_permissions_and_role ... ok
test http_pass_qc_order_write_paths ... ok
test http_record_reads_escape_selector_ids ... ok
test http_record_reads_reject_mismatched_or_wrong_count_records ... ok
test http_report_order_write_paths ... ok
test http_report_qc_rework_complete_post_real_commands ... ok
test http_reserve_and_issue_post_real_commands ... ok
test http_order_execution_receipts_bind_status_version_and_id ... ok
test http_reserve_order_write_paths ... ok
test http_review_recommendation_write_paths ... ok
test http_review_spec_write_paths ... ok
test http_rework_order_write_paths ... ok
test http_scrap_order_write_paths ... ok
test http_unauthorized_and_forbidden_map_distinctly ... ok
test http_unavailable_on_transport_and_server_errors ... ok
test http_validation_errors_stay_local ... ok
test http_without_context_sends_no_company_or_branch_headers ... ok
test mock_access_and_pages_carry_sample_access ... ok
test mock_default_execution_is_unavailable ... ok
test mock_failure_surfaces_error ... ok
test mock_order_events_feed_record_panel_actions ... ok
test mock_scenario_list_then_record_selection ... ok
test mock_scenario_recommendations_scope_to_scenario ... ok
test mock_spec_list_then_record_selection ... ok
test order_actions_for_gates_page_by_current_status_and_role ... ok
test order_actions_labels_and_statuses_match_server ... ok
test qty_formats_milli_units ... ok
test qty_text_rejects_trailing_dot_quantities ... ok
test reserve_expiry_bounds_hold_minutes ... ok
test state_gating_helpers_match_server_transitions ... ok
test totals_and_order_event_helpers_use_loaded_rows ... ok
test http_review_cancel_and_scrap_bind_receipts ... ok
test drawer_markup_is_modal_and_keyboard_operable ... ok

test result: ok. 69 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
```

### Journey-to-evidence table (§2 journeys J01–J17)

Verdicts: **Covered (slice)** means the port method and screen exist and the cited recording-transport/mock tests prove found, absent, malformed, denied, transport and write-path behavior at the port/helper level with in-process fakes only. **Partial** means a named sub-surface or wiring exists but the journey as inventoried is mostly absent or unproven live/rendered. **Absent remainder** means no port kind, screen or handler exists in this crate.

| Journey | Verdict | Port method / screen | Evidence (test names) or remainder |
| --- | --- | --- | --- |
| J01 sign-in form | Absent remainder | none; denial text only in `fail_block` | `http_unauthorized_and_forbidden_map_distinctly`, `error_lines_and_retry_flags` prove 401 → sign-in-required line and 403 → distinct permission line; no form, return-path sanitization or session flow |
| J02 continue after sign-in | Absent remainder | none | no route/screen |
| J03 product-entry chooser | Partial (wiring only) | launcher `Product::Manufacturing` slug mapping | `select.rs` maps `manufacturing` both ways and launcher root dispatches to `ManufacturingStandalone`; no chooser screen in this crate and no live entry proof |
| J04 launch handler | Absent remainder | none | no `GET`/`POST` launch semantics in this crate; dispatcher existence is not a launch handler |
| J05 choose work role | Absent remainder | context headers only | `http_context_sends_branch_and_department`, `http_contexts_do_not_leak_between_ports`; no role-choice UI |
| J06 app root workspace entry | Partial (wiring only) | `ManufacturingStandalone` root dispatch; Shell `ManufacturingPanel` mount | entry routing exists as code in launcher/Shell; workspace-entry behavior, return destination and live launch are unproven |
| J07 app/holding shells | Partial (wiring only) | standalone tab shell; Shell panel gated by `manufacturing_active` | shared layouts themselves are not this crate's surface; no live or rendered Shell proof in this run |
| J08 production home | Partial | `ManufacturingHome` tiles from `list_specs` + `list_scenarios` + `list_recommendations` | parse proven by `http_list_specs_parse_page`, `http_list_scenarios_parse_page`; legacy destination-index links and tile rendering have no rendered-DOM test |
| J09 manufacturing orders list | Absent remainder | none | no orders-list port kind/screen; orders are reachable only by typed ID through order events (see J10) |
| J10 manufacturing order record | Covered (slice) | `list_order_events`; `OrderRecord`/`OrderPanel`; nine order writes | found/scope `mock_order_events_feed_record_panel_actions`, `http_list_order_events_rejects_foreign_order_rows`; gating `order_actions_labels_and_statuses_match_server`, `order_actions_for_gates_page_by_current_status_and_role`, `http_order_events_carry_review_only_access_gate`; writes `http_reserve_order_write_paths`, `http_issue_order_write_paths`, `http_report_order_write_paths`, `http_pass_qc_order_write_paths`, `http_fail_qc_order_write_paths`, `http_rework_order_write_paths`, `http_complete_order_operation_write_paths`, `http_cancel_order_write_paths`, `http_scrap_order_write_paths`, `http_order_execution_receipts_bind_status_version_and_id` |
| J11 manufacturing specification record | Covered (slice) | `list_specs`/`get_spec` (selector read); `SpecList`/`SpecRecord`; `create_spec`/`review_spec` | found `http_list_specs_parse_page`, `http_get_spec_reads_record_by_id`, `mock_spec_list_then_record_selection`; absent `http_get_records_missing_id_is_none`; malformed `http_malformed_rows_are_unavailable`, `http_missing_collection_is_unavailable`; denied `http_get_records_denied_is_error_not_none`; writes `http_create_spec_write_paths`, `http_review_spec_write_paths`, `draft_spec_validates_and_builds_command` |
| J12 production planning list | Covered (slice) | `list_scenarios`; `ScenarioList`; `calculate_scenario`/`cancel_scenario` | found `http_list_scenarios_parse_page`, `mock_scenario_list_then_record_selection`; absent/malformed/denied/transport proven by the shared tests in J11; writes `http_calculate_scenario_write_paths`, `http_cancel_scenario_write_paths`, `draft_calculate_validates_dates_quantities_and_capacity` |
| J13 planning scenario record | Covered (slice) | `get_scenario` (selector read); `ScenarioRecord`; recommendation list/review | found `http_get_scenario_reads_record_by_id`, `mock_scenario_list_then_record_selection`, `mock_scenario_recommendations_scope_to_scenario`; absent `http_get_records_missing_id_is_none`; malformed/denied/transport as J11; review `http_review_recommendation_write_paths`, `http_get_recommendation_reads_record_by_id`, `http_list_scenario_recommendations_reads_by_scenario` |
| J14 manufacturing settings configuration | Absent remainder | none | no settings port kind/screen; the administer-settings tier for J14 is unproven in this crate |
| J15 manufacturing posting settings | Absent remainder | none in this crate | no posting-setup port kind/screen here (owner-side posting routes exist server-side; no client slice consumes them here) |
| J16 manufacturing initial-stock settings | Absent remainder | none | Inventory-owned journey (§2); no initial-stock port kind/screen in this crate |
| J17 `@record` catch-all | Partial | inline `not_found` blocks; standalone ID lookup | `SpecRecord`/`ScenarioRecord`/`OrderRecord` not-found states exist as screens; no `@record` drawer/parallel-route resolution and no `recordSection` handling |

Note on J11/J13 versus the §2 discovery finding: at discovery the legacy specification/scenario routes rendered `DestinationIndex`. In this slice both records render real detail fields, the server now accepts selector reads (`?specification=`, `?scenario=`, `?recommendation=`, including server-side selector parsing in `bom_http.rs`), and mismatched/wrong-count selector replies are rejected client-side (`http_record_reads_reject_mismatched_or_wrong_count_records`). That closes the rendering question for the slice only; the full legacy variant matrix (full page, section, drawer, pane-section) remains absent per J17.

### Allowed and denied roles

Server side (read routes the port uses): `GET /api/v1/holdings/{holding_slug}/manufacturing/specifications` and `GET /api/v1/holdings/{holding_slug}/planning/workspace` are composed in `platform/composition/src/manufacturing.rs` (`bom_access()`/`planning_access()` require permission `records.read`; `specification_access()` requires `records.write` for specification commands) over `modules/manufacturing/server/src/adapters/bom_http.rs` and `planning_http.rs`, with handlers re-checking permission and holding/company scope. The order-events read `GET /api/v1/holdings/{holding_slug}/production/orders/{order_id}/events` is the owner-local router in `modules/manufacturing/server/src/adapters/order_events_http.rs`; its live mount in the composed gateway was not verified in this lane and remains part of the live proof owed. The port sends holding context as headers (`x-erpx-context-company`, `-assignment`, `-revision`, `-assignment-version`, optional branch/department), replacing stale caller-supplied context headers; `http_list_specs_request_shape`, `http_without_context_sends_no_company_or_branch_headers`, `http_context_sends_branch_and_department`, and `http_contexts_do_not_leak_between_ports` prove the sent values at the recording transport, including the no-context case sending no company/branch headers at all.

Client side: HTTP 401 maps to `ManufacturingError::Unauthorized` (sign-in-required text, retryable) and 403 to the distinct `Forbidden` variant (permission text, retryable); the earlier 401/403 conflation is fixed and now proven by `http_unauthorized_and_forbidden_map_distinctly` and `error_lines_and_retry_flags`. Denied record reads surface as that error, never as an absent record (`http_get_records_denied_is_error_not_none`). Page bodies also carry context permissions/role into the port (`http_pages_carry_context_permissions_and_role`, `http_access_defaults_to_none_without_permissions`, `http_access_does_not_leak_between_ports`), and screen helpers gate actions on them (`access_gating_helpers_follow_server_permissions`, `order_access_ok`/`allowed_order_actions`: pass-qc/scrap need review, other order actions need write; `create_note`, `spec_review_note`, `rec_review_note`, `scenario_cancel_note`, `order_note`).

Unproven: no test exercises a live signed-in, signed-out, wrong-holding or under-privileged role against the real gateway, so holding isolation, live expiry/revocation, and the finer code-derived matrix in §2 (`canWrite`/`canReview` beyond the helpers above, `inventory.read`/`inventory.prepare` for initial-stock preparation, the three administer-settings tiers for J14–J16) remain unproven for this slice. Helper-level gating is not a live denial proof.

### Data round-trip statement

Proven by the recording-transport and mock tests (fake-transport proof only): request shape (holding-scoped URLs, selector escaping in `http_record_reads_escape_selector_ids`, context-header replacement and pass-through, `idempotency-key` header and local key validation); response parsing with strict malformed rejection to `Unavailable` (missing envelope/collection, rows missing required fields or with wrong-typed values) and wrong-count/foreign-row rejection for selector and order-events reads; milli values preserved as `i64` through parsing and display (`qty_formats_milli_units`, grouped thousands, fixed 3 decimals, `qty_text_rejects_trailing_dot_quantities`); found/absent distinction for records (`http_get_records_missing_id_is_none`); list `404` → `NotFound` (`http_not_found_list_maps_to_error`); draft validation staying local with zero transport calls (`http_validation_errors_stay_local`, `http_command_validation_stays_local`, `http_order_execution_validation_stays_local`, plus `draft_spec_*`, `draft_calculate_*`, `draft_report_*` validators); and write-path request/receipt binding at the fake transport (URLs, bodies, expected versions, and receipt status/version/id binding in `http_order_execution_receipts_bind_status_version_and_id` and `http_review_cancel_and_scrap_bind_receipts`).

Not proven and requiring live proof (live DB proof owed): every read and write against the real gateway and PostgreSQL (no live server is exercised by this crate's tests; `Rec`/`Mock` are in-process fakes whose fixtures were authored to the port's expected field names, cross-checked against server code by reading, not by a live call); server-side holding/company scoping of returned rows; create/update/post persistence, expected-version/CAS rejection, idempotency/replay safety, retained-draft recovery if a command is left uncertain, denial-leaves-no-partial-write, and re-read-after-write for every command family (spec create/review, scenario calculate/cancel, recommendation review, all nine order actions); milli-quantity equality end-to-end against real rows. No `-04` round-trip claim for mutations may be treated as live-proven from this suite.

Rendered DOM is also unproven: this crate's tests contain no Dioxus `VirtualDom`/rendered-output test. The two appearance tests are source-text checks — `css_uses_horizon_pulse_tokens_and_reduced_motion` asserts stylesheet tokens/focus/reduced-motion strings, and `drawer_markup_is_modal_and_keyboard_operable` counts `role: "dialog"`/`aria_modal` instances and Escape handlers in `screens.rs` text. Drawer and form element assembly in the live rsx is therefore inspected, not rendered-tested, and no browser, Blitz, Web/WASM, keyboard-focus, screen-reader, or viewport evidence exists in this run. Standalone and Shell launches were likewise inspected as wiring only, not launched here.

### Known server gaps affecting journeys

- **No orders list.** There is still no `GET` orders list/detail route in this crate's surface: orders are read only as events by ID (`GET /production/orders/{order_id}/events`, `order_events_http.rs`) and written via `POST /manufacturing/orders/{id}/{action}`-style paths and the production-root dispatch in composition. J09 therefore remains an absent remainder; J10 works only when the caller already knows an order ID (standalone lookup, typed by hand).
- **No settings client surface.** J14–J16 have no port kind or screen in this crate. Posting-setup and initial-stock preparation exist only as owner-side server surface (§2, §4); nothing here consumes them, so the three administer-settings tiers stay unproven client-side.
- **Shell panel is narrower than standalone.** Shell mounts home/spec-list/scenario-list only; spec record, scenario record, and order record exist only in standalone. A Shell user selects a row inside a list panel but cannot open the separately mounted record screens from Shell in this wiring.
- **Selector reads, not path reads.** There is no `/manufacturing/specifications/{id}` or `/planning/scenarios/{id}` GET path; record reads depend on the `?specification=`/`?scenario=`/`?recommendation=` selectors on the list/workspace routes. Within-bound completeness questions from the superseded text are replaced by the client-side mismatched/wrong-count rejection proven above, but live selector behavior against real data is still unproven.
- **List-404 masking persists in part.** List reads map `404` to `NotFound` (`http_not_found_list_maps_to_error`); record selector reads map a missing record to `Ok(None)`/not-found (`http_get_records_missing_id_is_none`). A route/holding-level failure on a record screen is therefore still hard for a user to distinguish from a genuinely absent record. The earlier empty-id screen/port inconsistency should be re-checked by the reviewer against current `check_record` behavior before being cited either way.

### Recommendation: go / no-go for release review

**NO-GO for release of the Manufacturing product, for route retirement, and for any certification claim. GO only to continue this slice into live verification.**

The slice now proves, at fake-transport level, a much wider pattern than the superseded text described — spec and scenario lists/records with create/review/calculate/cancel, recommendation review, and a full order-event record with nine gated writes, distinct 401/403 handling, strict parsing, and local draft validation (69 passed, 0 failed above). That is enough to keep the slice in review and send it to live proof. It is not release evidence.

Blockers that keep Manufacturing itself out of release and keep every legacy Manufacturing/Planning route retained:

1. No live data round trip: zero tests against the real gateway/PostgreSQL; fixture field names unproven live; no persistence, CAS, replay, or re-read-after-write proof for any read or write (fake-transport proof only, live DB proof owed).
2. No rendered-DOM proof: no `VirtualDom`/browser/Blitz evidence; drawer/CSS tests are source-text assertions; standalone and Shell launches were inspected as wiring, not executed, in this run. The launcher (2 tests) and Shell (manufacturing-active/port-rebuild tests) suites in source were not run in this lane.
3. Uncommitted evidence base: the standalone wiring, Shell wiring, and the expanded `screen_tests.rs` (+1808/−12 across the three files) are working-tree changes at HEAD `6777bc0fd5`, not committed evidence until the lead integrates them.
4. Coverage gaps remain: J09 orders list, J14 settings configuration, J15 posting settings, J16 initial-stock settings, and the entry/launch semantics of J01–J07 are absent or wiring-only; J17 `@record` section/drawer resolution is absent; Shell mounts no record screens.
5. Denied-role evidence is simulated (recorded 401/403 and helper gating), not live: no signed-out, wrong-holding, settings-tier or under-privileged live case has been run for this slice.

Reviewer next action: confirm the three uncommitted files are integrated, rerun the crate suite command above on the integrated tree, then run one allowed and one denied live case per the `-05` rule in §3 against a restored candidate holding — including a rendered standalone launch and a Shell panel launch — before any readiness status changes. Until blockers 1–4 close, no Manufacturing journey may be retired per §4.

### Verification refresh — executed evidence only (2026-12-18)

This refresh supersedes the §7 text above where they conflict (69-test counts, three-screen Shell claim at line 198, no-rendered-proof claim at line 317, uncommitted-files caveat at line 192, blockers 2–3 at lines 336–337). It cites only executed results recorded in `.scratch/dev/managed-fleet/logs/` (receipts in `.scratch/dev/managed-fleet/receipts/` carry supervisor metadata only), current-file inspection of [foundation.rs](../../../../platform/ui/src/foundation.rs), and `git log`. This lane ran no cargo, docker, or build and touched no shared build lock. Queue at refresh (read, not edited): `P04-READY` review, `P05-MANUFACTURING-01` done, `-02` review, `-03` review, `-04` done, `-05` review.

Provenance: checkout HEAD `0ddb72d697086a635c8b7b879748429a2e3c0721` equals `origin/codex/erpx-dioxus-foundation` by `git ls-remote` in this lane, so HEAD is pushed. Latest manufacturing-crate commit: `c12d79d0707f3f398451081609eb41a55bc62bc3` ("manufacturing ui: review fixes [skip ci]", 2026-12-18). Latest family-touching commit: `5fe336cf3f10c250d5e035477d883566775d6259` ("shell: family screen wiring [skip ci]", 2026-12-18; `platform/ui/src/foundation.rs` and `platform/ui/Cargo.toml` only). No `products/manufacturing` commit follows `c12d79d070`, and `products/manufacturing/`, the launcher file, and this document were clean in `git status` at refresh, so the crate verdict at `c12d79d070` describes HEAD's crate tree.

Shell parity wiring (inspected, current file): `manufacturing_active` requires area `manufacturing` plus a manufacturing section or tile; `live_manufacturing_port()` builds `HttpManufacturingPort` over the live config/cookie/context and is rebuilt on confirmed-company change; `ManufacturingPanel` mounts all seven screens — Home, Specifications, Specification (typed-ID lookup), Scenarios, Scenario (typed-ID lookup), Work orders (`OrderPanel`, typed-ID lookup), Work order (typed-ID lookup) — behind seven tiles with fail-closed `mfg_id` entry. The earlier "exactly three screens, no record screens in Shell" wiring claim is superseded as a wiring description; Shell execution proof is still owed (next table row).

| Leg | Verdict | Executed evidence (lane, counts) | Missing lane / command if pending |
| --- | --- | --- | --- |
| Crate `screen_tests` | VERIFIED | `VFY-MFG-REV-51`: 119 passed, 0 failed at `c12d79d070` | — |
| Crate `rendered_tests` (`VirtualDom`) | VERIFIED | `VFY-MFG-REV-51`: 32 passed, 0 failed at `c12d79d070` | — |
| Crate lib unittests | VERIFIED | `VFY-MFG-REV-51`: 16 passed, 0 failed at `c12d79d070` | — |
| Launcher compile (standalone wiring) | VERIFIED (check only) | `IMPL-MANUFACTURING-WIRE-08`: `cargo check --locked -p erpx-launcher` exit 0, zero manufacturing diagnostics | — |
| Launcher unit tests (4 tests in `manufacturing.rs`) | PENDING | none executed | `REV2-MFG-25` and `IMPL-MFG-WIRE-26` stopped unfinished; rerun `cargo test --locked -p erpx-launcher` in the Foundation container |
| Shell wiring (7 screens, gating, rebuild) | WIRED (inspection) | current [foundation.rs](../../../../platform/ui/src/foundation.rs) `manufacturing_active`/`ManufacturingPanel`, committed in `5fe336cf3f` | execution owed in next row |
| Shell tests execution | PENDING | none executed | `IMPL-SHELL-MANUFACTURING-11` (`cargo test --locked -p erpx-ui`) and `REV2-MFG-25` stopped unfinished; rerun that command for `manufacturing_active`/`mfg_id`/rebuild tests |
| Planning server lib | VERIFIED | `VFY2-PLANNING-04`: 106 passed, 0 failed (SHA not recorded in log) | — |
| Planning plan-execute Postgres | VERIFIED (narrow) | `MIG-PLANNING-V5`: 1 passed against leased Postgres (lane-36 execution only) | — |
| Manufacturing server suite | PENDING | none executed | `VERIFY-MFG-SERVER-01` and `VFYS-MFG-SRV-26` stopped unfinished; rerun `cargo test --locked -p erpx-manufacturing-server --tests` |
| Manufacturing live Postgres round trip (allowed) | PENDING — 0 executed | `IMPL-MFG-LIVE-24`, `RUN-MANUFACTURING-LIVE-ROUND-TRIP-POSTGRES-42` (0 executed, 0 passed, 0 failed; sccache kill + Cargo lock), `RUN2-MFG-LIVE-46`, `RUN3-MFG-LIVE-46` all stopped before execution | `docker-compose -f .devcontainer/foundation/compose.yaml exec -T workspace bash -c 'cd /workspace/erpx && ERPX_BUN_BIN=/usr/local/bin/bun CARGO_BUILD_JOBS=1 ERPX_TEST_ADMIN_URL=postgresql://erpx_test_admin@127.0.0.1:5432/postgres cargo test --locked -p erpx-platform-composition --test manufacturing_live_round_trip_postgres -- --nocapture'` |
| Manufacturing live denied role (403, DB unchanged) | PENDING — 0 executed | same four lanes; the denied case lives in the same unexecuted test | same command as row above |
| Per-journey verdicts J01–J17 | PENDING | none recorded at current counts; the journey table above verdicts the superseded 69-test slice | per-journey rendered + live lane per §3 `-04` (orders list J09, settings J14–J16, entry J01–J07, J17 sections) |

Updated recommendation: **still NO-GO for release, route retirement, or certification.** Cleared since the text above: the uncommitted-files blocker (all three wiring/test files are committed; manufacturing paths clean), crate rendered-DOM proof (32 `VirtualDom` tests executed green), and Shell record-screen wiring (seven screens mounted). Everything else still blocks: launcher and Shell test execution, the manufacturing-server suite, the live allowed and denied Postgres round trips (zero executed), and per-journey verdicts. No locked number above may be quoted without its lane and SHA; earlier counts in this section (69, 55, 47, 39, 33) describe superseded slices and must not be cited as current.

## 2026-12-17 lead acceptance update

REV-MANUFACTURING-04 added workflow coverage (committed 3ea492457804); REV-MANUFACTURING-05 passed every criterion by inspection but exited before its test run returned, so REV-MANUFACTURING-06 re-ran the suite: 33 passed, 0 failed (erpx-manufacturing-product-ui, container, CARGO_BUILD_JOBS=2). P05-MANUFACTURING-04 (Verify correctness) is done for the implemented slice. P05-MANUFACTURING-05 stays in review pending the live round trip.

Container verification (UI): 39 passed, 0 failed across 3 targets.

### -04 Verify correctness evidence (lane 258, 2026-12-19): partial PASS, UI legs infra-blocked

Health PASS (real jobs worker, schema 480, writesAllowed); stamped specs/planning reads PASS (200 + context echo); unknown spec 404 / scenario 422 / order-events empty 200 PASS; forged stamp 409 / unauthenticated 401 / auditor 403 PASS. Sanctioned write BLOCKED: create specification + replay -> 409 `MANUFACTURING_SOURCE_CHANGED` "Choose a current active product or routing resource." (no active product/resource seeded; identical on replay, no partial write, no DB-write substitute). Shell 15-tile UI BLOCKED (sign-in `ERR_EMPTY_RESPONSE` mid-drive); standalone + denied fresh-profile UI NOT RUN (infra: build-lock queue 21m on volume binary `d507488e…`, host disk 100% ENOSPC, VM containerd meta.db EIO). Fresh DOM wasm `1548d65a…` at `148c38b085`. Teardown exact-pid PASS (volumes remain pending cleanup after VM repair). Resume lane 277 dispatched (seed active product/routing via sanctioned seeders, then write + UI legs). Evidence: `.scratch/dev/ember-native/lane258/REPORT.md`.

### -04 resume evidence (lane 277, 2026-12-19): all legs PASS, lane258 write blocker closed

P05-MANUFACTURING-04 resume evidence (lane 277, harness B; lane258 stage found dead under fleet-wide VM container-store EIO — `meta.db: input/output error`, blob/hosts open EIO — and a mid-probe missing docker context; the ~10:23 +07 Colima reboot restored the daemon, after which a fresh `erpx277lane` stack was built from the lane258 harness rather than mutating lane258 bind files): disposable lane PostgreSQL `erpx_local_277_*` (480 migrations) behind a configured 4-database Local install, health `schemaVersion 480 writesAllowed true` scanner/preview/jobs ready, served by the same volume binary receipt `d507488e…` and a byte-identical DOM bundle (wasm `1548d65a…`). Exact seed via the lane fixture seeder (recorded in `seed277.py`): active `commerce_products` `lane277-product-1` + `lane277-part-1` and active `production_resources` `lane277-routing-1` (branch `local-co` after a NOT-NULL correction) in company `local-co`. Stamped write round trip PASS: specification create with the seeded product/routing operation returned 200 draft v1 (`mfg-spec-lane277-spec-1`), identical on idempotent replay, and re-read with its line and operation intact — closing lane258's 409 `MANUFACTURING_SOURCE_CHANGED` fixture blocker; reads/unknowns behave as lane258 (404 spec / 422 scenario / empty order events), forged stamp 409, unauthenticated 401, auditor 403; a review attempt returns 403 `MANUFACTURING_REVIEW_REQUIRED` (fixture role lacks review permission, CAS not exercised live). Browser legs PASS: Shell area opens all 15 manufacturing tiles with typed known-spec render, unknown-spec not-found, scenario error block and empty order-events surfaces, and the seeded resource rendered in Resources; standalone product opens all 7 tabs with the same typed outcomes (after a harness fix for the standalone placeholder-only id inputs); fresh-profile denied shows sign-in-required on both surfaces with no spec leak. Teardown exact (no lane host processes remained); lane277 volumes and lane258 leftover containers/volumes (`erpx258lane_*`) removed by exact name. Evidence: `.scratch/dev/ember-native/lane277/REPORT.md` + logs/screenshots.

## Release review submission pack (P05-MANUFACTURING-05, lane 329, 2026-12-19)

Submission pack assembled docs-only (lane 329; no code, no new test claims) for `P05-MANUFACTURING-05` ("Submit for release review") on `codex/erpx-dioxus-foundation`, checkout HEAD `3a6a6ab39c` at assembly. It appends to §7 above and supersedes §7 only where §7 predates the lane 277 `-04` resume receipt; §7's journey-to-evidence table, allowed/denied roles, data round-trip statement, and earlier counts keep their recorded scope and lanes, and no locked number in §7 may be quoted without its lane and SHA. Submission for review is not certification and not release authorization (§3 `-05`): anything marked unproven or pending below is unproven/pending for the reviewer. Queue at assembly (read, not edited): `P05-MANUFACTURING-01` done, `-02` review (integrated), `-03` review (integrated), `-04` review, `-05` review.

### `-02`/`-03`/`-04` verdicts packed (recorded evidence only)

| Task | Recorded verdict | Lane / commit pointers |
| --- | --- | --- |
| `-02` Standalone use | Review, integrated (queue). Standalone gate + context stamps committed fail-closed; live standalone drive PASS in lane 277 (7 tabs, typed known/unknown spec, scenario and order lookups). Launcher compile VERIFIED check-only (`IMPL-MANUFACTURING-WIRE-08`, §7 refresh); launcher unit-test execution (4 tests) still PENDING per §7 refresh. | `f168f89ae3`; `.scratch/dev/ember-native/lane277/REPORT.md` |
| `-03` Open in ERPX (Shell integration) | Review, integrated (queue). Shell wiring mounts all seven screens behind `manufacturing_active` with port rebuild on company change, committed; live Shell drive PASS in lane 277 (`?area=manufacturing`, all 15 tiles, typed lookups, seeded resource rendered). Shell test execution still PENDING per §7 refresh. | `5fe336cf3f`; `.scratch/dev/ember-native/lane277/REPORT.md` |
| `-04` Verify correctness | All legs PASS (lane 277 resume), superseding lane 258 partial PASS: health schema 480 `writesAllowed`; stamped reads; unknown spec 404 / scenario 422 / empty order events; sanctioned specification create → 200 draft v1, identical idempotent replay, re-read with line and operation intact; forged stamp 409, unauthenticated 401, auditor 403; Shell and standalone browser legs PASS; fresh-profile denied PASS with no spec leak. | Lane 258 receipt `55549a57bc` (fresh DOM wasm `1548d65a…` at `148c38b085`); lane 277 `.scratch/dev/ember-native/lane277/REPORT.md`; receipt recorded in `1a11453062` |

Supporting crate evidence already recorded in §7 refresh (not re-run in this lane, counts bound to their lane/SHA): `screen_tests` 119 passed, `rendered_tests` (`VirtualDom`) 32 passed, lib unittests 16 passed at `c12d79d070` (`VFY-MFG-REV-51`). Earlier lead acceptance (`REV-MANUFACTURING-04` workflow coverage `3ea492457804`; `REV-MANUFACTURING-06` suite 33 passed) describes superseded slices per the §7 refresh warning and is not cited as current counts here.

### Known residuals (not closed by this pack)

1. **K4 review CAS not exercised live.** The lane 277 review attempt returned 403 `MANUFACTURING_REVIEW_REQUIRED` because the fixture role lacked review permission; approve/reject/retire transitions remain evidenced only by unit/integration suites, not by a live expected-version/CAS round trip (lane 277 REPORT, blocker 6).
2. **Tier-2 acceptance stays at the P08 gate per the two-tier policy.** This pack does not claim tier-2 done. Per §3 `-05`, readiness and approval status are recorded separately and release authorization is never inferred from submission.
3. **Still pending from the §7 refresh, not superseded by lane 277:** launcher unit-test execution (4 tests), Shell test execution, manufacturing-server suite execution, and per-journey J01–J17 verdicts at current counts. J09 orders list remains absent (lane 277 standalone drive records the `! missing orders list` marker); settings/posting tiles surfaced record-unavailable blocks (prerequisite reads 404/503) in lane 277.
4. **Candidate-binary rerun owed.** Lanes 258/277 reused the volume binary receipt `d507488e…` and byte-identical DOM bundle with no rebuild; the §3 `-05` rerun of the `-04` round-trip suite on the release candidate binary against a restored backup (with before/after row-count and key-sum comparison) has not been run.

### Recommendation: go / no-go for release review

**GO to release review. NO-GO for release of the Manufacturing product, for route retirement, and for any certification claim.**

Grounds, strictly from the records above: `-02` and `-03` are integrated and were live-driven in lane 277, and `-04` passed all legs including the sanctioned write round trip and live denied roles — enough to submit the slice for release review. The K4 live CAS gap, tier-2 acceptance held at the P08 gate, the pending test executions in residual 3, and the owed candidate-binary rerun in residual 4 keep Manufacturing itself out of release and keep every legacy Manufacturing/Planning route retained (§4). Reviewer next action: rerun the pending executions, exercise K4 with a review-permissioned role on the candidate binary against a restored backup per §3 `-05`, and confirm residuals 3–4 before any readiness status changes.

#### Rebuilt-bundle browser drive (lane 561, 2026-12-21)

Lane 561 drove Manufacturing on the lane 524 bundles: all legs PASS, 0 pageerrors, no defect — specifications, planning workspace, and production orders reads render (lane 515 gateway registrations live in-browser), detail by real id renders, bogus detail typed `404`, signed-out denied. `-04` witnessed: allowed list/detail reads (Shell + standalone) + signed-out denied on current bundles. Writes/K4/CAS and candidate rerun remain owed. Evidence: `.scratch/dev/ember-native/lane561/REPORT.md`.
