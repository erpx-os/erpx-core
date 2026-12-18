# P05-SERVICE scope

Scope definition for `P05-SERVICE-01` on `codex/erpx-dioxus-foundation` (queue baseline `d1f9fee6ee`, checkout HEAD `032d25f17f` at discovery). The [queue](../queue.json) tracks `P05-SERVICE-01` through `-05` as `planned`. This document defines scope only; it cites no Dioxus code, because none exists for SERVICE yet. Every journey below traces to a legacy intent row with `owner` `service` in [sales.csv](../intents/sales.csv) (24 of 272 rows) and to a Next.js file read in this checkout.

GOAL.md delivery sequence, P05 row: run all registered product families in parallel where independent; for each family complete its five tasks in order from scope through standalone use, Shell integration, correctness and release review; trace real user journeys to legacy intent, test allowed and denied roles and verify data round trips; a scaffold or screenshot alone cannot close a product.

Two source gaps bound what this scope can claim, recorded here instead of guessed:

- There is no dedicated P05 chapter in [production-plan.md](../../../production-plan.md). Its Foundation section points to [GOAL.md](../../../../GOAL.md) and the [queue](../queue.json); the five-task P05 shape comes from GOAL.md and the queue. The plan's dated Field Service migration history is background only and is not used as journey evidence below.
- There is no `contracts/next/` directory in this checkout (`contracts/` holds only `modules/` and `plugins/`). Behaviour for this family is evidenced by the generated contracts in `platform/contracts/src/field-service-*.generated.ts` plus the routes, presenters and owner adapters cited below. No claim rests on a contracts-next file.

## 1. Family-to-owner mapping

The SERVICE product is the field-service workflow: agreements, service orders (jobs), dispatch, parts reservation/issue, visit evidence and independent billing release, with operations exceptions, collaboration linking and parts/initial-stock setup. Its intent owner is `service`, its product package is `service`, its app host is `service`, and its business owner module is `field-service`. It is not the SUPPORT family (`apps/support/`, `modules/support/`, `it.csv` owner `support`) and not the IT family (`it.csv` owner `it`); see the boundary rows below.

| Layer | Path | Role |
| --- | --- | --- |
| App host | `apps/service/` (`@erpx/app-service`) | Next.js app shell. 20 `page.tsx` files and 2 `route.ts` files under `apps/service/src/app/`. Holding pages are one-line re-exports of the product package, e.g. `apps/service/src/app/holdings/[holdingSlug]/services/field-service/page.tsx` re-exports `@erpx/product-service-ui/routes/holdings/[holdingSlug]/services/field-service/page`. App-only entries: `login/page.tsx`, `page.tsx`, `product-entry/page.tsx`, `choose-work-role/page.tsx`, `layout.tsx`, `holdings/[holdingSlug]/layout.tsx`, `launch/route.ts`, `account/continue/route.ts`, `proxy.ts`. Dependencies: `@erpx/product-service-ui`, `@erpx/platform-workplace`, `@erpx/work-projection-server`, `@erpx/platform-contracts`. |
| Product assembly | `products/service/ui/` (`@erpx/product-service-ui`) | Canonical SERVICE holding routes: 16 `page.tsx` files under `products/service/ui/src/routes/holdings/[holdingSlug]/services/field-service/...`, mirrored under `@record/...` drawer routes, plus `products/service/ui/src/lib/parts-setup-context.ts`. Unlike Finance, an assembly entry exists and `-02`/`-03` reuse it as the navigation source. |
| Owner UI (components + native transport) | `modules/field-service/ui/` (`@erpx/field-service-ui`) | No `routes/` tree; routes live in the product package. 26 files under `modules/field-service/ui/src/`: 10 components (`field-service-console.tsx`, `customer-preparation.tsx`, `parts-setup.tsx`, `initial-physical-stock-count.tsx`, `service-navigation.tsx`, `service-reference-fields.tsx`, `service-spare-form.tsx`, `parts-entry-link.tsx`, `service-editor-context.ts`, `use-field-service-command.ts`), 10 `lib/` command/model helpers, 3 server adapters under `adapters/server/` (`native-workspace.ts`, `native-parts-setup.ts`, `native-initial-count.ts`) and 3 public facades under `public/` (`native-workspace.ts`, `native-parts-setup.ts`, `native-initial-count.ts`). The presenters call the facades, e.g. `nativeServiceWorkspace` / `nativeServiceDetail`, `nativePartsSetup`, `nativeFieldOperations`, `requiredNativeFieldSupportRead`. |
| Owner server (Rust only) | `modules/field-service/server/` (`@erpx/field-service-server`, crate `erpx-field-service-server`) | 0 TS files and 93 Rust files under `modules/field-service/server/src/` (`lib.rs` exposes `adapters`, `application`, `domain`, `public`). There is no TypeScript owner server to retire; retained TS for this family is UI and transport only. The KPI run at discovery lists no `field-service` owner row because its TS file count is 0. |
| Presenters (shared workplace) | `platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/field-service/` | 2 `screen.tsx` files render the workspace: `screen.tsx` (field-service home with service-order list, customer preparation and parts entry) and `[id]/screen.tsx` (one service order with visit files, parts, consumptions, immutable history and billing release). Both call `requireWorkContext` / `publicScope` from `@erpx/identity-access-server/public/authorization` and the native facades above; `[id]/screen.tsx` also gates Finance links behind `hasPermission(a,"finance.read")`. Operations and collaboration screens are rendered by the product pages themselves via `@erpx/operations-ui` and `@erpx/collaboration-ui` consoles, not by `_presenters/`. |
| Workplace `services/` routes (not SERVICE) | `platform/workplace/src/routes/holdings/[holdingSlug]/services/` | Holds `assets/maintenance`, `assets/plans`, `assets/register` and `legal` screens for the ASSETS and LEGAL families, plus `services/page.tsx`. These paths share the `services` URL prefix but are outside the SERVICE boundary; `-02` must not claim them. |
| API surface | None in tree | No `route.ts` handler exists under `apps/service/src/app/` beyond `launch` and `account/continue`, none under `products/service/ui/`, and no field-service handler was found under `platform/workplace/src/routes/api/`. Data flows server-side through the native facades to env-configured Rust endpoints, e.g. `native-workspace.ts` reads `/api/v1/holdings/{slug}/field-service/workspace` and `/api/v1/holdings/{slug}/field-service/orders/{id}/detail` only when `ERPX_NATIVE_FIELD_SERVICE_WORKSPACE_CONFIG` / `ERPX_NATIVE_FIELD_SERVICE_DETAIL_CONFIG` are set, otherwise the presenter fails closed with `NATIVE_SERVICE_UNAVAILABLE` (503). Operations/collaboration consoles post to `/api/v1{base}/field-service/operations` and `/api/v1{base}/field-service/collaboration`. Verify the live mount before `-02` (see §5). |
| Contracts | `platform/contracts/src/field-service-reserve.generated.ts`, `field-service-initial-count.generated.ts`, `field-service-attachment-intake.generated.ts`, `field-attachment.generated.ts`, `commercial-service.generated.ts`; `contracts/modules/backend-modules.json`, `contracts/modules/ui-modules.json` | Generated reserve, initial-count and attachment contracts consumed by the owner UI. There is no `contracts/next/` directory; this row replaces that reference. |
| Intent map | `docs/status/foundation/intents/sales.csv` (owner `service`, 24 rows) | No dedicated `service.csv` exists. The directory holds `account.csv`, `finance.csv`, `it.csv`, `people.csv`, `pms.csv`, `pos.csv` and `sales.csv` only. SERVICE shares `sales.csv` with sales, supply, manufacturing, assets and projects; filter by `owner == "service"`. |
| Boundary: SUPPORT | `apps/support/` (31 `page.tsx`), `modules/support/server/`, `modules/support/ui/`, `it.csv` owner `support` (35 rows) | Service-desk tickets, sessions, incidents and support cases are the separate `P05-SUPPORT` family. The one SERVICE support surface (§2 J11) is a field-service readback whose page states canonical changes continue elsewhere; it does not make SUPPORT screens part of SERVICE. |
| Boundary: IT | `it.csv` owner `it` (55 rows) | Technology administration (directory, IAM groups, policies, packages) is the separate `P05-IT` family. No IT journey is claimed here. |
| Cross-owner dependencies | `modules/identity-access/`, `modules/finance/`, `modules/inventory/`, `modules/commerce/`, `modules/collaboration/`, `modules/operations/`, `modules/records/`, `modules/files/`, `modules/work-projection/` | Presenters and product pages depend on identity work context, Finance journals/invoices for consumptions and billing, inventory stock for parts, operations and collaboration consoles, Records drawer targets and Files visit attachments. Each dependency keeps working through `-05` (§4). |

## 2. User-journey inventory

Counts from `docs/status/foundation/intents/sales.csv` filtered to `owner == "service"` (24 rows): 9 field-service-member rows (jobs list/detail/sections, operations list/detail, collaboration list, support ticket), 7 settings-administrator rows (1 generic settings, 2 parts settings, 4 initial-stock settings), and 8 app entry/shell rows (sign-in, continue, launch, 2 workspace entries, work-role picker, 2 layout shells). All 24 rows are GET (open/list/home/entry) intents; there are no create/save command intents in the CSV. Record rows repeat one record across presentation variants — full page, record pane/drawer, and requested section — so the 13 principal journeys below group those variants. Every journey traces to a `case_id` read from `sales.csv` and a Next.js file present in this checkout.

| # | Journey | Legacy intent source ([sales.csv](../intents/sales.csv), owner `service`) | Current Next.js implementation |
| --- | --- | --- | --- |
| J01 | Sign-in form; anonymous visitor authenticates to reach the SERVICE host; no holding data exposed by the form itself | `T-c604c5efa313` | `apps/service/src/app/login/page.tsx` re-exports `@erpx/platform-workplace/routes/login/page` |
| J02 | Continue a signed-in user through an account-switcher handoff into the chosen account workspace, exactly once | `T-ca1ff24907e7` | `apps/service/src/app/account/continue/route.ts` (`accountContinueRequest` from `@erpx/work-projection-server/public/account-switcher`) |
| J03 | Launch: route a signed-in browser (GET or POST) to its holding workspace or to work-role recovery | `T-e1a62f74eb10` | `apps/service/src/app/launch/route.ts` re-exports GET/POST from `@erpx/platform-workplace/routes/launch/route` |
| J04 | Workspace entry at app root and product-entry; signed-in member proceeds to the holding workspace | `T-9b0f2db966dc`, `T-087f1c402886` | `apps/service/src/app/page.tsx` and `apps/service/src/app/product-entry/page.tsx`, both delegating to `@erpx/platform-workplace/entries/workspace` |
| J05 | Work-role picker; signed-in user views available roles and enters the chosen product surface | `T-838fea080b0e` | `apps/service/src/app/choose-work-role/page.tsx` re-exports `@erpx/platform-workplace/routes/choose-work-role/page` |
| J06 | App shells: root shell for every page and holding shell framing nested holding pages for the target holding only | `T-673ba3642429`, `T-1745e5739750` | `apps/service/src/app/layout.tsx` (delegates to `@erpx/platform-workplace/routes/layout`); `apps/service/src/app/holdings/[holdingSlug]/layout.tsx` (delegates to workplace holding layout) |
| J07 | Field-service home (jobs list): service-order list with customer preparation and, for stock/finance roles, parts-setup entry | `T-358dacb0bc13` | `products/service/ui/src/routes/holdings/[holdingSlug]/services/field-service/page.tsx` → presenter `_presenters/field-service/screen.tsx` (`nativeServiceWorkspace`); app mirror `apps/service/src/app/holdings/[holdingSlug]/services/field-service/page.tsx` |
| J08 | Service-order (job) detail: full page, requested record section, and record-pane/drawer variants of the same order, with visit files, parts, history and billing release | `T-816b5dc8c57f`, `T-91a3bbe9a0ea`, `T-34638c7205c8`, `T-4bdbd901c434` | Full page and section: `products/.../field-service/[id]/page.tsx` and `[id]/[recordSection]/page.tsx` (validate `recordSections["field_service"]`, else `notFound()`, then delegate to `_presenters/field-service/screen.tsx` in detail mode with `detailKind`/`detailId`). Drawer: `products/.../@record/services/field-service/[id]/page.tsx` and `[id]/[recordSection]/page.tsx` → `_presenters/field-service/[id]/screen.tsx` (`nativeServiceDetail`) inside `RecordDetailBoundary`. App mirrors under `apps/service/src/app/holdings/[holdingSlug]/...` for both forms. |
| J09 | Field operational exceptions: list and one exception detail with history and accountable actions | `T-d8f1cd8d3326`, `T-6c530307c3b1` | `products/.../field-service/operations/page.tsx` (`nativeFieldOperations` + `OperationsConsole`, command URL `/api/v1{base}/field-service/operations`, source kind `field_service_order`) and `operations/[id]/page.tsx` (`nativeFieldOperationsDetail`); app mirrors likewise |
| J10 | Field collaboration list: link service orders and route accountable actions with authorized source records | `T-9b4c07063434` | `products/.../field-service/collaboration/page.tsx` (`nativeFieldCollaboration` + `CollaborationWorkConsole`, command URL `/api/v1{base}/field-service/collaboration`); app mirror likewise |
| J11 | Field-service support-ticket detail readback: title, status, version and issue for the linked support case; read-only from this surface | `T-58f41e8f777a` | `products/.../field-service/support/[ticketId]/page.tsx` (`requiredNativeFieldSupportRead`; view model `canWork:false`, page text directs changes to Field Service or the Support workspace); app mirror likewise |
| J12 | Field-service settings and parts settings: administrator views posting-setup mapping, prerequisites and stock; settings home opens the parts workflow | `T-33c5b37b09c4`, `T-f47023ee6528`, `T-85e4b9c94c84` | `products/.../field-service/settings/page.tsx` re-exports the parts page; `products/.../field-service/settings/parts/page.tsx` (`nativePartsSetup` + `nativePartsPrerequisites` + `nativePartsStock` → `ServiceParts`); app mirrors likewise. The `@record/.../settings/parts/page.tsx` drawer slot renders an empty component (`EmptyServicePartsRecord` returns `null`); see Gaps. |
| J13 | Initial-stock settings: administrator views the selection/list and one named count record with its flow | `T-02024cce632b`, `T-ed42eb94c37b`, `T-61c565000c8e`, `T-a3fb8df110fe` | `products/.../field-service/settings/initial-stock/page.tsx` (`nativeInitialCount` selection → `ServiceInitialPhysicalStockCount`) and `settings/initial-stock/[id]/page.tsx` (record + flow reads); app mirrors likewise. Both `@record/.../settings/initial-stock` drawer slots render empty components returning `null`; see Gaps. |

No journey above is invented: each cites an intent `case_id` read from [sales.csv](../intents/sales.csv) and a route/presenter file present in this checkout. The remaining rows are presentation variants (full page vs record pane vs requested section) of J08, J12 and J13.

### Gaps and conflicts in intent sources

- **GET-only intents.** The CSV covers open/list/entry only. Agreement create/review, request/order create, reserve/issue, visit start/complete/recovery, billing release, parts-setup writes, initial-count writes and operations/collaboration commands have no intent rows; their behaviour must be scoped from `FieldServiceConsole` native flags, `use-field-service-command.ts` and the server adapters in `-02`, not from the CSV. J07/J08 assert only viewing and navigation; `-02` owns the write round trips (§3).
- **Empty drawer slots for settings.** Intents `T-85e4b9c94c84`, `T-ed42eb94c37b` and `T-a3fb8df110fe` expect record-pane loads, but `products/service/ui/src/routes/holdings/[holdingSlug]/@record/services/field-service/settings/parts/page.tsx` and both `@record/.../settings/initial-stock` pages render `null` with comments stating the named page owns its content. `-02` must either implement the drawer variants or record the full-page-only behaviour as the preserved outcome with reviewer approval; do not claim drawer parity today.
- **Two detail presenters.** Full-page job detail delegates to the list presenter `screen.tsx` in detail mode, while the drawer delegates to `[id]/screen.tsx`. They are different code paths to the same `nativeServiceDetail` data; `-04` must test both, because fixing one does not prove the other.
- **Permission split is real but coarse.** Jobs/operations/collaboration/support require a signed-in holding member authorised for field service (9 rows); settings require an authorised settings administrator and deny ordinary members (7 rows); entry/shell rows follow sign-in and work-role rules (8 rows). Finer splits (technician vs dispatcher vs billing approver, stock vs finance parts-setup roles) are not in the intent map; the home presenter derives stock/finance parts entry from `inventory.read/prepare` and `finance.read` plus `finance.write|approve`, and `-02` must derive the denied-role matrix from those presenter checks before claiming coverage.
- **Native-read gating.** Workspace, detail, parts-setup, prerequisites, stock, initial-count, operations, collaboration and support reads fail closed (503 `NATIVE_SERVICE_UNAVAILABLE` or `pageError`) when their `ERPX_NATIVE_FIELD_SERVICE_*_CONFIG` env values are unset. The tree does not prove which mounts the running gateway provides; verify live before pointing Dioxus clients anywhere (§5).
- **SUPPORT seam.** J11 reads a support case but cannot work it (`canWork:false`). Whether the case is managed in Field Service (`managedInFieldService`) decides where changes continue. `-02`/`-03` must preserve that routing text and link behaviour instead of building a second support-case editor inside SERVICE.

## 3. Dioxus scope for `-02` to `-05`

Shared constraints for all four tasks: one Dioxus business UI for standalone and Shell; company, branch and role independent per window; preserve user outcomes, permissions, links and data; long forms use a right drawer in the legacy UI and must keep deep links (`/holdings/[holdingSlug]/services/field-service/...`, `[recordSection]` segments and `@record` drawer forms) working in Dioxus navigation. Data round trip for every mutation journey means: Dioxus command → existing Rust field-service owner (`erpx-field-service-server`) or its successor port → PostgreSQL → re-read shows the change, with idempotency/replay safety. A screenshot or in-memory fixture cannot close any task (GOAL.md P05 row).

### `-02` Standalone use

- Surfaces: J01–J06 entry/shell as standalone Dioxus screens (web + macOS, Blitz primary, DOM fallback); J07 home/jobs list; J08 order detail in full-page and drawer forms; J12 parts settings and J13 initial-stock list/detail as full pages. J09/J10/J11 read surfaces are included as read-only standalone screens where their owner reads are already mounted; their accountable-action writes follow in `-04`.
- Data round trips: sign-in → return destination (J01/J02); launch/role choice → holding workspace (J03–J05); jobs list → order detail → visit/parts action via the console command surface → detail re-read shows the new version/history (J07/J08); parts settings read → submit mapping/prerequisite change → re-read (J12); initial-stock selection → count record/flow re-read (J13). Each round trip must work against the real Holding upstream on an isolated dev port, never the active gateway, and must fail closed with no partial write when the native mount is unconfigured.
- Allowed/denied: authorised field-service member allowed (sees only that holding, company, branch and department scope); signed-out redirected to sign-in with sanitized return; wrong-holding actor denied with no field-service data leaked; ordinary (non-administrator) member denied settings pages with no settings values leaked; unknown record or section shows not-found (`notFound()` semantics) and writes nothing; native-unavailable and list-load failures show an error and write nothing.

### `-03` Open in ERPX (Shell integration)

- Surfaces: J06 shell replaced by the shared Shell host; J07 home as a role-allowed start page (Tiles + Inbox deep link); J08 drawer resolution inside Shell windows; J09 exception and J10 collaboration links opened from Shell; J11 support readback linked from the Shell Support context without becoming a SUPPORT editor.
- Data round trips: Shell launch with selected company/branch/role context → field-service home → open order in a detached window → mutate (e.g. visit completion or parts issue) → close and reopen from Shell Inbox shows persisted state; window context switches do not leak company/branch/role across windows; Finance journal/invoice links from order consumptions and billing release open only with `finance.read` and resolve to the same records.
- Allowed/denied: only role-allowed start pages offered; a role without field-service entitlement gets no SERVICE tile/link and direct deep link denies without data; settings deep links deny ordinary members even from a stale Shell cache; revoked/expired grant denies (trust freshness per P03-CAT).

### `-04` Verify correctness

- Surfaces: complete J08 section matrix for every `recordSections["field_service"]` section in full-page and drawer forms; J09 operations detail history, J10 collaboration linking, J11 both `managedInFieldService` branches, J12 prerequisites/stock states and J13 record-plus-flow states; keyboard/screen-reader/reduced-motion/empty/error/offline states at narrow/medium/wide widths (GOAL.md P05 evidence rule); visit-file purposes (site photo, technician report, signed job sheet, exception evidence) against the Files targets.
- Data round trips: for each command family (agreement, request/order, reserve/issue, visit start/exception/resume/complete, billing release, parts setup, initial count, operations and collaboration actions), create/update via Dioxus, verify by independent re-read (SQL or legacy Next read of the same holding), verify denial leaves no partial write, and verify replay of the same command (same idempotency key) creates no duplicate and steps the version at most once. Money and quantity fields round-trip in minor/milli units (`amount_minor`, `quantity_milli`, `value_minor` as rendered by the detail presenter); billing release must still produce the linked Finance invoice/journal the legacy detail links to.
- Allowed/denied: matrix per journey — authorised field-service role allowed; signed-out, wrong-holding, ordinary-member-on-settings, and stock/finance parts-entry role mismatches denied; denied cases assert both the refusal and the absence of data/write side effects, including no Finance link leakage without `finance.read`.

### `-05` Submit for release review

- Surfaces: per-product readiness matrix row for SERVICE (install, N/N−1 upgrade, restore/data comparison), release notes, known issues, support instructions. No new screens; `-05` packages `-02`–`-04` evidence.
- Data round trips: rerun the `-04` round-trip suite on the release candidate binary against a restored backup; compare counts/sums for service orders, visit history versions, parts reservations/consumptions and billing releases before/after upgrade.
- Allowed/denied: reviewer reruns one allowed and one denied case per family from §2 on the candidate; any gap keeps the task open. `-05` records readiness and approval status separately and never infers release authorization (GOAL.md P08 rule applied early).

## 4. Retained TypeScript consumers and retirement criteria

Retained TS that must keep working until Dioxus proves replacement, per GOAL.md ("Retire a legacy route only after proving its replacement"). Unlike Finance, the field-service owner server is already Rust-only (0 TS files); what remains in TypeScript is the app host, product routes, presenters, components and native-transport adapters.

- `apps/service/` (20 pages, 2 route handlers) and `products/service/ui/src/routes/` (16 pages) — the entire legacy SERVICE UI. Retire per journey, never wholesale.
- `platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/field-service/` (2 screens) — server-rendered home/detail calling `@erpx/field-service-ui/public/native-workspace` and gated by `requireWorkContext`.
- `modules/field-service/ui/src/` (26 files) — components (`FieldServiceConsole`, `ServiceParts`, `ServiceInitialPhysicalStockCount`, customer preparation), command helpers and the env-gated native adapters (`native-workspace`, `native-parts-setup`, `native-initial-count`). Deleting any adapter before Dioxus parity breaks its presenter/product page.
- Cross-owner consumers importing field-service packages (must keep working through `-05`): `modules/assets/ui/src/components/asset-maintenance-console.tsx`; `modules/people-payroll/ui/src/components/people-navigation.tsx`; `modules/records/ui/src/components/loaders/modules--field-service-console.tsx`; `platform/workplace/src/lib/service-count-native-command.ts` and `service-count-native-read.ts`; presenters `_presenters/collaboration/screen.tsx`, `_presenters/operations/screen.tsx`, `_presenters/operations/[id]/screen.tsx`, `_presenters/routine-templates/screen.tsx` (plus the two field-service presenters above). Full importer list is reproducible by the §6 grep (11 files outside `modules/field-service`, `products/service` and `apps/service` at discovery).
- Native execution state at discovery: `bun scripts/testing/ts-execution-kpi.ts` reports TOTAL `executeCommand: 0` with no `field-service` owner row, and `bun scripts/testing/ts-sql-execution-audit.ts --check` reports `TS_SQL_EXECUTION_AUDIT:0`. There is no TS writer to delete in the owner server; retirement here means UI/presenter/adapter deletion after Dioxus parity, with the KPI/audit counts staying at 0.

Retirement criteria (all required per journey before its Next route/presenter may be deleted):

1. Dioxus replacement passes the §3 round trip for that journey on the same holding data, including allowed, denied (signed-out/wrong-holding/ordinary-on-settings/under-privileged) and not-found/error cases, and the settings drawer question (J12/J13 empty slots) is resolved explicitly.
2. Deep links preserved: legacy `/holdings/[holdingSlug]/services/field-service/...` URLs (including `@record` drawer and `[recordSection]` forms) resolve in Dioxus or redirect without data loss.
3. At least one independent re-read (legacy Next or SQL) confirms Dioxus writes; fixture/screenshot evidence alone never retires a route.
4. No remaining importer of the specific TS symbol (grep evidence attached); shared symbols (native facades, `FieldServiceConsole`, parts-setup context) retire only when their last consumer retires.
5. `bun run typecheck`, `bun run structure:check` and the execution audits (`TS_SQL_EXECUTION_AUDIT:0`, `executeCommand: 0`) still pass after deletion.

## 5. Entry criteria for `-02`, blockers and risks

Entry criteria (all must hold before `-02` dispatch):

- [ ] **P04-READY gate (GOAL.md P04 row):** reviewed P04-READY evidence exists before dispatching product implementation. In the queue, `P04-READY` ("Certify the shared base for per-app teams") is still `planned`, as are `P04-LOGIN`, `P04-SHELL` and `P04-LOCAL`. `-02` must not start until P04-READY is reviewed and closed; this scope doc (`-01`) is the only SERVICE task allowed before the gate.
- [ ] First-administrator bootstrap, branch/organization login, offline expiry, role-specific Tiles/Inbox, deep links and isolated window contexts verified under P04 (GOAL.md P04 row); macOS Local, Server and free LAN modes exercised.
- [ ] P03 runtime proven for the Shell host SERVICE will open in (gateway auth/denial/replay/logout, signed install/trust, Blitz + DOM fallback) per [p03.md](p03.md); open P03 items there remain blockers for `-03` even if `-02` standalone proceeds.
- [ ] Live native mount verified (see §2 gap): reviewer confirms which `ERPX_NATIVE_FIELD_SERVICE_*_CONFIG` endpoints the running dev gateway (port 3100) actually serves — workspace, detail, parts setup/prerequisites/stock, initial count, operations, collaboration, support read and customer preparation — before Dioxus clients are pointed anywhere. Unmounted reads must fail closed in Dioxus exactly as the presenters fail closed today.
- [ ] Finer denied-role matrix derived from presenter checks (`requireWorkContext`, `hasPermission` for `inventory.read/prepare` and `finance.read/write/approve`, module gates for collaboration/operations) and recorded; the CSV permissions alone are insufficient for `-04`.
- [ ] Settings drawer decision recorded (implement `@record` settings variants or preserve full-page-only), because J12/J13 intent rows and current Next behaviour disagree.

Blockers at discovery: P04-READY `planned` (hard gate); no SERVICE Dioxus crate/screen exists yet; native-read mount inventory unverified live.

Risks:

- **Lifecycle breadth.** One order spans agreement, dispatch, parts, visit evidence, Files attachments, consumptions and billing release across Finance/Inventory/Records. A screen-by-screen port that treats detail as read-only will miss the version-stepping round trips. Mitigate by journey-at-a-time retirement (§4); `-02` proves the full loop on one order.
- **Settings permission trap.** Treating settings as ordinary field-service reads would leak posting-setup and stock values to non-administrators. The CSV already denies ordinary members; `-02`/`-04` must assert it.
- **Drawer/section fidelity.** `@record` parallel routes, `[recordSection]` segments and the empty settings slots are load-bearing URLs; losing or inventing them breaks bookmarks and cross-app links even if screens look identical.
- **Finance seam.** Consumptions carry `journal_status` and billing release links to a Finance invoice/journal gated by `finance.read`. A Dioxus port that reformats money/quantities or drops the journal link corrupts the round trip; `-04` must assert minor/milli-unit equality and link resolution.
- **SUPPORT confusion.** Building support-case editing into SERVICE would duplicate the SUPPORT family and break the `managedInFieldService` routing. Keep J11 read-only.

## 6. Evidence commands

Rerun from the repository root to confirm today's claims. Bun is at `~/.bun/bin/bun` (1.4.3).

```bash
# Queue state: P04-READY and P05-SERVICE-01..05 all planned; baseline/branch
python3 -c "import json; q=json.load(open('docs/status/foundation/queue.json')); print(q['branch'], q['baseline']); [print(t) for t in q['tasks'] if t['id']=='P04-READY' or t['id'].startswith('P05-SERVICE')]"
git rev-parse --short HEAD && git branch --show-current

# Intent inventory: sales.csv 272 rows total; owner service = 24 rows (9 field-service, 7 settings-admin, 8 entry/shell)
wc -l docs/status/foundation/intents/sales.csv
python3 -c "import csv,collections; rows=list(csv.DictReader(open('docs/status/foundation/intents/sales.csv'))); svc=[r for r in rows if r['owner']=='service']; print(len(rows), len(svc)); print(collections.Counter(r['permission'] for r in svc)); [print(r['case_id'], r['intent'][:80]) for r in svc]"
ls docs/status/foundation/intents/   # no service.csv; contracts/next absence:
ls contracts/; ls contracts/next 2>&1

# Route/presenter/server counts: 20 app pages + 2 handlers, 16 product pages, 2 presenters, 26 owner-UI files, 0 TS + 93 RS server files
find apps/service/src/app -name 'page.tsx' | wc -l; find apps/service/src/app -name 'route.ts' | wc -l
find products/service/ui/src/routes -name 'page.tsx' | wc -l
find "platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/field-service" -name 'screen.tsx' | wc -l
find modules/field-service/ui/src -type f | wc -l
find modules/field-service/server/src -name '*.ts' | wc -l; find modules/field-service/server/src -name '*.rs' | wc -l

# Native execution state: executeCommand 0 (no field-service KPI row); strict audit 0
bun scripts/testing/ts-execution-kpi.ts
bun scripts/testing/ts-sql-execution-audit.ts --check

# Cross-owner TS consumers of field-service (11 files outside the SERVICE tree)
grep -rl "@erpx/field-service-server\|@erpx/field-service-ui\|@erpx/product-service-ui" --include="*.ts" --include="*.tsx" modules apps platform products | grep -v node_modules | grep -v "modules/field-service" | grep -v "products/service" | grep -v "apps/service"

# Spot-check the J07/J08/J12 wiring claimed in §1-2
cat "products/service/ui/src/routes/holdings/[holdingSlug]/services/field-service/page.tsx"
head -15 "platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/field-service/screen.tsx"
cat "products/service/ui/src/routes/holdings/[holdingSlug]/@record/services/field-service/settings/parts/page.tsx"
```

Expected results at discovery HEAD `032d25f17f`: queue lines show `P04-READY` and all five `P05-SERVICE-*` tasks `planned` on branch `codex/erpx-dioxus-foundation`; intent counts 272 total / 24 service; route counts 20/2/16/2/26; server counts 0/93; KPI TOTAL `executeCommand: 0` with no `field-service` owner row; audit prints `TS_SQL_EXECUTION_AUDIT:0`; importer grep lists the 11 files in §4; `ls contracts/next` fails (no such directory). Any mismatch falsifies the corresponding claim in this document and must be reconciled before `-02`.

## 7. Release review submission (P05-SERVICE-05)

Refresh of the stale submission text (which recorded HEAD `81f63f2437`, a read-only 4-method slice, and 21 tests). This text replaces it from live evidence at HEAD `6777bc0fd5` on `codex/erpx-dioxus-foundation`. The in-scope files (`products/service/ui-dioxus/src/{lib,port,screens}.rs`, `products/service/ui-dioxus/tests/screen_tests.rs`, `apps/launcher/src/service.rs`, `platform/ui/src/foundation.rs`) were modified in the working tree at inspection, and the container bind-mounts this checkout, so the run below tested that live tree, not committed HEAD alone. Submitting evidence for review is not certification and authorizes no release (see (e)).

Live slice, exactly: crate `erpx-service-product-ui` (`products/service/ui-dioxus/`, `port.rs` 4647 lines, `screens.rs` 6401 lines, `tests/screen_tests.rs` 3743 lines). `ServicePort` (`src/port.rs:391`) has 22 methods: 10 reads (`list_jobs`, `get_job`, `get_job_detail`, `dispatch_roster`, `list_exceptions`, `get_exception`, `get_exception_detail`, `get_support`, `open_context`, `list_collaboration`) and 12 writes (`reserve_part`, `visit_action`, `complete_visit`, `resume_visit`, `report_visit_exception`, `release_billing`, `exception_action`, `open_exception`, `create_relation`, `remove_relation`, `create_card`, `change_card`), all implemented by `HttpServicePort` with `GET`/`POST`, expected-version and idempotency-key bodies, and post-then-re-read verification. Screens (`src/screens.rs`, 7 exported): `ServiceHome`, `JobList`, `JobRecord`, `ExceptionList`, `ExceptionRecord`, `SupportRecord`, `CollaborationList`. Detail screens now render validated payloads J08 `parts`/`consumptions`/`history`/`stock`/`lots`/`billing` (as `line_of` rows), J09 source record + `history` + write/review access, and J11 `managedInFieldService` text + `history`.

Consumers as they exist now differ by host. Standalone `apps/launcher/src/service.rs` (`ServiceStandalone`, routed from `main.rs` `Product::Service`) wires all 7 screens as tabs (`Home`, `Jobs`, `Job`, `Exceptions`, `Exception`, `Support`, `Collaboration`); the three record tabs open `JobRecord`/`ExceptionRecord`/`SupportRecord` through manual number-lookup forms (trimmed id, 1–100 chars) on an `HttpServicePort` built from `select::stand("SERVICE")` + `live_transport()` + optional window context. That file carries 2 unit tests (tab key/label uniqueness, lookup bounds), not run by the family suite below. Shell `platform/ui/src/foundation.rs` (`ServicePanel`, `live_service_port()` from `live_config()`/`live_context()` with blocked-transport fallback) renders only 3 of the 7 screens (`ServiceHome`, `JobList`, `ExceptionList`), gated by `service_active()` (area `field_service` plus a server section or tile entitlement; two `foundation.rs` unit tests pin that gate, also not run below). No test in `screen_tests.rs` renders a Dioxus component (no `VirtualDom`/render harness in the file); screen helpers (`actions_for`, `queue_counts`, `filter_jobs`, draft validators, `exception_actions_for`, collab row/action helpers, `stamp`/`stamp_at`) are unit-tested directly.

Verbatim family suite for this submission (Foundation container, Docker context `colima-erpx-foundation`, `ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1`, `docker-compose -f .devcontainer/foundation/compose.yaml exec -T workspace`, `/workspace/erpx`, `ERPX_BUN_BIN=/usr/local/bin/bun CARGO_BUILD_JOBS=1 cargo test --locked -p erpx-service-product-ui --test screen_tests`, 99 passed, 0 failed; compile waited 13m14s on the shared build lock, tests ran in 0.02s; 2 warnings: unused `CollabPage` import at `screens.rs:8`, non-snake-case `ServiceHome` at `screens.rs:2731`):

```text
    Finished `test` profile [unoptimized] target(s) in 13m 14s
     Running tests/screen_tests.rs (target/debug/deps/screen_tests-bea3244553579fe4)

running 99 tests
test empty_slug_fails_closed_without_transport ... ok
test error_lines_and_retry_flags ... ok
test exception_actions_fail_closed_without_proven_actor_or_independence ... ok
test http_by_id_exception_detail_is_not_bounded_list ... ok
test context_department_without_branch_headers ... ok
test empty_pages_have_no_rows ... ok
test http_by_id_reads_preserve_not_found_denied_and_transport ... ok
test http_by_id_job_detail_is_not_bounded_list ... ok
test http_change_card_result_unknown_when_reread_stale ... ok
test http_change_card_validation_skips_network ... ok
test http_collab_create_relation_shape_and_conflict ... ok
test http_change_card_complete_posts_and_rereads ... ok
test http_collab_list_shape_and_parse ... ok
test http_change_card_forbidden_stops_after_post ... ok
test http_complete_visit_forbidden_stops_after_post ... ok
test http_complete_visit_validation_skips_network ... ok
test http_complete_visit_posts_then_rereads ... ok
test http_create_card_forbidden_stops_after_post ... ok
test http_complete_visit_result_unknown_when_reread_missing ... ok
test http_create_card_posts_and_rereads ... ok
test http_create_relation_result_unknown_on_receipt_mismatch ... ok
test http_create_relation_validation_skips_network ... ok
test http_create_card_result_unknown_on_receipt_mismatch ... ok
test http_denied_and_invalid_details_stay_errors ... ok
test http_create_card_validation_skips_network ... ok
test http_detail_reads_preserve_not_found_semantics ... ok
test http_detail_empty_id_stays_local ... ok
test http_exception_action_forbidden_stops_after_post ... ok
test http_detail_reads_map_transport_and_denied_errors ... ok
test http_exception_action_posts_then_rereads ... ok
test http_exception_action_result_unknown_when_reread_missing ... ok
test http_exception_detail_actor_and_resolver ... ok
test http_generic_404_detail_is_error_not_none ... ok
test http_get_exception_detail_full_fidelity ... ok
test http_get_exception_malformed_is_unavailable ... ok
test http_dispatch_roster_from_workspace ... ok
test http_get_exception_parse_detail ... ok
test http_get_job_parse_detail ... ok
test http_get_job_detail_full_fidelity ... ok
test http_exception_action_validation_skips_network ... ok
test http_get_job_malformed_is_unavailable ... ok
test http_list_exceptions_parse_page ... ok
test http_get_exception_missing_owner_or_policy_is_unavailable ... ok
test http_list_jobs_can_work_defaults_fail_closed ... ok
test http_list_exceptions_malformed_is_unavailable ... ok
test http_list_jobs_malformed_is_unavailable ... ok
test http_list_jobs_parse_page ... ok
test http_list_jobs_can_release_billing_defaults_fail_closed ... ok
test http_list_jobs_request_shape ... ok
test http_open_context_filters_to_published_field_policies ... ok
test http_open_context_malformed_is_unavailable ... ok
test http_open_exception_forbidden_stops_after_post ... ok
test http_open_exception_unknown_receipt_holds_replay_lock ... ok
test http_open_exception_posts_then_rereads ... ok
test http_release_billing_forbidden_stops_after_post ... ok
test http_open_exception_validation_skips_network ... ok
test http_release_billing_posts_then_rereads ... ok
test http_release_billing_result_unknown_when_reread_missing ... ok
test http_release_billing_validation_skips_network ... ok
test http_remove_relation_forbidden_stops_after_post ... ok
test http_not_found_detail_is_none ... ok
test http_remove_relation_result_unknown_when_still_present ... ok
test http_remove_relation_validation_skips_network ... ok
test http_remove_relation_posts_and_rereads_absent ... ok
test http_report_visit_exception_forbidden_stops_after_post ... ok
test http_report_visit_exception_result_unknown_when_reread_missing ... ok
test http_reserve_part_forbidden_stops_after_post ... ok
test http_reserve_part_posts_verifies_and_reads_back ... ok
test http_reserve_part_result_unknown_on_receipt_mismatch ... ok
test http_report_visit_exception_validation_skips_network ... ok
test http_report_visit_exception_posts_then_rereads ... ok
test http_reserve_part_validation_skips_network ... ok
test http_resume_visit_posts_then_rereads ... ok
test http_resume_visit_result_unknown_when_reread_missing ... ok
test http_resume_visit_forbidden_stops_after_post ... ok
test http_resume_visit_validation_skips_network ... ok
test http_support_not_found_denied_and_foreign_company ... ok
test http_support_request_shape_and_parse ... ok
test http_unauthenticated_and_forbidden_map_to_errors ... ok
test http_validation_errors_stay_local ... ok
test http_unavailable_on_transport_and_server_errors ... ok
test http_visit_forbidden_stops_after_post ... ok
test http_visit_result_unknown_when_reread_missing ... ok
test http_visit_validation_skips_network ... ok
test http_visit_schedule_posts_then_rereads ... ok
test mock_collab_list_rows_and_role_gated_actions ... ok
test mock_collab_mutations_return_key_bound_receipts ... ok
test mock_detail_roster_and_open_context_derive_from_records ... ok
test http_workspace_reads_map_transport_denied_and_not_found ... ok
test mock_exception_list_then_by_id_record ... ok
test mock_failure_surfaces_error ... ok
test mock_list_then_by_id_record ... ok
test mock_reserve_part_uses_detail_stock_and_role_gate ... ok
test mock_support_read_then_missing ... ok
test role_gated_action_sets_follow_status_and_rights ... ok
test stamp_formats_schedule ... ok
test standalone_no_context_sends_no_context_headers ... ok
test post_carries_context_headers_and_idempotency_key ... ok
test window_contexts_stay_independent ... ok

test result: ok. 99 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.02s
```

### (a) Journey-to-evidence

| Journey (§2) | Verdict | Evidence (methods / screens / tests in `products/service/ui-dioxus/tests/screen_tests.rs`) or absent remainder |
| --- | --- | --- |
| J01–J06 entry/shell/launch | Absent remainder in this crate | No login/entry/shell surface in the crate; standalone entry is the launcher host and Shell entry is shared `platform/ui` per §3. No evidence here |
| J07 jobs list (`T-358dacb0bc13`) | Covered (slice) | `list_jobs` (`GET .../field-service/workspace`, parses `data.orders[]`, fail-closed `can_work`/`can_release_billing` defaults); `JobList` (queue counts/filter), `ServiceHome` tiles. Tests: `http_list_jobs_parse_page`, `http_list_jobs_request_shape`, `http_list_jobs_can_work_defaults_fail_closed`, `http_list_jobs_can_release_billing_defaults_fail_closed`, `mock_list_then_by_id_record`. Remainder: customer preparation absent (only the completion `customer_confirmation` field exists); workspace `agreements`/`customers`/`assets`/`tickets`/`nodes` payloads still discarded (`people` is now consumed by roster/open-context) |
| J08 job detail + visit/parts/billing writes (`T-816b5dc8c57f` group) | Covered (slice, standalone; Shell list only) | `get_job`/`get_job_detail` full fidelity (`parts`/`consumptions`/`history`/`stock`/`lots`/`billing` rendered; `http_get_job_detail_full_fidelity`, `http_by_id_job_detail_is_not_bounded_list`); `JobList` inline detail + standalone `JobRecord` (launcher lookup tab). Writes with simulated post-then-re-read: `visit_action` schedule/dispatch/start, `complete_visit`, `resume_visit`, `report_visit_exception`, `reserve_part`, `release_billing` (each: posts-then-rereads, validation-skips-network, forbidden-stops-after-post, result-unknown variants). Remainder: `[recordSection]` variants and `@record` drawer resolution absent (no record-section code in crate, launcher, or Shell panel); visit-file upload/purposes absent (`can_edit_visit_files` rendered as a flag only); Finance journal/invoice links absent (no Finance reference in the crate); agreement/order creation absent |
| J09 operations exceptions (`T-d8f1cd8d3326`, `T-6c530307c3b1`) | Covered (slice) | `list_exceptions`/`get_exception`/`get_exception_detail` (source, history, write/review rendered); `ExceptionList` in both hosts, `ExceptionRecord` standalone-only; `exception_action` (11 actions) and `open_exception` writes. Tests: `http_list_exceptions_parse_page`, `http_get_exception_detail_full_fidelity`, `http_exception_action_posts_then_rereads`, `http_open_exception_posts_then_rereads` + validation/forbidden/result-unknown variants, `exception_actions_fail_closed_without_proven_actor_or_independence`. Remainder: Shell panel does not render `ExceptionRecord`; section/drawer variants absent as J08 |
| J10 collaboration list | Covered (slice, standalone only) | `list_collaboration`, `create_relation`, `remove_relation`, `create_card`, `change_card` (complete/reassign/cancel); `CollaborationList` wired only in the launcher. Tests: `http_collab_list_shape_and_parse`, `http_collab_create_relation_shape_and_conflict`, remove/create/change-card post-then-re-read + validation/forbidden/result-unknown variants, `mock_collab_*`. Remainder: not rendered in Shell |
| J11 support-ticket readback | Covered (slice, read-only, standalone only) | `get_support`; `SupportRecord` renders title/status/version/source/issue, both `managedInFieldService` branches (`support_managed_text`), and history. Tests: `http_support_request_shape_and_parse`, `http_support_not_found_denied_and_foreign_company`, `mock_support_read_then_missing`. Remainder: not rendered in Shell; stays read-only per §2 |
| J12 parts settings | Absent remainder | No parts-setup/prerequisites/stock-settings port method or screen (zero `parts-setup` hits in the crate). `reserve_part` is order parts reservation (J08), not the settings-administrator surface; the §5 denied matrix has no evidence here |
| J13 initial-stock settings | Absent remainder | No initial-physical-stock port method or screen (zero hits in the crate) |
| Agreements/customers/assets | Absent remainder | No create/read port kind for agreements or orders; workspace payload fields discarded (J07 remainder) |
| All writes | Covered (slice, simulated only) | The 12 write methods in the header paragraph, each with recording-transport post-then-re-read, local-validation, forbidden, and result-unknown tests named in J08–J10. No write has live evidence (see (c)) |

### (b) Allowed / denied roles

Allowed shaping (simulated): the port sends holding-scoped URLs with percent-escaped slug/id and context headers (`x-erpx-context-company`/`-assignment`/`-revision`/`-assignment-version`, optional branch/department), replacing stale caller context. Proven by `http_list_jobs_request_shape`, `standalone_no_context_sends_no_context_headers`, `context_department_without_branch_headers`, `window_contexts_stay_independent`, and `post_carries_context_headers_and_idempotency_key`. Role gates fail closed in helpers: `actions_for` (status + `can_work`), `reserve_open` (`can_use_parts`), `billing_release_open` (`can_release_billing`), `exception_actions_for` (proven actor/independence), `card_actions` (write/review) — `role_gated_action_sets_follow_status_and_rights`, `mock_reserve_part_uses_detail_stock_and_role_gate`, `http_list_jobs_can_work_defaults_fail_closed`, `http_list_jobs_can_release_billing_defaults_fail_closed`.

Denied handling is now split by status (`FetchError::into_error`, `port.rs`): 401 → `Unauthorized`, 403 → `Forbidden` (distinct permission text in `error_line`; the stale 401/403 conflation is fixed), 409 → `Conflict`, 400/422 → `Invalid`, 404 → `NotFound` (except code-aware detail `None`, (d)), transport/other 5xx → `Unavailable`. Evidence: `http_unauthenticated_and_forbidden_map_to_errors`, `http_denied_and_invalid_details_stay_errors`, `http_detail_reads_map_transport_and_denied_errors`, `http_workspace_reads_map_transport_denied_and_not_found`, `http_by_id_reads_preserve_not_found_denied_and_transport`, plus per-write `*_forbidden_stops_after_post` tests.

Unproven: no test exercises a live signed-in, signed-out, wrong-holding, ordinary-member-on-settings, stock/finance parts-entry, expired, or revoked actor against the real gateway, so holding/company/branch/department isolation, the §2 finer permission splits, Shell-cache denial, and trust freshness are all unproven for this slice; only the simulated status→error mapping and helper gates above are proven. The Shell `service_active` gate and the launcher lookup bounds are code-read with unit tests in their own files, not executed by this run.

### (c) Data round trips

Proven (recording transports `Rec`/`Map`/`SeqB` and the in-crate `Mock` only): request shape and context/idempotency headers; strict snake_case parsing with malformed → `Unavailable` across workspace, detail, roster, open-context, support, and collaboration reads; code-aware not-found (only the exact detail codes on 404 become `None`; a generic 404 stays an error, `http_generic_404_detail_is_error_not_none`); fail-closed flag defaults; and, for every write family, simulated post-then-re-read success, local validation before any transport call (`*_validation_skips_network`), forbidden stopping after the post, and result-unknown handling when the re-read is missing, mismatched, still present (remove-relation), or stale (change-card), including the open-exception replay hold (`http_open_exception_unknown_receipt_holds_replay_lock`).

Still owed and labeled unproven: any live round trip against PostgreSQL through a running server — no crate test touches the gateway or a database, and fixture field names were authored to the port's expected names and cross-checked by reading server code, not by a live call. Idempotency/replay, expected-version refusal, and denial-leaves-no-partial-write are therefore proven only as client-side simulated behaviour, not as server outcomes. No rendered DOM exists: no test renders any of the 7 screens, so loading/empty/error/denied visuals, `JobList` filtering UI, draft forms, and launcher lookup tabs are code-read only. Inline `#[test]` counts in `port.rs` (71) and `screens.rs` (33) by source count were not executed by this `--test screen_tests` run.

### (d) Server gaps and code issues (reported, not fixed here)

- Shell/standalone asymmetry is now the largest wiring gap: standalone renders 7 screens, Shell renders 3 (`ServicePanel` in `platform/ui/src/foundation.rs`). `JobRecord`, `ExceptionRecord`, `SupportRecord`, and `CollaborationList` have no Shell consumer; record/support tabs in the launcher need a manually typed number rather than list-row navigation (list-inline detail in `JobList`/`ExceptionList` does navigate by selection).
- No `[recordSection]` or `@record` drawer resolution exists in the crate, the launcher service screen, or the Shell panel (grep: no record-section handling in any of them), so the J08/J09 section matrix and drawer forms in §3 `-04` remain unproven even though full detail payloads now render.
- J12/J13 and agreement/order creation are absent from the port (see (a)); the settings-administrator denied matrix (§5) cannot be evidenced from this crate.
- Generic `NOT_FOUND` for unconfigured modes stays an honest error, not a false not-found: the port is code-aware (only 404 with the exact order/exception detail codes becomes `None` → not-found screen; generic/foreign/codeless 404 becomes `ServiceError::NotFound` → error block). The generic body still gives an operator no way to distinguish "unconfigured" from other routing misses; recorded, not fixed.
- Detail payloads are now rendered (the stale "validated then discarded" issue is fixed for parts/consumptions/history/stock/lots/billing, exception source/history, and support history), but visit files render only as an editable flag and billing renders as line rows with no Finance link resolution.
- Minor (code-read / build): 2 warnings in the run above (unused `CollabPage` import, non-snake-case `ServiceHome`); `ServiceHome` tiles show error text with no retry (only list/record screens use `fail_block` with retry). Fixed since the stale text: 401/403 conflation (distinct `Forbidden`), and `stamp()` now formats a UTC timestamp via `stamp_at` instead of raw epoch-millis.

### (e) Recommendation

GO to submit the expanded slice — J07 jobs, J08 job detail + visit/parts-reserve/billing-release writes, J09 exceptions + actions/open, J10 collaboration, J11 support readback (J07–J11 as scoped in (a)), with 99/99 simulated screen tests and full standalone wiring (7 screens) plus the 3-screen Shell panel — for release review as a pattern slice only. NO-GO for certifying or releasing the SERVICE family, for retiring any legacy route, or for any certification claim: J01–J06 shared entry, J08 `[recordSection]`/`@record`/visit-file/Finance-link rendering, J12 parts settings, J13 initial stock, agreement/order creation and customer preparation remain absent, and no allowed+denied live case or rendered-DOM evidence exists (§3 `-05`: any gap keeps the task open, not waived; §4 retirement criteria unmet). Blockers before family release review can pass: (1) live PostgreSQL round-trip witness on a candidate — rerun one allowed and one denied live case per the `-05` rule in §3 against a restored holding, including one write re-read by an independent path (SQL or legacy Next); (2) rendered-DOM/browser witness for the 7 screens (Blitz primary, Web fallback; narrow/medium/wide, keyboard, screen-reader, reduced-motion, loading/empty/error states per GOAL.md); (3) Shell wiring for `JobRecord`/`ExceptionRecord`/`SupportRecord`/`CollaborationList`, or an explicit reviewed decision that they are standalone-only; (4) J08 section matrix in full-page and drawer forms with visit-file purposes and Finance link resolution; (5) J12/J13 port methods + screens + the settings-administrator denied matrix from §5; (6) agreement/order creation and customer preparation, or an explicit reviewed exclusion; (7) a crate-wide candidate run (inline `port.rs`/`screens.rs` tests, launcher service tests, Shell gate tests) on the integrated tree. Reviewer next action: rerun the verbatim suite above, then execute blocker (1) before any readiness status changes. Until blockers close, no SERVICE journey may be retired per §4.
