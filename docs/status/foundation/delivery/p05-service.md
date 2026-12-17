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

Append-only after §6 without renumbering. HEAD `81f63f2437` on `codex/erpx-dioxus-foundation`; pattern slice read at swept state `b0d37d155b` ("service sweep enforces code-aware not-found and strict snake_case parsing") in `products/service/ui-dioxus/` (`port.rs`, `screens.rs`, `tests/screen_tests.rs`), read together with the server routes its port calls. Submitting evidence for review is not certification and authorizes no release (see (e)).

Pattern slice, exactly: `ServicePort` (`products/service/ui-dioxus/src/port.rs`) exposes four read methods — `list_jobs`, `get_job`, `list_exceptions`, `get_exception` — implemented by `HttpServicePort` over `GET` only: `/api/v1/holdings/{slug}/field-service/workspace`, `/orders/{id}/detail`, `/operations`, `/operations/{id}`. Screens (`screens.rs`): `ServiceHome`, `JobList`, `JobRecord`, `ExceptionList`, `ExceptionRecord`. Consumers found: Shell panel in `platform/ui/src/foundation.rs` (`ServicePanel` renders `ServiceHome`+`JobList`+`ExceptionList`) and standalone `apps/launcher/src/service.rs` (`ServiceStandalone` renders `ServiceHome` only). `JobRecord`/`ExceptionRecord` are exported but no consumer found renders them. No test renders a Dioxus component; screen helpers (`job_rows`, `exception_rows`, `pick_job`, `pick_exception`, `find_job`, `find_exception`, `error_line`, `retryable`, `stamp`) are unit-tested, loading/empty visuals are code-read only.

Verbatim crate suite for this submission (Foundation container `erpx-foundation-erpx-3595247530-arm64-workspace-1`, bind-mounted checkout, `cargo test --locked -p erpx-service-product-ui`, 21 passed):

```text
    Finished `test` profile [unoptimized] target(s) in 0.14s
     Running unittests src/lib.rs (target/debug/deps/erpx_service_product_ui-dad17d4d3393873b)

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

     Running tests/screen_tests.rs (target/debug/deps/screen_tests-ec8d6009383e308c)

running 21 tests
test empty_pages_have_no_rows ... ok
test error_lines_and_retry_flags ... ok
test http_get_exception_malformed_is_unavailable ... ok
test http_get_exception_parse_detail ... ok
test http_generic_404_detail_is_error_not_none ... ok
test http_get_job_malformed_is_unavailable ... ok
test http_get_job_parse_detail ... ok
test http_list_exceptions_malformed_is_unavailable ... ok
test http_list_jobs_malformed_is_unavailable ... ok
test http_list_exceptions_parse_page ... ok
test http_list_jobs_parse_page ... ok
test http_not_found_detail_is_none ... ok
test http_list_jobs_request_shape ... ok
test http_unauthorized_maps_to_error ... ok
test http_unavailable_on_transport_and_server_errors ... ok
test http_validation_errors_stay_local ... ok
test mock_exception_list_then_record_selection ... ok
test mock_failure_surfaces_error ... ok
test http_denied_and_invalid_details_stay_errors ... ok
test mock_list_then_record_selection ... ok
test stamp_formats_schedule ... ok

test result: ok. 21 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

   Doc-tests erpx_service_product_ui

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```

### (a) Journey-to-evidence

| Journey (§2) | Verdict | Evidence (methods / screens / tests in `products/service/ui-dioxus/tests/screen_tests.rs`) or absent remainder |
| --- | --- | --- |
| J01–J06 entry/shell/launch | Absent remainder in this crate | No login/entry/shell surface; consumed from shared P04/`platform-workplace` shell per §3. No evidence here |
| J07 jobs list (`T-358dacb0bc13`) | Covered (slice, read half) | `list_jobs` (`GET .../field-service/workspace`, parses `data.orders[]` only); `JobList`, `ServiceHome` Jobs tile. Found: `http_list_jobs_parse_page`, `http_list_jobs_request_shape`, `mock_list_then_record_selection`. Malformed: `http_list_jobs_malformed_is_unavailable` (missing `data`/`orders`, wrong types, `state` for `status`, camelCase `technicianId`/`scheduledAt`/`exceptionReason`, string `version`, empty `id`, string `scheduled_at`, row missing `issue`). Denied/transport: see (b). Remainder: customer preparation absent; workspace `agreements`/`customers`/`assets`/`tickets`/`people`/`nodes` payloads discarded by the port (fixture in `http_list_jobs_request_shape` proves shape only); parts-setup entry absent |
| J08 job detail, all variants (`T-816b5dc8c57f` group) | Covered (slice, read half) | `get_job` (`GET .../orders/{id}/detail`); inline detail in `JobList` plus standalone `JobRecord`. Found: `http_get_job_parse_detail`, `mock_list_then_record_selection`. Not-found, code-aware: 404+`FIELD_SERVICE_ORDER_NOT_FOUND` → `None` (`http_not_found_detail_is_none`); other 404 codes stay errors (see (d)). Malformed: `http_get_job_malformed_is_unavailable` (missing `order`/`spares.stock`/`spares.lots`/`parts`/`consumptions`/`history`/`canEditVisitFiles`, `billing` as string, missing `exception_reason`, returned id ≠ path id). Remainder: `[recordSection]` variants and `@record` drawer resolution absent (`JobRecord` is slot-agnostic but unwired); screen renders only order fields (issue/site/status/technician/scheduled/version/exception) — validated `parts`/`consumptions`/`history`/`billing`/`spares` are discarded, so visit files, sections, billing release and Finance links have no evidence here |
| J09 operations exceptions list/detail (`T-d8f1cd8d3326`, `T-6c530307c3b1`) | Covered (slice, read half) | `list_exceptions` (`GET .../operations`) / `get_exception` (`GET .../operations/{id}`); `ExceptionList`, `ExceptionRecord`, `ServiceHome` Exceptions tile. Found: `http_list_exceptions_parse_page`, `http_get_exception_parse_detail`, `mock_exception_list_then_record_selection`. Not-found, code-aware: 404+`OPERATIONS_EXCEPTION_NOT_FOUND` → `None` (`http_not_found_detail_is_none`). Malformed: `http_list_exceptions_malformed_is_unavailable`, `http_get_exception_malformed_is_unavailable` (missing `history`/`source`/`canWrite`/`canReview`, non-bool `canWrite`, id mismatch). Remainder: `history`/`source`/`canWrite`/`canReview` validated but not rendered; accountable actions are writes (absent) |
| J10 collaboration list | Absent remainder | No port method/screen. Server route `GET`/`POST .../field-service/collaboration` exists in the composition router (see (d)) but is uncalled |
| J11 support-ticket readback | Absent remainder | No port method/screen. Server route `GET .../field-service/support/{ticket_id}` exists uncalled; both `managedInFieldService` branches unproven here; J11 stays read-only elsewhere per §2 |
| J12 parts settings | Absent remainder | No port method/screen. Server `parts-setup`/`prerequisites`/`stock` routes exist uncalled; settings-administrator denied matrix (§5) has no port-side evidence |
| J13 initial-stock settings | Absent remainder | No port method/screen. Server `initial-physical-stock` selection/record/flow routes exist uncalled |
| Agreements/customers/assets | Absent remainder | No port kind; workspace payload fields discarded (J07 remainder) |
| All writes | Absent remainder | No write methods; test transport `Rec::post` records and errors "post is not used by reads". Agreement/request/order create, reserve/issue, visit start/complete/recovery, billing release, parts-setup and initial-count writes, operations/collaboration commands: none |

### (b) Allowed / denied roles

Allowed (server side, code-read): the composition router (`platform/composition/src/field_service_reservation_read_http.rs`, `reservation_read_router`) binds targets to exact `(host, holding_slug, company)` triples, requires a Holding audience (`RequestAudience::Holding`, else generic `NOT_FOUND`), validates `x-erpx-workspace-branch`/`-department` slugs (`INVALID_WORKSPACE_SELECTOR`), and rejects a mismatched `Origin` with `ORIGIN_FORBIDDEN`. The port sends holding context headers (`x-erpx-context-company`/`-assignment`/`-revision`/`-assignment-version`, optional branch/department) replacing stale caller context headers; `http_list_jobs_request_shape` proves the sent values, host and `accept` headers against the recording transport.

Denied handling in the slice: HTTP 401 and 403 both map to `ServiceError::Unauthorized` (`FetchError::into_error` has no `Forbidden` variant, so anonymous and signed-in-but-forbidden present identically); 400/422 → `Invalid`, other 5xx and transport failures → `Unavailable`, 404 → `NotFound` (except code-aware detail `None`, (a)/(d)). Evidence: `http_unauthorized_maps_to_error` (401 `UNAUTHENTICATED` on `list_jobs`, 403 `FORBIDDEN` on `get_exception`); `http_denied_and_invalid_details_stay_errors` (403 `ORIGIN_FORBIDDEN` on `get_job` and 403 `FORBIDDEN` on `list_jobs` stay `Unauthorized` never `None`, 422 `FIELD_SERVICE_WORKSPACE_DETAIL_INVALID` on `get_exception` stays `Invalid`, transport-down on `get_job` stays `Unavailable`); `http_unavailable_on_transport_and_server_errors` (transport error and 503 `FIELD_SERVICE_READ_UNAVAILABLE` → `Unavailable`); `http_validation_errors_stay_local` (empty slug/id → `Invalid` before any transport call). Screens map `Unauthorized` to the sign-in-required block with retry (`fail_block`, `error_line`/`retryable` in `error_lines_and_retry_flags`).

Unproven: no test exercises a live signed-in, signed-out, wrong-holding, ordinary-member-on-settings, or stock/finance parts-entry role against the real gateway, so holding/company/branch/department isolation, the §2 finer permission splits, expiry/revocation and Shell-cache denial are all unproven for this slice; only the status→error mapping above is proven (simulated responses). Consequence, code-read: a forbidden (403) actor is told their session has expired and to sign in again — the 401/403 conflation is recorded as a code issue in (d), not fixed here.

### (c) Data round trips

Proven (recording transport `Rec` and in-process `Mock` only): request shape — holding-scoped URLs with percent-escaped slug/id, `host`/`accept` headers, context headers overriding a stale company header (`http_list_jobs_request_shape`); strict snake_case row parsing with malformed → `Unavailable` (wrong/missing/renamed fields, string numbers, empty ids, id mismatch; tests in (a)); code-aware not-found (only the exact `FIELD_SERVICE_ORDER_NOT_FOUND`/`OPERATIONS_EXCEPTION_NOT_FOUND` codes on 404 become `None`, (d)); nullable `scheduled_at`/`exception_reason` → empty/`None` without malformed failure (`http_list_jobs_parse_page`); transport/503 → `Unavailable`; local validation before any call. Reads-change-no-state is code-read only (the four port methods are `GET` handlers).

Still owed and labeled unproven: any live round trip against PostgreSQL through a running server — no crate test touches the gateway or a database, and fixture field names (`orders[]`/`technician_id`/`scheduled_at`, detail `order`/`spares`/`billing`/`canEditVisitFiles`, operations `exceptions[]`/`row`/`source`) were authored to the port's expected names and cross-checked by reading server code (`FieldServiceOrderDetail` in `platform/composition/src/field_service_detail.rs`, operations rows in `field_operations_command.rs`), not by a live call. There are no writes in the slice, so no create/update/re-read, idempotency/replay, stale-version refusal, or denial-leaves-no-partial-write behavior exists to prove; every write round trip in §3 (`-04`) remains entirely open.

### (d) Server gaps and code issues (reported, not fixed here)

- Routes are correctly field-service-scoped: `reservation_read_router` in `platform/composition/src/field_service_reservation_read_http.rs` mounts `workspace`, `operations`, `operations/{id}`, `orders/{id}/detail` (plus collaboration, support, parts-setup, initial-stock and write routes the slice does not call) under `/api/v1/holdings/{holding_slug}/field-service/`, keyed by exact registered `(host, slug, company)` targets. Owner-local routers make the same scoping (`workspace_detail_http.rs`: workspace/detail paths only).
- Generic `NOT_FOUND` for unconfigured modes is now an honest error state, not a false not-found: unmatched host/slug, non-Holding audience, or no configured target returns 404 `NOT_FOUND` "Not found." (`missing()` in the composition router and in owner `workspace_detail_http.rs`/`reservation_read_http.rs`). The port is code-aware (`get_opt` in `port.rs`): only 404 with exactly `FIELD_SERVICE_ORDER_NOT_FOUND` (`field_service_detail.rs` `not_found()`) or `OPERATIONS_EXCEPTION_NOT_FOUND` (`field_operations_command.rs`) becomes `None` → the "not found" screen; a generic `NOT_FOUND`, a foreign record's code, or a codeless 404 becomes `ServiceError::NotFound` → the error block (`http_generic_404_detail_is_error_not_none`; list 404 likewise in `http_not_found_detail_is_none`). An unconfigured or misrouted deployment therefore shows an error instead of claiming the record is absent — but the generic body gives the operator no way to distinguish "unconfigured" from other routing misses; recorded, not fixed.
- 401/403 conflation (client-visible): permission/origin denials (403) render the same sign-in-expired text as unauthenticated (401). See (b).
- Detail payloads validated then discarded (client): `get_job` requires `spares.stock`/`lots`, `parts`, `consumptions`, `history`, `billing`, `canEditVisitFiles` and `get_exception` requires `history`, `source`, `canWrite`, `canReview`, but the screens render none of them — J08 sections/visit files/billing/Finance links and J09 history/actions cannot be evidenced from this slice even though the server sends the data.
- Minor (code-read): `ServiceHome` tiles show error text but offer no retry (only list/record screens use `fail_block` with retry); `stamp()` renders the raw epoch-millis integer (`1700003600000`), not a formatted date (`stamp_formats_schedule` asserts this); `JobRecord`/`ExceptionRecord` duplicate the inline detail patterns in `JobList`/`ExceptionList` and have no consumer; `pick_*`/`find_*` helpers are tested but no screen calls them; the `Mock` sample's second job has an empty `issue` that the HTTP parser would reject as malformed (`job_of` requires non-empty `issue`), a mock/HTTP divergence.

### (e) Recommendation

GO to submit the pattern slice — jobs list/detail and operations list/detail reads (J07, J08 read half, J09 read half) with found/not-found/malformed/denied/transport evidence above — for release review as a pattern slice only. NO-GO for certifying or releasing the SERVICE family, for retiring any legacy route, or for any certification claim: J01–J06 (shared shell), J08 sections/drawer/visit-file/billing rendering, J09 history/actions, J10 collaboration, J11 support readback, J12 parts settings, J13 initial stock, agreements/customers/assets, and every write command remain absent with no allowed+denied or round-trip evidence (§3 `-05`: any gap keeps the task open, not waived). Blockers before family release review can pass: (1) live PostgreSQL round-trip witness on a candidate — rerun one allowed and one denied live case per the `-05` rule in §3 against a restored holding; (2) port methods + screens + allowed/denied tests for J10, J11, J12, J13 and the discarded workspace kinds; (3) write commands with idempotency/expected-version/re-read witnesses; (4) J08 section matrix in full-page and drawer forms with visit-file purposes and Finance link resolution, and J09 history/action rendering; (5) the settings-administrator denied matrix from §5. Reviewer next action: rerun the verbatim suite above, then execute blocker (1) before any readiness status changes. Until blockers close, no SERVICE journey may be retired per §4.

REV-SERVICE-06B verification: 44 passed, 0 failed in the Foundation Dev Container; server suite 105 passed previously.
