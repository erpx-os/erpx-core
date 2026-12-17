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

Appended for `P05-MANUFACTURING-05` ("Submit for release review") on branch `codex/erpx-dioxus-foundation`, checkout HEAD `4832027a36` at submission, against the current swept pattern slice in `products/manufacturing/ui/` (crate `erpx-manufacturing-product-ui`; pattern slice `8c36343699`, list-derivation fix `bbefa5ab16`, correctness sweep `be095d5f3a`). This section is append-only; the earlier `## 5` entry-criteria section above is retained unchanged and its checkboxes are not re-judged here. Submission for review is not certification and not release authorization (see §3 `-05`): anything marked unproven below must be treated as unproven by the reviewer.

The pattern slice is read-only. `ManufacturingPort` (`products/manufacturing/ui/src/port.rs`) exposes exactly four methods — `list_specs`, `get_spec`, `list_scenarios`, `get_scenario` — implemented by `HttpManufacturingPort` over `GET` only. Both record reads are list derivations: `get_spec` lists specifications and finds the id, `get_scenario` lists the planning workspace and finds the id (one list request per record open, proven by `calls.len() == 1` in the derivation tests). Screens (`products/manufacturing/ui/src/screens.rs`) are `ManufacturingHome`, `SpecList`, `SpecRecord`, `ScenarioList`, `ScenarioRecord`. There is no write/command method, no form, no manufacturing-order port kind, and no settings port kind. Recording-transport evidence is in `products/manufacturing/ui/tests/screen_tests.rs` (`Rec` transport and a `Mock` port); screens themselves have no rendered-DOM tests, only pure-helper tests (`qty`, `error_line`, `retryable`, `spec_rows`, `scenario_rows`, `pick_spec`, `pick_scenario`, `find_spec`, `find_scenario`).

Verbatim crate test result, run in the Foundation container (`erpx-foundation-erpx-3595247530-arm64-workspace-1`, bind-mounted checkout) with `cargo test --locked -p erpx-manufacturing-product-ui`:

```text
running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s


running 20 tests
test error_lines_and_retry_flags ... ok
test empty_pages_have_no_rows ... ok
test http_get_records_transport_failure_is_error ... ok
test http_get_scenario_derives_record_from_workspace ... ok
test http_get_records_missing_id_is_none ... ok
test http_get_spec_derives_record_from_list ... ok
test http_list_scenarios_parse_page ... ok
test http_list_specs_parse_page ... ok
test http_list_specs_request_shape ... ok
test http_malformed_rows_are_unavailable ... ok
test http_missing_collection_is_unavailable ... ok
test http_not_found_list_maps_to_error ... ok
test http_unauthorized_maps_to_error ... ok
test http_unavailable_on_transport_and_server_errors ... ok
test http_validation_errors_stay_local ... ok
test mock_failure_surfaces_error ... ok
test mock_scenario_list_then_record_selection ... ok
test mock_spec_list_then_record_selection ... ok
test qty_formats_milli_units ... ok
test http_get_records_denied_is_error_not_none ... ok

test result: ok. 20 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

   Doc-tests erpx_manufacturing_product_ui

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```

### Journey-to-evidence table (§2 journeys J01–J17)

Verdicts: **Covered (slice)** means the port method and screen exist and the cited recording-transport/mock tests prove found, absent, malformed, denied and transport behavior at the port/helper level. **Partial** means a named sub-surface exists but the journey as inventoried is mostly absent. **Absent remainder** means no port kind, screen or write exists in this crate.

| Journey | Verdict | Port method / screen | Evidence (test names) or remainder |
| --- | --- | --- | --- |
| J01 sign-in form | Absent remainder | none; denial text only in `fail_block` | `http_unauthorized_maps_to_error`, `http_get_records_denied_is_error_not_none`, `error_lines_and_retry_flags` prove 401/403 → sign-in-required error line; no form, return-path sanitization or session flow |
| J02 continue after sign-in | Absent remainder | none | no route/screen |
| J03 product-entry chooser | Absent remainder | none | no screen; context headers exist in port only |
| J04 launch handler | Absent remainder | none | no route/screen |
| J05 choose work role | Absent remainder | none | context sent as headers (`http_list_specs_request_shape`); no role-choice UI |
| J06 app root workspace entry | Absent remainder | none in this crate | `ManufacturingHome` is a standalone screen, not the workspace entry route; entry routing proof is out of crate scope and unproven here |
| J07 app/holding shells | Absent remainder | none in this crate | standalone screens only; shared Shell/entry shells are not this crate's surface and are unproven here |
| J08 production home | Partial | `ManufacturingHome` tiles from `list_specs` + `list_scenarios` counts | first-read parse proven by `http_list_specs_parse_page`, `http_list_scenarios_parse_page`; destination-index links/tiles of the legacy home are absent; tile rendering itself has no direct test |
| J09 manufacturing orders list | Absent remainder | none | no order port kind/screen, and no comparable GET workspace route for orders in the owner adapters (only `POST /manufacturing/orders/{id}/{action}` exists; see server gaps) |
| J10 manufacturing order record | Absent remainder | none | no order port kind/screen; the only inline `not_found` blocks in this crate are for specifications and scenarios |
| J11 manufacturing specification record | Covered (slice) | `list_specs`/`get_spec` (list derivation); `SpecList`/`SpecRecord` | found `http_list_specs_parse_page`, `http_get_spec_derives_record_from_list`, `mock_spec_list_then_record_selection`; absent `http_get_records_missing_id_is_none`; malformed `http_malformed_rows_are_unavailable`, `http_missing_collection_is_unavailable`; denied `http_get_records_denied_is_error_not_none`; transport `http_get_records_transport_failure_is_error`, `http_unavailable_on_transport_and_server_errors` |
| J12 production planning list | Covered (slice) | `list_scenarios`; `ScenarioList` | found `http_list_scenarios_parse_page`, `mock_scenario_list_then_record_selection`; absent/malformed/denied/transport proven by the same shared tests as J11 (`http_get_records_missing_id_is_none`, `http_malformed_rows_are_unavailable`, `http_get_records_denied_is_error_not_none`, `http_get_records_transport_failure_is_error`) |
| J13 planning scenario record | Covered (slice) | `get_scenario` (workspace derivation); `ScenarioList`/`ScenarioRecord` | found `http_get_scenario_derives_record_from_workspace`, `mock_scenario_list_then_record_selection`; absent `http_get_records_missing_id_is_none`; malformed `http_malformed_rows_are_unavailable`, `http_missing_collection_is_unavailable`; denied `http_get_records_denied_is_error_not_none`; transport `http_get_records_transport_failure_is_error` |
| J14 manufacturing settings configuration | Absent remainder | none | no settings port kind/screen; the administer-settings tier for J14 is unproven in this crate |
| J15 manufacturing posting settings | Absent remainder | none | no posting-setup port kind/screen in this crate (owner-side posting routes exist server-side; no client slice consumes them here) |
| J16 manufacturing initial-stock settings | Absent remainder | none | Inventory-owned journey (§2); no initial-stock port kind/screen in this crate |
| J17 `@record` catch-all | Absent remainder | none | inline `not_found` blocks exist in `SpecRecord`/`ScenarioRecord`; no drawer/parallel-route resolution, no `recordSection` handling |

Note on J11/J13 versus the §2 discovery finding: at discovery the legacy specification/scenario routes rendered `DestinationIndex`. In this slice both records render real detail fields (`spec_detail`: name, mode, output product, batch quantity, expected yield, state, version, line/operation counts; `scenario_detail`: specification + version, demand, due date, capacity, state, version, shortage count), each derived from its list read. That closes the rendering question for the slice only; the full legacy variant matrix (full page, section, drawer, pane-section) remains absent per J17.

### Allowed and denied roles

Server side (read routes the port uses, composed in `platform/composition/src/manufacturing.rs` over `modules/manufacturing/server/src/adapters/bom_http.rs` and `planning_http.rs`): `GET /api/v1/holdings/{holding_slug}/manufacturing/specifications` (`bom_router`) and `GET /api/v1/holdings/{holding_slug}/planning/workspace` (`planning_router`) both require work permission `records.read` — `bom_access()`/`planning_access()` authorize with `permission: "records.read"` (modules `manufacturing`/`planning` respectively) and the handlers re-check `current.require_permission("records.read")` plus holding/company scope (`scope()` error on mismatch) before `bom_register`/`planning_workspace`. The `records.write` specification gate (`specification_access()`) covers specification commands only and is not used by this read slice. The port sends holding context as headers (`x-erpx-context-company`, `-assignment`, `-revision`, `-assignment-version`, optional branch/department), replacing any stale caller-supplied context headers; `http_list_specs_request_shape` proves the sent values, host and `accept` headers against the recording transport.

Client side: HTTP 401 and 403 both map to `ManufacturingError::Unauthorized`; screens render the sign-in-required block (`SIGN_IN_TEXT`, retryable). Denied record derivations surface as that error, never as an absent record: `http_get_records_denied_is_error_not_none` (401 spec derivation, 403 scenario derivation). List-level denial/transport proven by `http_unauthorized_maps_to_error`, `http_unavailable_on_transport_and_server_errors`, `error_lines_and_retry_flags`, `mock_failure_surfaces_error`.

Unproven: no test exercises a live signed-in, signed-out, wrong-holding or under-privileged role against the real gateway, so holding isolation, the finer code-derived matrix noted in §2 (`canWrite`/`canReview` for commands, `inventory.read`/`inventory.prepare` for initial-stock preparation, the three administer-settings tiers for J14–J16), and expiry/revocation are all unproven for this slice. Note also that 401 (unauthenticated) and 403 (authenticated but forbidden, e.g. missing `records.read`) are conflated into the same "session has expired, sign in again" screen text; a forbidden user is told to sign in again. Recorded as a code issue below, not fixed here.

### Data round-trip statement

Proven by the recording-transport and mock tests (recording-transport proof only): request shape (holding-scoped URLs `/api/v1/holdings/{slug}/manufacturing/specifications`, `/planning/workspace`; context-header replacement; `host`/`accept` pass-through in `http_list_specs_request_shape`); response parsing with strict malformed rejection to `Unavailable` — missing `data` envelope or missing/non-array `specifications`/`scenarios` collection (`http_missing_collection_is_unavailable`), and any row missing a required field or with a wrong-typed value (specification without `lines`, without `id`, string `batch_quantity_milli`; scenario without `shortages`, without `due_date`) (`http_malformed_rows_are_unavailable`); milli values preserved as `i64` through parsing (`10000`, `2500`, scenario `25000`) and display formatting (`qty_formats_milli_units`, grouped thousands, fixed 3 decimals); record derivation by single list read with found/absent distinction (`http_get_spec_derives_record_from_list`, `http_get_scenario_derives_record_from_workspace`, `http_get_records_missing_id_is_none`); list `404` → `NotFound` error (`http_not_found_list_maps_to_error`); local validation (empty slug/id) failing before any transport call for the slug case (`http_validation_errors_stay_local`, zero recorded calls).

Not proven and requiring live proof (live DB proof owed): every read against the real gateway and PostgreSQL (no live server is exercised by this crate's tests; `Rec`/`Mock` are in-process fakes whose fixtures were authored to the port's expected field names — `specifications[]` with `status`/`lines[]`/`operations[]`, `scenarios[]` with `status`/`shortages[]` — cross-checked against server code by reading, not by a live call); server-side holding/company scoping of returned rows; milli-quantity equality end-to-end against real rows. There are no writes in the slice, so no create/update/post round trip, expected-version/CAS rejection, idempotency/replay safety, retained-draft recovery, denial-leaves-no-partial-write, or re-read-after-write behavior is proven — the fake transport explicitly fails `POST` with "post is not used by reads". Any `-04` round-trip claim for mutations (order actions, QC, planning calculate/cancel/release/review, posting setup) remains entirely open.

### Known server gaps affecting journeys

- **No `GET`-by-id for specifications or scenarios.** The mounted read routes are exactly two: `GET /manufacturing/specifications` (`bom_router`, the full BOM register) and `GET /planning/workspace` (`planning_router`, scenarios plus recommendations/resources/calendar/allocations). There is no `/manufacturing/specifications/{id}` and no `/planning/scenarios/{id}` read, so `get_spec`/`get_scenario` derive records by listing and finding the id. The derivation is bounded, not silently truncated: the specification register is capped at `MAX_SPECIFICATIONS = 200` (`modules/manufacturing/server/src/domain/bom.rs`, adapter fetches bound+1 as a sentinel) and the planning workspace at `MAX_SCENARIOS = 200` (`modules/planning/server/src/domain/planning.rs`); exceeding either bound fails the whole read via `limit_exceeded()` (`MANUFACTURING_BOM_LIMIT` / `PLANNING_WORKSPACE_LIMIT`, `FailureKind::Unavailable` → HTTP 503). Within the bound the list is therefore complete-or-error, so an absent derivation result means "not in the complete bounded register", never "cut off". Costs remain: every record open re-reads the full register/workspace, and selecting a row in `SpecList`/`ScenarioList` issues a second list request for the derivation.
- **No GET workspace route for manufacturing orders.** The owner adapters expose order access only as writes: `POST /api/v1/holdings/{holding_slug}/manufacturing/orders/{id}/{action}` (`manufacturing_order_http_router`) and the production-root native order dispatch in `platform/composition/src/manufacturing.rs`. No `GET` orders list/detail route exists for this crate to consume, and the legacy presenter read (`productionWorkspace(a, "manufacturing")`, §2 J09) has no HTTP GET counterpart here. J09/J10 therefore cannot be started from this pattern without a new server read route (or an explicit reuse decision); they are absent remainders, not deferred derivations.
- **401/403 conflation (client-visible).** Permission denials (403, e.g. missing `records.read`) render the same sign-in-expired text as unauthenticated (401). See allowed/denied above.
- **List-404 masking in record derivation (client-visible).** `get_spec`/`get_scenario` map a `404` from the underlying list route to `Ok(None)`, so a route/holding-level 404 is indistinguishable from a genuinely absent record (`http_get_records_missing_id_is_none`, second half); list reads themselves map `404` to a `NotFound` error (`http_not_found_list_maps_to_error`). The user cannot tell "register unavailable" from "record does not exist" on the record screens.
- **Empty-id inconsistency (minor, client).** `SpecRecord`/`ScenarioRecord` screens short-circuit an empty id to `Ok(None)` (not-found block), while the port's `get_spec("")`/`get_scenario("")` return `Invalid` without a transport call. Both are safe (no write, no data), but the same input yields different states depending on entry point.

Code issues found during this review and deliberately not fixed (docs-only task): the 401/403 conflation, the list-404 masking in derivation, and the empty-id inconsistency above; plus the double-fetch on row selection in `SpecList`/`ScenarioList` (list + derivation re-list) noted under the bounded-derivation gap. No other defects were observed in the slice; strict parsing, malformed-row rejection and transport-error mapping behaved as tested.

### Recommendation: go / no-go for release review

**GO for release review of the pattern slice as a pattern; NO-GO for release of the Manufacturing product, for route retirement, or for any certification claim.**

The slice proves one repeatable read pattern — holding-scoped list + record open for specifications (via register derivation) and planning scenarios (via workspace derivation), with found/absent/malformed/denied/transport states — well enough to review as the pattern for the remaining families. That is the whole of the GO.

Blockers that keep Manufacturing itself out of release and keep every legacy Manufacturing/Planning route retained:

1. No live data round trip: zero tests against the real gateway/PostgreSQL; fixture field names unproven live; no write path exists to round-trip (recording-transport proof only, live DB proof owed).
2. Coverage is 2 list+record pairs slice-covered (J11 specifications, J12/J13 planning scenarios) plus home tiles (J08 partial) out of 17 journeys; manufacturing orders (J09/J10), posting settings (J15), initial-stock settings (J16), settings configuration (J14), entry/shell journeys (J01–J07) and the `@record` catch-all (J17) are absent remainders.
3. Server gaps above: no GET-by-id for specifications/scenarios (bounded list derivation instead), and no GET workspace route for orders at all.
4. Denied-role evidence is simulated (recorded 401/403), not live: no signed-out, wrong-holding, settings-tier or under-privileged live case has been run for this slice, and 403 renders misleading sign-in text.
5. No Shell-integration, window-context, desktop/mobile or accessibility evidence exists in this crate; the §5 entry-criteria gate above (including P04-READY) was not re-evaluated by this submission.

Reviewer next action: rerun the crate suite command above, then pick one allowed and one denied live case per the `-05` rule in §3 against a restored candidate holding before any readiness status changes. Until blockers 1–4 close, no Manufacturing journey may be retired per §4.

## 2026-12-17 lead acceptance update

REV-MANUFACTURING-04 added workflow coverage (committed 3ea492457804); REV-MANUFACTURING-05 passed every criterion by inspection but exited before its test run returned, so REV-MANUFACTURING-06 re-ran the suite: 33 passed, 0 failed (erpx-manufacturing-product-ui, container, CARGO_BUILD_JOBS=2). P05-MANUFACTURING-04 (Verify correctness) is done for the implemented slice. P05-MANUFACTURING-05 stays in review pending the live round trip.

Container verification (UI): 39 passed, 0 failed across 3 targets.
