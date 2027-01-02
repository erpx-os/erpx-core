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

Evidence refresh of 2026-12-18. This text replaces the prior section 7 (which recorded HEAD `6777bc0fd5`, a 22-method slice, and 99 screen tests). Current pushed state: HEAD `2f8ab91f96` on `codex/erpx-dioxus-foundation`, identical to the local `origin/codex/erpx-dioxus-foundation` ref; the latest pushed SERVICE commit is `1b0677554d` (`service ui: journey implementation [skip ci]`, 2026-12-18 16:12:53 +0700, verified ancestor of the origin ref by `git merge-base --is-ancestor`), touching only `products/service/ui-dioxus/src/{lib,port,screens}.rs`. At inspection the `products/service` tree matched HEAD; a concurrent lane has since added uncommitted `port.rs` changes (+404 lines observed at the end of this refresh) with no executed evidence yet. `platform/ui/src/foundation.rs` is likewise modified in the working tree (uncommitted Shell service wiring; see the leg table). Queue read today: `P04-READY` review, `P05-SERVICE-01` done, `-02` review, `-03` review, `-04` done, `-05` review. Submitting evidence for review is not certification and authorizes no release (see (e)).

Live slice today: crate `erpx-service-product-ui` (`products/service/ui-dioxus/`; `src/port.rs` 10387 lines, `src/screens.rs` 13465 lines, `tests/screen_tests.rs` 6978 lines, `tests/rendered_tests.rs` 821 lines, counted at inspection). The `ServicePort` trait (`src/port.rs:1012`) has 44 methods, including the prior 22 plus `issue_part`, `list_inbox`/`set_inbox_state`, `get_customer_preparation`/`create_customer`, `get_parts_setup`/`configure_parts_setup`/`confirm_parts_setup`, `get_initial_count`/`get_initial_count_record`/`get_initial_count_flow`/`create_initial_count`/`initial_count_action`/`assign_initial_count`, `create_stock_warehouse`/`create_stock_product`, and `get_agreement_workspace`/`create_agreement`/`agreement_review`/`create_request`/`order_create_source`/`create_order`. The crate exports 15 screens: `ServiceHome`, `JobList`, `JobRecord`, `ExceptionList`, `ExceptionRecord`, `SupportRecord`, `CustomerPreparationScreen`, `RequestScreen`, `OrderCreateScreen`, `AgreementScreen`, `PartsSetupScreen`, `InitialCountScreen`, `InitialCountRecordScreen`, `CollaborationList`, `InboxList`.

### Executed evidence by leg

Verdicts use only three values: `EXECUTED` (a lane ran it and the log/receipt record the result), `STATIC` (read/inspected today, not run), and `PENDING` (no executed evidence; the exact missing command is named). Receipts are the wrapper records in `.scratch/dev/managed-fleet/receipts/` (exit code only); counts below come from the matching logs in `.scratch/dev/managed-fleet/logs/`.

| Leg | Verdict | Executed evidence (citation) | Exact missing command if pending |
| --- | --- | --- | --- |
| Screen tests (simulated transport) | EXECUTED | `IMPL-SERVICE-JOURNEY-53` log + receipt (exit 0): 187 passed, 0 failed. Corroborated by `FIX-SERVICE-TESTS-51`: screen binary run directly, 187 passed, 0 failed | — |
| Rendered tests (VirtualDom render) | EXECUTED | `IMPL-SERVICE-JOURNEY-53`: 31 passed, 0 failed. Corroborated by `FIX-SERVICE-RENDER-36`: `test result: ok. 31 passed; 0 failed` for `--test rendered_tests` | — |
| Lib unit tests | EXECUTED | `IMPL-SERVICE-JOURNEY-53`: 158 passed, 0 failed (doc-tests 0; lane total 376 passed, 0 failed, superseding `FIX-SERVICE-TESTS-51` at 145 lib with rendered 30/1-failed, and `VFY-SERVICE-REV-47` compile failure fixed by `FIX-SERVICE-COMPILE-50`) | — |
| Live PostgreSQL round trip | PENDING | No executed pass exists. `RUN-SERVICE-LIVE-ROUND-TRIP-POSTGRES-42` exact counts: 0 passed, 0 failed (attempt 1 compile-killed by container OOM `sccache: Compiler killed by signal 9` before linking; attempt 2 unfinished at the wait limit; 2 of 5 permitted runs used). `IMPL-SERVICE-LIVE-24` likewise queued with no pass claimed. `IMPL-SERVICE-JOURNEY6-46` lists live round-trip verification as still incomplete | Container (context `colima-erpx-foundation`, `ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1`): `docker-compose -f .devcontainer/foundation/compose.yaml exec -T workspace bash -c 'cd /workspace/erpx && ERPX_BUN_BIN=/usr/local/bin/bun CARGO_BUILD_JOBS=1 ERPX_TEST_ADMIN_URL=postgresql://erpx_test_admin@127.0.0.1:5432/postgres cargo test --locked -p erpx-platform-composition --test service_live_round_trip_postgres -- --nocapture'` — rerun up to 3 more times (`RUN-SERVICE-LIVE-ROUND-TRIP-POSTGRES-42`) |
| Shell parity, pushed (HEAD) | STATIC (partial: 3 of 15) | Read today: `ServicePanel` at `platform/ui/src/foundation.rs:8997` (HEAD) renders only `ServiceHome`, `JobList`, `ExceptionList`, gated by `service_active` (`:563`) | Lead integration of the working-tree wiring (next row), then the `erpx-ui` run below |
| Shell parity, working tree | PENDING (runtime + commit) | STATIC part executed by inspection: `IMPL-SHELL-SERVICE-11` verified 15 of 15 crate screens wired in the working-tree `ServicePanel` (11 direct, 4 behind fail-closed ID entry); confirmed today: `ServiceScreen` enum at `foundation.rs:10864` carries 15 variants. Runtime part not executed: the lane's `cargo test --locked -p erpx-ui` had not finished at the 600 s limit, no counts reported; the file is still uncommitted | Container (context `colima-erpx-foundation`, key `checkout-arch-rust1.99.1`, `CARGO_BUILD_JOBS=1`): `cargo test --locked -p erpx-ui` (`IMPL-SHELL-SERVICE-11`); commit the `ServicePanel` wiring after it passes |
| Standalone launcher wiring | STATIC (lagging: 7 of 15; tests PENDING) | Read today: `apps/launcher/src/service.rs` renders the original 7 screens (`ServiceHome`, `JobList`, `JobRecord`, `ExceptionList`, `ExceptionRecord`, `SupportRecord`, `CollaborationList`; calls at lines 168–198); the 8 newer screens have no launcher tab. `REV2-SERVICE-25` records the launcher service tests queued and cut off with no output | Wire the 8 newer screens (lead lane), then container `cargo test --locked -p erpx-launcher service` (`REV2-SERVICE-25`) |
| Latest pushed family commit | EXECUTED (git) | `1b0677554d` above; `git log -- products/service ...` and the ancestor check were run read-only for this refresh | — |

### (a) Journey-to-evidence

Every row below is slice coverage against simulated transports only (leg table rows 1–3). No journey has live evidence until the PostgreSQL leg executes.

| Journey (§2) | Verdict | Evidence or absent remainder |
| --- | --- | --- |
| J01–J06 entry/shell/launch | Absent in this crate | No login/entry/launch surface among the 15 counted screens; entry remains the launcher host and shared `platform/ui` Shell. No evidence here |
| J07 jobs list | Covered (slice) | `list_jobs`/`get_job`/`get_job_detail`/`dispatch_roster`/`open_context`; `ServiceHome`/`JobList`/`JobRecord` screens. Customer preparation now has `CustomerPreparationScreen` plus `get_customer_preparation`/`create_customer` (prior remainder closed as slice code; live proof pending) |
| J08 job detail + visit/parts/billing writes | Covered (slice) | Detail payloads plus writes `visit_action`, `complete_visit`, `resume_visit`, `report_visit_exception`, `reserve_part`, `issue_part` (new in `IMPL-SERVICE-JOURNEY-53`, with dedicated `/{id}/issues/{key}` readback verification), `release_billing`. Remainder: `[recordSection]` and `@record` drawer resolution absent (grep today: no record-section handling in the crate, launcher, or `foundation.rs`); visit-file attachments still show only the editable flag (`IMPL-SERVICE-JOURNEY-53` remaining gaps); Finance journal/invoice links absent (grep today: no `finance` reference in `screens.rs`) |
| J09 operations exceptions | Covered (slice) | `list_exceptions`/`get_exception`/`get_exception_detail`, `exception_action`, `open_exception`; `ExceptionList`/`ExceptionRecord` screens. Section/drawer variants absent as J08 |
| J10 collaboration | Covered (slice) | `list_collaboration`, `create_relation`, `remove_relation`, `create_card`, `change_card`, plus `list_inbox`/`set_inbox_state`; `CollaborationList`/`InboxList` screens |
| J11 support-ticket readback | Covered (slice, read-only) | `get_support`; `SupportRecord` renders both `managedInFieldService` branches and history. Stays read-only per §2 |
| J12 parts settings | Covered (slice; supersedes prior "absent") | `get_parts_setup`/`configure_parts_setup`/`confirm_parts_setup` port methods and `PartsSetupScreen` now exist in the crate. The settings-administrator denied matrix (§5) has no live evidence (PostgreSQL leg pending) |
| J13 initial-stock settings | Covered (slice; supersedes prior "absent") | `get_initial_count`/`get_initial_count_record`/`get_initial_count_flow`/`create_initial_count`/`initial_count_action`/`assign_initial_count` and `InitialCountScreen`/`InitialCountRecordScreen` now exist. Live proof pending as J12 |
| Agreements / requests / orders / stock masters | Covered (slice; supersedes prior "absent") | `get_agreement_workspace`, `create_agreement`, `agreement_review`, `create_request`, `order_create_source`, `create_order`, `create_stock_warehouse`, `create_stock_product`; `AgreementScreen`/`RequestScreen`/`OrderCreateScreen` screens. Live proof pending |

### (b) Allowed / denied roles

Simulated only: the EXECUTED legs above prove client-side fail-closed shaping, status-to-error mapping, draft validation, and role/status gates against recording transports and the in-crate mock, including the issue-parts gates (`can_use_parts` + `can_work` + `in_visit`, own-technician/reviewer enforced server-side and mapped from 403) in `IMPL-SERVICE-JOURNEY-53`. No live allowed or denied case has been executed: signed-in, signed-out, wrong-holding, ordinary-member-on-settings, stock/finance parts-entry, expired, and revoked actors against the real gateway are all unproven, as are Shell-cache denial and trust freshness. The designed live journey (401 unauthenticated, 403 after role downgrade, replay with unchanged SQL counts) is recorded in `IMPL-SERVICE-LIVE-24` as written-but-not-passed; it becomes evidence only when the PostgreSQL leg command above executes green.

### (c) Data round trips

Proven against simulated transports (`IMPL-SERVICE-JOURNEY-53`, 376 passed): post-then-re-read for every write family including issue-parts receipt and dedicated-readback verification, local validation before transport, forbidden stopping after the post, replay locking on uncertain results, and strict payload parsing. Still owed: any live round trip against PostgreSQL through a running server. `RUN-SERVICE-LIVE-ROUND-TRIP-POSTGRES-42` executed 0 tests (compile OOM, then unfinished); the test file `tests/integration/field_service/rust-service-live-round-trip-postgres.test.rs` and its registration (`platform/composition/Cargo.toml:915`) exist but have never passed here. Idempotency/replay, expected-version refusal, and denial-leaves-no-partial-write are therefore proven only as client-side simulated behaviour, not as server outcomes. Rendered screens are proven only to the VirtualDom extent of the 31 rendered tests; no browser, Blitz, or Web-fallback witness exists.

### (d) Server gaps and code issues (reported, not fixed here)

- Shell parity is split by commit state: pushed HEAD renders 3 of 15 screens; the working tree wires 15 of 15 statically but is uncommitted with its `erpx-ui` test run unfinished (`IMPL-SHELL-SERVICE-11`). Until that run passes and the lead integrates it, pushed Shell parity remains 3 of 15.
- Standalone launcher lags the crate: 7 of 15 screens wired (read today), and its service tests were cut off without output (`REV2-SERVICE-25`).
- No `[recordSection]` or `@record` drawer resolution exists in the crate, launcher, or Shell panel (grep today), so the J08/J09 section matrix and drawer forms in §3 `-04` remain unproven.
- Visit files render only as an editable flag and billing/consumptions render without Finance link resolution (`IMPL-SERVICE-JOURNEY-53` remaining gaps; no `finance` reference in `screens.rs` today).
- The live PostgreSQL round trip has never executed to completion in any SERVICE lane (`RUN-SERVICE-LIVE-ROUND-TRIP-POSTGRES-42` 0/0; `IMPL-SERVICE-LIVE-24` queued). This is the single largest evidence gap: every write verdict above is simulated.

### (e) Recommendation

GO to submit the slice — J07–J13 as scoped in (a), with 187 screen + 31 rendered + 158 lib tests executed green in `IMPL-SERVICE-JOURNEY-53` (376 total, receipt exit 0), latest pushed family commit `1b0677554d` — for release review as a pattern slice only. NO-GO for certifying or releasing the SERVICE family, for retiring any legacy route, or for any certification claim: J01–J06 shared entry, the J08 section/drawer matrix, visit-file purposes, and Finance links remain absent, and three legs have no executed evidence. Blockers, in order: (1) execute the PostgreSQL leg command in the table until `service_live_round_trip_postgres` actually runs (3 attempts remain of the `RUN-SERVICE-LIVE-ROUND-TRIP-POSTGRES-42` grant); (2) finish `cargo test --locked -p erpx-ui` for the working-tree Shell wiring and integrate it by lead commit, closing pushed parity at 15 of 15; (3) wire the 8 newer screens into the standalone launcher and pass `cargo test --locked -p erpx-launcher service`; (4) J08 `[recordSection]`/`@record` forms with visit-file purposes and Finance link resolution (§3 `-04`); (5) browser/Blitz/Web rendered witness at narrow/medium/wide widths (GOAL.md P05 evidence rule). Reviewer next action: rerun the PostgreSQL leg command first; no readiness status changes until it executes. Until the blockers close, no SERVICE journey may be retired per §4.
P05-SERVICE-04 live correctness passes at HEAD `148c38b085a5da2dfeb0af988b7bd6072d9909a8` (lane 256; disposable lane PostgreSQL `erpx_local_256_*` in harness B, no published PG port, no staging, no host `erpx_dev_*` data; DOM bundle wasm sha256 `565307b6…` 41257985 B served by a configured 4-database Local install whose health stayed 200 `schemaVersion 480 writesAllowed:true` with scanner/preview/jobs ready; server binary shared production build sha256 `d507488e…`): sign-in (`200`), SSO (`303×3`), company/assignment select (`200`, context `200` on the production binary; the superseded Dec-18 B binary returned verbatim `409 COMPANY_REQUIRED`) and Shell home (held context, `Field Service` tile, notifications `200`) all PASS live, and the one sanctioned write — Shell start-page preference save — round-trips (`POST /workspace-preference 200`, independent re-read `200 {"sectionId":"finance",…}`). Every Service standalone data surface is BLOCKED by one composition gap, proven identically by browser drive and stamped probe: reservation-read targets are not registered for the Local holding in this composition, so workspace/operations/collaboration/orders/support/executive reads return handlers' `404 {"code":"NOT_FOUND","message":"Not found."}` (UI `That record was not found.`) for admin-stamped, unstamped, forged-company, auditor and unauthenticated callers alike — unknown-id lookups therefore cannot be certified, parts prerequisites returns `403 FIELD_SERVICE_CONFIGURATION_SCOPE_CHANGED`, customer-preparation `403` (UI `No permission …`), and the unauthenticated fresh-profile Service surface leaks no data but shows no sign-in gate (pixel-identical to allowed), while the denied Shell leg correctly shows `Sign-in required` with `401`s. No Service journey may be retired on this evidence; registering Local field-service read targets (lead-owned composition) and re-driving this lane is the exact next step. Evidence: `.scratch/dev/ember-native/lane256/REPORT.md` + logs/screenshots.

## Release review submission pack (P05-SERVICE-05, lane 362, 2026-12-19)

Submission pack assembled docs-only (lane 362; no code, no new test claims) for `P05-SERVICE-05` ("Submit for release review") on `codex/erpx-dioxus-foundation`, checkout HEAD `e19ccc447d` at assembly. It appends to §7 above (including the lane 256 `-04` receipt paragraph) and supersedes §7 only where §7 predates lanes 256/288/319; §7's journey-to-evidence table, allowed/denied roles, data round-trip statement, and earlier counts keep their recorded scope and lanes, and no locked number in §7 may be quoted without its lane and SHA. Submission for review is not certification and not release authorization (§3 `-05`): anything marked unproven or pending below is unproven/pending for the reviewer. Queue at assembly (read, not edited): `P05-SERVICE-01` done, `-02` review (integrated), `-03` review (integrated), `-04` review, `-05` review (integrated).

### `-02`/`-03`/`-04` verdicts packed (recorded evidence only)

| Task | Recorded verdict | Lane / commit pointers |
| --- | --- | --- |
| `-02` Standalone use | Review, integrated (queue). Standalone gate + context stamps committed fail-closed: lane 288 mirrors the CRM seam so signed-out renders the sign-in card before any Service fetch and signed-in traffic carries all four `x-erpx-context-*` stamps; `cargo test --locked -p erpx-launcher service` executed 6 passed, 0 failed. Live standalone drive (lane 256): entry legs PASS, every Service data surface BLOCKED 404 (see `-04`). Field-service Local read registration landed in lane 319; live re-drive (lane 332) in flight = PENDING with no executed receipt at assembly. | `1ab28b4477`; `.scratch/dev/ember-native/lane288/REPORT.md`; `.scratch/dev/ember-native/lane256/REPORT.md`; registration `3a6a6ab39c` (`.scratch/dev/ember-native/lane319/REPORT.md`) |
| `-03` Open in ERPX (Shell integration) | Review, integrated (queue). Live Shell home PASS in lane 256 (held context, `Field Service` tile, notifications `200`; denied fresh profile correctly shows `Sign-in required` with `401`s). Shell screen parity per §7 refresh: pushed HEAD renders 3 of 15 screens behind `service_active`; working-tree wiring mounts 15 of 15 statically (`IMPL-SHELL-SERVICE-11`) with its `cargo test --locked -p erpx-ui` unfinished at the limit — execution and lead integration stay PENDING and are not upgraded by lanes 256/288/319. | `.scratch/dev/ember-native/lane256/REPORT.md`; §7 leg table; `IMPL-SHELL-SERVICE-11` |
| `-04` Verify correctness | Entry/write PASS, data surfaces BLOCKED (lane 256, receipt recorded in `f078199115` at HEAD `148c38b085a5da2dfeb0af988b7bd6072d9909a8`): sign-in `200`, SSO `303×3`, company/assignment select `200` with context `200` on the production binary (superseded Dec-18 B binary returned verbatim `409 COMPANY_REQUIRED`), Shell home PASS, and the one sanctioned write — start-page preference save — round-trips (`POST /workspace-preference 200`, independent re-read `200 {"sectionId":"finance",…}`). Every Service standalone data surface is BLOCKED: workspace/operations/collaboration/orders/support/executive reads return `404 {"code":"NOT_FOUND","message":"Not found."}` (UI `That record was not found.`) for admin-stamped, unstamped, forged-company, auditor and unauthenticated callers alike, so unknown-id lookups cannot be certified; parts prerequisites returns `403 FIELD_SERVICE_CONFIGURATION_SCOPE_CHANGED`, customer-preparation `403` (UI `No permission …`), and the unauthenticated fresh-profile Service surface leaks no data but shows no sign-in gate (pixel-identical to allowed). | `.scratch/dev/ember-native/lane256/REPORT.md` + logs/screenshots; receipt recorded in `f078199115`; registration lane 319 `3a6a6ab39c`; re-drive lane 332 PENDING |

Supporting crate evidence already recorded in §7 refresh (not re-run in this lane, counts bound to their lane/SHA): `IMPL-SERVICE-JOURNEY-53` screen tests 187 passed, rendered tests 31 passed, lib unit tests 158 passed (376 total, receipt exit 0); latest pushed family commit at refresh `1b0677554d`. Earlier counts in §7 (including the superseded 99-screen-test slice at `6777bc0fd5`) describe superseded slices per the §7 refresh warning and are not cited as current counts here.

### Known residuals (not closed by this pack)

1. **Live data surfaces BLOCKED at lane 256; registration code-landed, re-drive pending.** Lane 256 blocker 1: reservation-read targets were not registered for the Local holding, so every surface returned `404 {"code":"NOT_FOUND","message":"Not found."}` before any auth/context check (verdicts identical across stamp states). Lane 319 landed the Local read registration (`3a6a6ab39c`: `field_service_reads`, `field_service_workspace_reads`, `field_service_source_record_reads` Enforced, `field_service_work_reads`, `field_service_detail_reads` for `local-co`; cargo check + targeted tests only, write-side sets untouched). Lane 319 residuals verbatim in substance: live re-drive still owed (PDA rebuild + harness-B/probe reruns); prerequisites `403 FIELD_SERVICE_CONFIGURATION_SCOPE_CHANGED` and customer-preparation `403` were not 404-target gaps and are untouched by the read registration. Lane 332 re-drive is in flight = PENDING: no Service data-surface PASS is claimed until it executes.
2. **Tier-2 acceptance stays at the P08 gate per the two-tier policy.** This pack does not claim tier-2 done. Per §3 `-05`, readiness and approval status are recorded separately and release authorization is never inferred from submission.
3. **Still pending from the §7 refresh, not superseded by lanes 256/288/319:** live PostgreSQL round trip never executed (`RUN-SERVICE-LIVE-ROUND-TRIP-POSTGRES-42`: 0 passed, 0 failed — compile OOM, then unfinished; `IMPL-SERVICE-LIVE-24` queued); Shell `erpx-ui` execution and pushed parity (3 of 15 pushed vs 15 of 15 working-tree static, `IMPL-SHELL-SERVICE-11`); standalone launcher lag (7 of 15 wired, 8 newer screens absent; `REV2-SERVICE-25` tests cut off — lane 288's 6 gate/service tests are the executed exception); J08 `[recordSection]`/`@record` drawer matrix, visit-file purposes, and Finance journal/invoice links absent; J01–J06 entry/shell absent in the crate. No live allowed/denied case beyond the lane 256 entry and Shell legs is recorded.
4. **Candidate-binary rerun owed.** Lane 256 reused lane 247's DOM pair (wasm sha256 `565307b6…`, 41257985 B) and the shared production binary receipt `d507488e…` with no rebuild; the §3 `-05` rerun of the `-04` round-trip suite on the release candidate binary against a restored backup (with before/after counts and sums) has not been run, and the lane 256 text itself warns the shared binary changed feature sets mid-lane.

### Recommendation: go / no-go for release review

**GO to release review as a pattern slice only. NO-GO for release of the Service product, for route retirement, and for any certification claim.**

Grounds, strictly from the records above: the `-02` standalone gate executed green (lane 288, 6 passed at `1ab28b4477`) and the `-03` Shell home plus entry/write legs passed live (lane 256), which is enough to submit the slice for release review with its blockers recorded. Every Service data surface was nevertheless BLOCKED live (lane 256), the lane 319 registration (`3a6a6ab39c`) is compile/unit-verified only with the lane 332 re-drive still pending, tier-2 acceptance is held at the P08 gate, and residuals 3–4 keep all journeys unproven live — so no legacy Service route may be retired (§4) and no readiness status changes on this pack. Reviewer next action: complete the lane 332 re-drive on the rebuilt PDA with the lane 319 registration, then execute the §7 PostgreSQL leg command and the pending Shell/launcher executions before any readiness change.

#### Browser drive: typed package denial on current bundles (lane 548, 2026-12-21)

Lane 548 drove Service on the lane 524 bundles: signed-out denied PASS; Shell (`?area=field_service`) and standalone home/jobs/detail all return typed `403 PACKAGE_REQUIRED` identically (lane 509 browser confirmation, no data leaked, 0 pageerrors). No Service data renders on the acme company purchase; all data-bearing legs remain owed on a permitted company. Evidence: `.scratch/dev/ember-native/lane548/REPORT.md`.

## Evidence-979 refresh (2026-12-28, docs-only, no acceptance claim)

This append refreshes only the stale remainder sentences in §7(a) J08, §7(d), §7(e), and pack residual 3 that still describe `[recordSection]`/`@record` resolution, visit files, and Finance links as absent, and the lane 548 paragraph above as the latest live drive. It changes no earlier verdict, count, or lane record. Base: this file at pushed HEAD `5859ef5a0a6204908e55531065b488107fcd3a24` on `codex/erpx-dioxus-foundation` (verified equal to `origin/codex/erpx-dioxus-foundation` by `git ls-remote` in this lane; last touch of this file `103ad9bc1f36b1a205105c66da1496e167213ef2`, 2026-12-21). Source mapping: `.scratch/dev/v42/evidence979/mapping.md` (live Project #1 read-back, 2026-12-28). This lane ran no build, test, service, or Git write; every code claim below was inspected read-only (`git show --stat`, `git show -U0 | grep`) in this lane and is STATIC. Board read-back from the mapping, unchanged by this append: `P05-SERVICE-02` Verification / Implemented / In Review with .01–.04 all unchecked; `P05-SERVICE-03` Verification / Implemented / In Review with .01 checked and .02–.04 unchecked. Submission/refresh is not certification, not release authorization, and not card closure (§3 `-05`).

Pushed commits inspected (Fluke, 2026-12-28, all `[skip ci]`, each verified an ancestor of HEAD; none of the five touches this file, `p05-finance.md`, or `p04-shell-convergence.md`):

| Commit | Subject | Pushed stat |
| --- | --- | --- |
| `63a08d9b54142b3f167fa1d7b99080f101c4936d` | Supply supplier bill to Finance approval posting and settlement | 19 files, +3356/-160 |
| `725880bf0a25aac49b69f4fb5988f4bd6fcfbf80` | connect scoped business deep links to Dioxus Shell and standalone entry | 7 files, +1556/-53 |
| `6459feb8efdd107d5a940352451b557c56c0b401` | Finance reconciliation and payment allocation | 11 files, +1741/-16 |
| `a1e8ff46b1e39b845076a906e8d8594d2270d86a` | scoped Dioxus Service visit file upload and download | 10 files, +1416/-99 |
| `5859ef5a0a6204908e55531065b488107fcd3a24` (= HEAD) | enforce Finance read authority and reconcile ledger versions | 2 files, +175/-3 |

### Scoped route support vs remaining work (STATIC unless marked live)

| Sub-item | Support now in pushed code | Remaining work (PASS sentence still open) |
| --- | --- | --- |
| `P05-SERVICE-02`.01 jobs/list+detail render data, no typed 403 `PACKAGE_REQUIRED` | No direct change in the five; `a1e8ff46b1e39b845076a906e8d8594d2270d86a` only wires `live_service_port`/`visit_upload_transport` (+4 in `apps/launcher/src/service.rs`) | Live permitted-company drive still owed. Latest live drive on record remains lane 548 above: typed `403 PACKAGE_REQUIRED` on the acme company purchase, no data rendered |
| `P05-SERVICE-02`.02 parts prerequisites + customer preparation return 200 (not 403) | No parts/customer-prerequisite symbols in the five; `a1e8ff46` rewrites the Service port around visit files/billing | Standalone drive still owed as written |
| `P05-SERVICE-02`.03 exceptions + collaboration lists render rows, not 404 | No exception/collaboration list change in the five (`a1e8ff46` is visit-file reserve/upload/bind/withdraw) | Standalone drive still owed as written |
| `P05-SERVICE-02`.04 deep link `/services/field-service/{jobId}` correct job on reload, signed-out gate (standalone `service.rs`) | Not in the five; `725880bf0a25aac49b69f4fb5988f4bd6fcfbf80` resolves the Shell surface in `foundation.rs` and its launcher files exclude `service.rs` | Standalone reload + signed-out proof still owed on the launcher surface |
| `P05-SERVICE-03`.01 `[x]` `finance.read`-gated Finance links ([x] pre-existing, board cites `1b0cc9ca42`) | Billing half reinforced by `a1e8ff46`: `BillingReleaseReceipt`, `saved_billing`, `billing_release_carries_confirmed_invoice_href_with_finance_read` / `billing_release_withholds_invoice_href_without_finance_read` (inspected in this lane). §7(a)'s "Finance journal/invoice links absent" is superseded for the billing half only | Consumption-journal half unchanged by the five; rendered Shell proof still governed by .02/.03 below. No status change (already `[x]`) |
| `P05-SERVICE-03`.02 resolve `[recordSection]` job sections in Shell JobRecord; PASS = each section renders that section only | `725880bf0a` adds Shell-side link resolution in `platform/ui/src/foundation.rs`: `service_shell_resolves_scoped_job_links_before_rendering` with `service_link` (inspected in this lane). Overview and `@record` forms resolve; bogus/unscoped/malformed paths fail closed via `service_link=None`. §7(a)/§7(d)'s "no record-section handling in `foundation.rs`" is superseded as a link-resolution claim | Link-resolution code is not rendered section-only proof. The PASS sentence (each requested section renders that section only, in full-page and drawer forms per §3 `-04`) remains open and board-unchecked |
| `P05-SERVICE-03`.03 Shell mutation loop: complete visit in Shell → reopen Inbox → persisted version/history | `a1e8ff46` adds scoped visit-file upload/download + billing release in the Shell port with fail-closed id/href gates (mapping §P05-SERVICE-03.01/.03; `../evil`, `a/b`, unscoped ⇒ `None`). §7(a)'s "visit-file attachments show only the editable flag" is superseded as a code claim | No complete-visit→Inbox re-read evidence in the five; visit-file purposes matrix (§3 `-04`) still owed. Open |
| `P05-SERVICE-03`.04 two-window company/branch/role isolation | No window-stamp change in the five | Live two-window proof still owed. Open |

### Deferred gates (unchanged in kind; nothing below is closed by the five)

- Now-gate focused legs present as pushed test/code sources (inspected STATIC in this lane, not executed here): fail-closed scoped deep links (`725880bf0a`), scoped visit-file href/id gates and billing href `finance.read` tests (`a1e8ff46`). These strengthen ingredients; they do not satisfy any card PASS sentence.
- Late-P08 deferred register (exhaustive proof, per AGENTS v4.4): signed-in standalone browser drives for `P05-SERVICE-02`.01–.04 including reload and signed-out gate; rendered Shell `[recordSection]` section-only matrix for `.03`.02; Shell mutation loop with Inbox re-read for `.03`.03; live two-window isolation for `.03`.04; J01–J06 entry surfaces; candidate-binary rerun against a restored backup (§3 `-05`). Focused compile/test runs for changed crates remain the now-gate and were not run in this docs-only lane.

**Recommendation unchanged: NO-GO for certifying or releasing the SERVICE family, for retiring any legacy route, and for any certification claim.** §7(e) blockers (1)–(5) stand except that blocker (4)'s `[recordSection]`/`@record` code-absence premise is narrowed as recorded in the table: Shell link resolution now exists in pushed code, while rendered section proof, visit-file purposes, and live drives remain owed. Reviewer next action: execute the §7 PostgreSQL leg command and the rendered Shell section matrix on a permitted company before any readiness change. Until the blockers close, no SERVICE journey may be retired per §4.

## Evidence refresh (2026-12-28, docs-only delta, no acceptance claim)

This append follows the Evidence-979 refresh above and records only
the scoped Dioxus field-service-routing slice of
`aaec9c18066c66bc2458687518186a476052c8e4` "Connect scoped Dioxus
workforce and field-service routes [skip ci]" (parent
`c834e8d6fb8731ee5a8f82f76aeadb787c7990e3`; 3 files, +1356/-27) and the
focused UI attempts behind it, plus the later field-service
completion slice in
`aea1f493c19fbbe93cb5b0f6bab37c6cf2cb54f7` "Validate field service
completion and decode work rows with optional due dates [skip ci]"
(2 files, +523/-7). It reopens no Evidence-979 row and ticks no gate;
no end-to-end migration is claimed. This lane ran no build/test;
counts below are as recorded for those commits.

- Pushed support (STATIC): `apps/launcher/src/service.rs` gains
  `scoped_holding_links_open_the_same_field_service_entries`, and
  `platform/ui/src/foundation.rs` gains Shell resolution for the
  exception-support and initial-count section links
  (`service_shell_resolves_exception_support_and_initial_count_links`,
  panel-mount test) beside the earlier scoped job-link resolution.
- Executed focused slice: `launcher-service-bin` 35 passed / 0 failed
  (all `service::tests`, rerun via `--bin` because `erpx-launcher` has
  no lib target); in the consolidated `erpx-ui` run the `service_shell`
  prefix selectors were 5 ok within 91 passed / 1 failed (the one
  failure was the Projects members fixture, since fixed test-only; see
  the Projects append).
- Service HOLD resolved for the failing selector: the later Service
  segment first recorded one required selector failing
  (`work_parses_items_with_optional_fields`: a work row omitting
  `dueAt` was rejected as malformed instead of decoding as optional).
  The repair in `aea1f493c1` makes an absent `dueAt` decode as
  optional in `work_item_of` while a present-but-invalid value still
  fails closed. On that exact postimage the recorded focused rerun
  passes: lib selectors `create_order` / `work_` / `initial_count`
  18 passed / 0 failed, including the previously failing selector;
  `work_rejects_malformed_rows` still passes. The completion and
  screen groups recorded before the repair (11 and 14 passes, plus a
  clean check) were not rerun after it; the residual risk is confined
  to that parser arm, which the rerun covers. No full-target rerun is
  claimed or required by this append.

Remaining work (Evidence-979 rows stand; nothing here closes a PASS
sentence): link-resolution code is still not rendered section-only
proof; the permitted-company live drive, Shell mutation loop with
Inbox re-read, visit-file purposes matrix and two-window isolation
remain owed exactly as recorded above, and no disposable-DB leg for
the completion slice was run. Deferred to stable architecture at late
P08 (explicit deferred register): signed-in standalone browser drives
including reload and signed-out gate, rendered `[recordSection]`
section-only matrix, and candidate-binary rerun. Recommendation
unchanged: NO-GO for certifying or releasing SERVICE, for retiring
any legacy route, and for any certification claim.
