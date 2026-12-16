# P05-SALES scope

Scope definition for `P05-SALES-01` on `codex/erpx-dioxus-foundation` (queue baseline `d1f9fee6ee`, checkout HEAD `032d25f17f` at discovery). The [queue](../queue.json) tracks `P05-SALES-01` through `-05` as `planned`. This document defines scope only; it cites no Dioxus code. Every journey traces to a legacy intent row in [sales.csv](../intents/sales.csv) and to a Next.js file read in this checkout.

GOAL.md delivery sequence, P05 row: run all registered product families in parallel where independent; for each family complete its five tasks in order from scope through standalone use, Shell integration, correctness and release review; trace real user journeys to legacy intent, test allowed and denied roles and verify data round trips; a scaffold or screenshot alone cannot close a product.

## 1. Family-to-owner mapping

The SALES product in [owners.csv](../inventory/owners.csv) groups six owners (`sales`, `crm`, `ecommerce`, `marketing`, `customer-360`, `customer-authority`), but the Foundation queue splits P05 into separate `SALES`, `CRM` and `CUSTOMER` families. This scope therefore covers only the selling/orders/quotes surfaces owned by `sales` under `customers-sales/sales/...`; hosted neighbors (`customers/...`, `ecommerce/...`, `marketing/...`, `sales/pipeline/...`) are listed as boundary journeys in §2 and must be assigned before `-02` (see Gaps). All 93 `apps/sales` routes in [routes.csv](../inventory/routes.csv) still carry `assessment: pending_owner_review` with blank `verified_owner`; only `review_lane_hint` is populated (`sales` 87, `crm` 6 pipeline/prospect routes). No attribution below relies on `verified_owner`.

| Layer | Path | Role |
| --- | --- | --- |
| App | `apps/sales/` (`@erpx/app-sales`) | Next.js host. Root and holding layout delegate to `@erpx/platform-workplace` (`apps/sales/src/app/page.tsx`, `apps/sales/src/app/holdings/[holdingSlug]/layout.tsx`). 89 `page.tsx`, 2 `route.ts` (`launch/route.ts`, `account/continue/route.ts`). Holding pages live under `apps/sales/src/app/holdings/[holdingSlug]/customers-sales/...` plus mirrored `@record/...` drawer pages; each is a thin re-export of the `modules/sales/ui` route of the same path. |
| Owner UI (routes + components) | `modules/sales/ui/` (`@erpx/sales-ui`) | Canonical routes: `modules/sales/ui/src/routes/holdings/[holdingSlug]/...` (85 `page.tsx`, 0 `route.ts`). Views: `src/components/customers/sales-views.tsx` (`SalesTodayView`, `SalesPipelineView`, `SalesDocumentsView`, `SalesReportsView`), `hub-shell.tsx`, `hub-list.tsx`, plus `sales-pricing-console.tsx`, `sales-posting-setup.tsx`, `sales-goods-posting-setup.tsx`, `service-products.tsx`. Native transports: `src/public/native-*.ts` and `src/adapters/server/next-native-*.ts`. The `src/routes/api/v1/holdings/[holdingSlug]/...` directories (`crm`, `marketing`, `customer-access`, `reports/crm-marketing`) contain no files at discovery despite package exports naming `route.ts` files; `apps/sales/src/app/api/` does not exist. Commands therefore flow through those native adapters calling Rust, not through Next API routes in this app. |
| Owner server (TS + Rust) | `modules/sales/server/` (`@erpx/sales-server`, crate `erpx-sales-server`) | `src/domain/`, `src/application/`, `src/adapters/`, `src/public/` (50 TS, 98 RS files). Access/navigation law: `src/domain/navigation.ts` (`salesCustomerAccess`, `hubHref`, legacy destinations). Public facades include `src/public/sales-customers.ts` (re-exports `adapters/customers`), `src/public/sales-pricing.ts`, `src/public/sales_documents.rs` + `sales_documents_http.rs`, `sales_order_cancellation*.rs`, `price_lists*.rs`, `followups*.rs`, notification execution/reconciliation. Cargo test targets are declared in `modules/sales/server/Cargo.toml` (documents, price lists, cancellation, followups, notifications; unit/HTTP/PostgreSQL). |
| Shared workplace screens | `platform/workplace/src/routes/holdings/[holdingSlug]/customers-sales/sales/` | Seven `_screen.tsx` files (`today`, `pipeline`, `followups`, `documents/quote`, `documents/sales`, `pricing`, `reports`) gated by `requireWorkContext` + `salesCustomersAccess`, rendering the sales-ui views inside `HubShell`. Record detail presenter: `platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/sales/screen.tsx` (documents → Commerce order page, pipeline → CRM lead page). |
| Document writer (Commerce-owned) | `modules/commerce/server/`, `modules/commerce/ui/` | Quotation/sales-order facts, lines, editor and purchase controls belong to Commerce, not Sales: `SalesDocumentsView` calls `commerceSalesDocuments`, `getOrder`, `salesEditorOptions`, `commercePurchaseControls` (`@erpx/commerce-server/public/...`) and renders `OrderEditor` from `@erpx/commerce-ui/components/lazy-order-editor`. Native-first with retained fallback only when the native selector is unset; configured native failure never falls back (demo staging throws 503). `-02` must contract Commerce ports, not reimplement the order writer inside Sales. |
| Product assembly | *(none)* | There is no `products/sales/`. `products/` holds `account`, `admin`, `apps`, `booking`, `forms`, `learn`, `legal-portal`, `people`, `portal`, `recruit`, `service`, `supply` only. Sales assembly today is `apps/sales` + `modules/sales/ui` routes + workplace screens. `-02`/`-03` must create or explicitly waive a product assembly entry. |
| Contracts | `docs/contracts/next/route-table.md`; `docs/status/foundation/contracts/` | The brief's `contracts/next/` resolves to `docs/contracts/next/` in this checkout (repo-root `contracts/` holds only `modules/` and `plugins/`). It has no dedicated sales contract; the only sales-relevant entry is the stock-reservation route note in `route-table.md`, plus owner `public/` modules as the de-facto contract. Foundation design contracts (`app.md`, `access.md`, `data.md`, `transactions.md`, `ui.md`, `testing.md`) govern install/compatibility, per-field permission, transactions and evidence for `-02`–`-05`. Recorded as a gap, not guessed. |

## 2. User-journey inventory

Counts: `sales.csv` has 272 rows, but only 87 carry `owner: sales` (customers/reviews 22, ecommerce 17, documents 12, shell/other 9, marketing 9, settings 6, followups 5, pricing 5, today 1, reports 1). The other 185 rows (`supply` 81, `manufacturing` 31, `assets` 28, `service` 24, `projects` 21) belong to sibling P05 families and are excluded here. Permission for 73 of 87 sales rows is `signed-in member of the target holding authorised for sales`; the code refines this in `navigation.ts`: read requires `commerce.read` plus the `sales` app enabled, document creation also requires `commerce.sales`, pricing additionally requires no branch/department scope, pipeline/reports require the `crm` app. Allow means only the target holding's data is visible; deny means signed-out or other-holding actors see none of it; failure means load failure shows an error (or not-found for records) with no partial data and no writes.

Core SALES journeys (in `-01` scope):

| # | Journey | Legacy intent source ([sales.csv](../intents/sales.csv)) | Current Next.js implementation |
| --- | --- | --- | --- |
| J01 | Enter Sales: sign-in form, account-continue, launch redirect, work-role picker, product entry, root + holding shells, Sales workspace index | `T-eb37965d51c3`, `T-53135cce08ba`, `T-8c5a3205fe87`, `T-59e10fa7ef18`, `T-5a2eeb1b49e3`, `T-07ebaf258935`, `T-e3261fde8650`, `T-acf6204edf26`, `T-f5b6c08a2925` | `apps/sales/src/app/login/page.tsx`, `account/continue/route.ts`, `launch/route.ts`, `choose-work-role/page.tsx`, `product-entry/page.tsx`, `layout.tsx`, `holdings/[holdingSlug]/layout.tsx`; index `modules/sales/ui/.../customers-sales/sales/page.tsx` → `DestinationIndex` (`path="customers-sales/sales"`) |
| J02 | Today: holding-scoped list of today's sales work (tasks, CRM items, documents) with owner/status filters | `T-0088db922b07` | `modules/sales/ui/.../sales/today/page.tsx` → workplace `today/_screen.tsx` → `SalesTodayView` → `salesToday` (`modules/sales/server/src/adapters/customers.ts` via `public/sales-customers.ts`) |
| J03 | Quotations: list, record (full/drawer), requested section; create/edit draft in drawer | `T-389b9b443136`, `T-25a944f725da`, `T-aa9a7eb1ae5f`, `T-563cf6012153`, `T-5a6600290b69` | `.../sales/documents/quote/page.tsx`, `documents/page.tsx` (`DestinationIndex`), `[id]/page.tsx`, `[id]/[recordSection]/page.tsx` (+ `@record` mirrors) → workplace `documents/quote/_screen.tsx` → `SalesDocumentsView` (`kind=quote`) → `nativeSalesDocuments` / `commerceSalesDocuments`, `OrderEditor` |
| J04 | Sales orders: list, record (full/drawer), requested section; create/edit draft in drawer | `T-859645ad74d4`, `T-842840a275ce`, `T-76e59953f8c3`, `T-05c23fa7a0c4`, `T-d0b156ec6aff`, index `T-570a8cc3ccf2` | `.../sales/documents/sales/page.tsx`, `[id]/page.tsx` → workplace `_presenters/sales/screen.tsx`; `[id]/[recordSection]/page.tsx` (only `overview` allowed, else `notFound()`); list/edit via `SalesDocumentsView` (`kind=sales`) as in J03 |
| J05 | Sales document notes for one order document | `T-392ea91f6b2a` | `.../sales/documents/sales/[id]/notes/page.tsx` → `@erpx/platform-workplace/routes/holdings/[holdingSlug]/_presenters/commerce/orders/[id]/notes/screen` |
| J06 | Follow-ups: team list, record/section views; create follow-up from Today, optionally linked to a quotation/order | `T-00bb6444c718`, `T-7fd454594c9e`, `T-6820ec08d31a`, `T-b0ae39f89245`, `T-bb6296c6c0ff` | `.../sales/followups/page.tsx` → workplace `followups/_screen.tsx` → `SalesTodayView` (`kind=followups`); create form `CustomerFollowupForm` (`@erpx/customer-360-ui`), source read `nativeCustomerFollowupWorkspaceRead`; unreadable linked source fails closed with a notice, never the picker |
| J07 | Pricing: price-list workspace list; price-list record and requested section (full/drawer) | `T-6f63a6b4ac82`, `T-0986d98f24c6`, `T-f88eb950fce1`, `T-2b21a2332d78`, `T-514e67892b9b` | `.../sales/pricing/page.tsx` → workplace `pricing/_screen.tsx` → `pricingWorkspace` + `SalesPricingConsole` (draft edit with version check); records `pricing/records/price_list/[id]/...` (+ `@record` mirrors) |
| J08 | Reports: holding-scoped sales reports list | `T-416762f88e1a` | `.../sales/reports/page.tsx` → workplace `reports/_screen.tsx` → `SalesReportsView` → `AnalyticsReport` (`kind="crm"`); native `nativeCrmReport` in demo staging, else `crmAnalytics`/`analyticsOptions` |
| J09 | Posting settings: prepare/approve service sales posting defaults (also the settings index) | `T-78b8ac5d4c6e`, `T-0321abd7856b` | `.../sales/settings/page.tsx` re-exports `settings/posting/page.tsx` (no separate index screen); page loads `nativeSalesPostingSetup` + `nativeSalesGoodsPostingSetup` into `SalesPostingSetup`/`SalesGoodsPostingSetup`; documents block creation until ready |
| J10 | Services settings: sales service catalogue configuration | `T-f992f05a0706`, `T-ddaf254d7b7d` | `.../sales/settings/services/page.tsx` (+ `@record` mirror) → `nativeSalesServiceProducts` → `SalesServiceProducts` |
| J11 | Initial-stock settings: counting configuration hosted under Sales settings (Inventory-owned component) | `T-0f35b0dd190f`, `T-5f55cf2ba4ce` | `.../sales/settings/initial-stock/page.tsx` renders `@erpx/inventory-ui/components/initial-physical-stock-count` with `initialPhysicalStockCountWorkspace`; boundary surface, writer stays Inventory |

Boundary journeys hosted in the same app but outside the selling/orders/quotes core. They are inventoried here so `-02` neither silently absorbs nor drops them; final assignment follows the family decision in Gaps:

| # | Journey | Legacy intent source | Current Next.js implementation |
| --- | --- | --- | --- |
| B01 | Pipeline: opportunity list/stage filter, lead record/section; new-lead capture | No `sales`-owner intent row found (gap); inventory `review_lane_hint: crm` on all 6 pipeline/prospect routes | `.../sales/pipeline/page.tsx`, `[id]/...` (+ `@record`) → workplace `pipeline/_screen.tsx` → `SalesPipelineView` → `nativeCrmPipeline` else `crmWorkspace`/`crmIdentities`, `CRMConsole` |
| B02 | Customers: directory list/record/section, contacts list, prospects | `T-c368b0cb01f3`, `T-10e560cbe1db`, `T-b960665b778f`, `T-7c514957c378`, `T-efb77c7f1bdc`, `T-1931439750ac` (22 sales-owner customer/review rows total) | `.../customers/directory/page.tsx`, `[id]/...`, `contacts/page.tsx`, `prospects/page.tsx` → workplace customers-directory screen / `customer-views.tsx` |
| B03 | Customer reviews: identity, duplicates and access review lists, records and sections | `T-2c16a581c17b`, `T-2741a0658f54`, `T-714b96eba4f1`, `T-6fea459f5a44` (+ detail/section rows in the 22) | `.../customers/reviews/{page,identity,duplicates,access}/...` (+ `@record` mirrors); access gate additionally requires `commerce.sales` (`navigation.ts`) |
| B04 | Ecommerce workspace: list, record/section, channel/cart/listing records | 17 rows, e.g. `T-1ada357defca`, `T-11fd2d9ad208`, `T-08b8b3fd11ec` | `.../ecommerce/page.tsx`, `[id]/...`, `records/ecommerce_{channel,cart,listing}/[id]/...` → workplace ecommerce presenter |
| B05 | Marketing workspace: list, record/section, campaign-source records | 9 rows, e.g. `T-11923ef34c71`, `T-86e355cd93c7`, `T-1c6588ad7eb9`, `T-e703ccefaff3` | `.../marketing/page.tsx`, `[id]/...`, `records/marketing_campaign_sources/[id]/...` → workplace marketing presenter |

### Gaps and conflicts in intent sources

- **No write/command intents.** The CSV covers open/list/entry only. Create/edit/submit/convert/cancel commands (quotation/order drafts, price-list publish, follow-up create, posting approvals) have no intent rows; J03/J04/J06/J07 assert only the read surfaces plus the editor entry points read in `sales-views.tsx`. `-02` must scope command behavior from `OrderEditor`, `SalesPricingConsole`, `CustomerFollowupForm` and the Rust command tests, not from the CSV.
- **Cancellation has code but no intent.** `modules/sales/server/src/application/sales_order_cancellation.rs` (plus HTTP and PostgreSQL tests in Cargo.toml) exists, but no sales-owner intent row mentions cancellation. Do not claim a cancellation journey until an intent or an owner decision is recorded.
- **Pipeline ownership conflict.** The UI presents pipeline inside the Sales hub (`SalesPipelineView`, `access.pipeline = crm`), the inventory hints `crm`, and deals link to `/crm/{id}` — but no sales-owner intent covers it. Treat B01 as CRM-owned until the lead assigns it; SALES `-02` may depend on its read port but must not close it silently.
- **Family boundary undefined.** `owners.csv` product grouping (6 owners under `sales`) conflicts with separate `P05-CRM`/`P05-CUSTOMER` queue families. B02–B05 (48 of 87 sales-owner rows) sit on that boundary. `-02` entry requires a recorded assignment per boundary journey.
- **Settings index is an alias.** `sales/settings/page.tsx` re-exports the posting page, so `T-0321abd7856b` (sales settings) and `T-78b8ac5d4c6e` (posting settings) are one screen today. `-02` must decide whether Dioxus keeps one destination or splits them; do not invent a second screen from the intent wording.
- **Empty API route dirs.** Package exports declare `route.ts` files under `modules/sales/ui/src/routes/api/...` that do not exist in the tree. The live command path is the `native-*` server adapters (see §1). Verify the running gateway mount before pointing Dioxus clients anywhere; do not claim a REST contract the tree does not show.

No journey above is invented: each cites an intent `case_id` read from [sales.csv](../intents/sales.csv) (or, for B01, records its absence) and a route/view file present in this checkout. Remaining intent rows are presentation variants (full page vs `@record` drawer vs `[recordSection]`) of J02–J11/B02–B05.

## 3. Dioxus scope for `-02` to `-05`

Shared constraints: one Dioxus business UI for standalone and Shell; company, branch and role independent per window; preserve outcomes, permissions, links and data; long forms open as a right drawer (legacy `HubCreate`/`OrderEditor` pattern) with fixed header and scrolling body; legacy deep links (`/holdings/[holdingSlug]/customers-sales/sales/...`, `@record` drawer and `[recordSection]` forms, `?view=&type=&edit=&new=1&orderId=`) must keep resolving. Redesign from user tasks per `docs/status/foundation/contracts/ui.md`; do not copy Next screens one-to-one. Data round trip means Dioxus command → existing Rust owner port (`erpx-sales-server`, and `erpx-commerce-server` for order facts) → PostgreSQL → independent re-read shows the change. A scaffold or screenshot alone cannot close any task (GOAL.md P05 row).

### `-02` Standalone use

- Surfaces: J01 entry chain and J02 Today as standalone Dioxus screens (Blitz primary, DOM fallback, macOS + web); J03/J04 document lists with create/edit drawer for both kinds; J07 pricing workspace list + one price-list record; J09 posting settings; J10 service catalogue list. J05 notes, J06 follow-up create, J08 reports and J11 initial-stock prove their pattern or stay explicitly deferred to `-04` with the reason recorded.
- Data round trips: sign-in → return destination (J01); quotation/order create → list re-read with number, party, state, date and value (J03/J04, via Commerce port); price-list draft save with stale-version refusal → reload shows new version (J07); posting approve → document create unblocks (J09→J03). Each runs against the real Holding upstream on an isolated dev port, never the active gateway.
- Allowed/denied: `commerce.read` + `sales` app allowed (holding-scoped only); signed-out → sign-in with sanitized return; wrong-holding denied with no sales data; without `commerce.sales` the create/edit entry is absent and direct command attempts deny; pricing denied to branch/department-scoped actors even with `commerce.sales`; missing record/section → not-found, no partial data; document kind mismatch (quote id under sales view) → not-found as today.

### `-03` Open in ERPX (Shell integration)

- Surfaces: J01 shells replaced by the shared Shell host; Sales home (J02 Today) offered as a role-allowed start page (Tiles + Inbox deep link); J03/J04 record opens and J05 notes in detached windows; legacy commerce/crm list destinations redirect into the Sales hub exactly as `salesCustomerLegacyDestination` does today (`commerce?view=sales|quote` → documents, `crm` → pipeline/reports, `customer-followups` → today/followups).
- Data round trips: Shell launch with company/branch/role → Today → open quotation/order in a second window → edit draft → close → reopen from Inbox/deep link shows persisted state; order-linked follow-up CTA (`?new=1&orderId=`) opened from the order window creates the follow-up against that source (J06) and fails closed with a notice when the source is out of scope.
- Allowed/denied: only role-allowed start pages offered; a role without the `sales` entitlement gets no Sales tile/link and direct deep links deny without data; revoked/expired grant denies despite stale Shell cache (trust freshness per P03); window context switches never leak company/branch/role or drafts across windows.

### `-04` Verify correctness

- Surfaces: complete J03/J04 matrix (both kinds × list/record/section/drawer, status filter incl. draft/submitted/confirmed/partially_fulfilled/fulfilled/converted/cancelled), J06 follow-up kinds (CRM/followups/documents) and owner scopes (mine/team), J07 record sections and discount authority, J08 report filters, J09 goods vs service posting readiness, J10/J11 settings, plus empty/error/offline/loading states, keyboard focus, reduced motion and screen-reader behavior at narrow/medium/wide widths. Boundary journeys B01–B05 only if assigned in `-02` entry; otherwise verify their denial/redirect behavior from Sales surfaces.
- Data round trips: per family, create/update via Dioxus, verify by independent re-read (SQL or legacy Next read, same holding), verify denial leaves no partial write, verify replay (same idempotency key / same `expectedVersion`) creates no duplicate and stale price-list/order versions refuse without overwriting. Money round-trips in minor units plus currency; quantities keep milli precision; cancelled/converted states persist across re-read. Cancellation round trip only if the §2 gap is resolved and assigned.
- Allowed/denied: matrix per journey from `navigation.ts` — authorized allowed; signed-out, wrong-holding, missing-app and missing-permission denied; each denied case asserts both the refusal and the absence of data/write side effects, including the linked-followup fail-closed notice path.

### `-05` Submit for release review

- Surfaces: no new screens; packages `-02`–`-04` evidence into the per-product readiness row for Sales (install standalone without rebuilding Core, N/N−1 API compatibility, restore/data comparison), release notes, known issues and support instructions.
- Data round trips: rerun the `-04` suite on the release candidate against a restored backup; compare document/price-list/follow-up counts and value sums before/after upgrade.
- Allowed/denied: reviewer reruns one allowed and one denied case per core journey (J01–J11) on the candidate; any gap keeps the task open. `-05` records readiness and approval separately and never infers release authorization.

## 4. Retained TypeScript consumers and retirement criteria

Retained TS that must keep working until Dioxus proves replacement (GOAL.md: retire a legacy route only after proving its replacement):

- `apps/sales/` (89 pages, 2 routes) and `modules/sales/ui/src/routes/` (85 pages) — the entire legacy Sales UI, including `@record` mirrors and the B01–B05 neighbor surfaces hosted here.
- `platform/workplace/.../customers-sales/sales/` (7 `_screen.tsx`) and `_presenters/sales/screen.tsx` — gated server screens calling `salesCustomersAccess`, `salesToday`, `pricingWorkspace` and Commerce/CRM ports.
- `modules/sales/ui/src/components/customers/sales-views.tsx` — the hub views that still fall back to retained TS reads (`crmWorkspace`, `commerceSalesDocuments`, `getOrder`, `salesEditorOptions`, `crmAnalytics`) when a native selector is unset, and that throw 503 instead of falling back in demo staging. Both behaviors must survive until the native port is the sole writer.
- `modules/sales/server/src/**/*.ts` (50 files: domain/application/adapters/public, e.g. `domain/navigation.ts`, `adapters/customers.ts`, `adapters/pricing.ts`) alongside 98 Rust files — TS transport and public API for every presenter above.
- `modules/commerce/server/src/**/*.ts` (217 files) and `modules/commerce/ui/` order editor — the quotation/order writer Sales surfaces depend on; retiring Sales UI must not strand Commerce consumers or vice versa.
- Cross-owner importers of `@erpx/sales-server`/`@erpx/sales-ui` outside `modules/sales/` (53 files at discovery), including `modules/commerce/server/src/adapters/sales-editor.ts`, `modules/crm/server/src/adapters/sales-package-obligations.ts`, `modules/customer-360/ui/src/components/customer-followups.tsx`, `modules/records/...` loaders, `modules/work-projection/...` navigation and `platform/workplace` inventory/purchasing screens. Reproducible by the §6 grep; the list is evidence, not a freeze — new importers found later join the same rule.

Retirement criteria (all required per journey before its Next route/screen may be deleted):

1. Dioxus replacement passes the §3 round trip on the same holding data, including allowed, denied (signed-out/wrong-holding/missing-permission/missing-app) and not-found/error cases.
2. Deep links preserved: legacy `/holdings/[holdingSlug]/customers-sales/sales/...` URLs (drawer, `[recordSection]`, `view/type/edit/new/orderId` query forms) resolve in Dioxus or redirect without data loss; cross-app links (`/commerce`, `/crm`) keep their legacy-destination behavior.
3. At least one independent re-read (legacy Next or SQL) confirms Dioxus writes, including Commerce-owned order facts and minor-unit money equality.
4. No remaining importer of the specific TS symbol (grep evidence attached); shared symbols (`salesCustomerAccess`, hub views, Commerce editor ports) retire only when their last consumer retires.
5. `bun run typecheck`, `bun run structure:check` and affected sales/commerce suites still pass after deletion; no dual authoritative writer remains for the retired journey.

## 5. Entry criteria for `-02`, blockers and risks

Entry criteria (all must hold before `-02` dispatch):

- [ ] **P04-READY gate (GOAL.md P04 row):** reviewed P04-READY evidence exists before dispatching product implementation. In the queue, `P04-READY` ("Certify the shared base for per-app teams") is still `planned`, as are `P04-LOGIN`, `P04-SHELL` and `P04-LOCAL`. `-02` must not start until P04-READY is reviewed and closed; this scope doc (`-01`) is the only Sales task allowed before the gate.
- [ ] First-administrator bootstrap, branch/organization login, offline expiry, role-specific Tiles/Inbox, deep links and isolated window contexts verified under P04; macOS Local, Server and free LAN modes exercised.
- [ ] P03 runtime proven for the host Sales will open in (gateway auth/denial/replay/logout, signed install/trust freshness/revocation, Blitz + automatic DOM fallback) per [p03.md](p03.md); open P03 items remain blockers for `-03` even if `-02` standalone proceeds.
- [ ] Family boundary assigned: the lead records whether B01 (pipeline/CRM), B02–B03 (customers/reviews), B04 (ecommerce) and B05 (marketing) belong to `P05-SALES`, `P05-CRM`/`P05-CUSTOMER` or a shared hub contract, and how J11 (Inventory-owned) and J03/J04 (Commerce-owned writer) are contracted.
- [ ] Live mount verified: reviewer confirms how the `native-*` server adapters resolve in the running dev gateway (the tree shows no Sales `route.ts` handlers) and which native selectors are configured vs unset-fallback in `sales-views.tsx`.
- [ ] Cancellation gap dispositioned: either an intent/owner decision adds the journey to `-02` scope or it is explicitly deferred; the Rust implementation alone does not create scope.

Blockers at discovery: P04-READY `planned` (hard gate); no `products/sales` assembly entry; no Sales Dioxus crate/screen exists yet; `verified_owner` blank on all 93 sales-app routes.

Risks:

- **Split writer.** Order facts live in Commerce while the hub, pricing and posting surfaces live in Sales. A Dioxus port that writes documents through a new Sales-local path creates a dual writer. Mitigate by contracting the Commerce port first (§3) and retiring per journey (§4).
- **Boundary bleed.** The Sales app hosts five hubs; absorbing B01–B05 by inertia couples `-02` to CRM/Customer/Ecommerce/Marketing schedules. Mitigate with the assignment gate above.
- **Fallback masking.** Unset-selector fallback to TS reads can make a broken native path look healthy. `-04` must test with selectors configured and assert the 503 fail-closed path where the legacy code throws.
- **Permission subtlety.** Pricing's no-branch/no-department rule and the linked-followup bypass of the hub gate are easy to lose in redesign. Both are pinned in `navigation.ts`/`sales-views.tsx` and must become `-04` cases verbatim.

## 6. Evidence commands

Rerun from the repository root to confirm today's claims. Bun is at `~/.bun/bin/bun` (1.4.3).

```bash
# Queue state: P04-READY and P05-SALES-01..05 all planned; baseline/branch
python3 -c "import json; q=json.load(open('docs/status/foundation/queue.json')); print(q['branch'], q['baseline']); [print(t) for t in q['tasks'] if t['id']=='P04-READY' or t['id'].startswith('P05-SALES')]"
git rev-parse --short HEAD && git branch --show-current

# Intent inventory: 272 rows in file, 87 sales-owner; group split 22/17/12/9/9/6/5/5/1/1
wc -l docs/status/foundation/intents/sales.csv
python3 -c "import csv,collections; rows=list(csv.DictReader(open('docs/status/foundation/intents/sales.csv'))); s=[r for r in rows if r['owner']=='sales']; print(len(rows), len(s)); print(collections.Counter(r['owner'] for r in rows))"
grep -n "pipeline" docs/status/foundation/intents/sales.csv | head   # expect no sales-owner pipeline row

# Route/screen/server counts: 89 app pages, 2 app routes, 85 UI pages, 0 UI routes, 7 workplace screens, 50 TS + 98 RS sales server files
find apps/sales/src/app -name 'page.tsx' | wc -l; find apps/sales/src/app -name 'route.ts' | wc -l
find modules/sales/ui/src/routes -name 'page.tsx' | wc -l; find modules/sales/ui/src/routes -name 'route.ts' | wc -l
find "platform/workplace/src/routes/holdings/[holdingSlug]/customers-sales/sales" -name '_screen.tsx' | wc -l
find modules/sales/server/src -name '*.ts' | wc -l; find modules/sales/server/src -name '*.rs' | wc -l
ls products/   # no sales/ entry
grep -c "apps/sales/" docs/status/foundation/inventory/routes.csv   # 93 routes, verified_owner blank

# Cross-owner TS consumers of Sales (outside modules/sales)
grep -rl "@erpx/sales-server\|@erpx/sales-ui" --include="*.ts" --include="*.tsx" modules apps platform products | grep -v node_modules | grep -v "/sales/" | wc -l

# Spot-check the wiring claimed in §1-2
cat "modules/sales/server/src/domain/navigation.ts"
head -40 "platform/workplace/src/routes/holdings/[holdingSlug]/customers-sales/sales/documents/quote/_screen.tsx"
grep -n "nativeSalesDocuments\|commerceSalesDocuments\|OrderEditor\|salesPostingDocumentReadiness" modules/sales/ui/src/components/customers/sales-views.tsx
ls modules/sales/ui/src/routes/api/v1/holdings/\[holdingSlug\]/crm/   # empty at discovery
```

Expected results at discovery HEAD `032d25f17f`: queue shows `P04-READY` and all five `P05-SALES-*` tasks `planned` on branch `codex/erpx-dioxus-foundation`; intent file 273 lines (272 rows + header), 87 sales-owner rows; route counts 89/2/85/0/7; server counts 50/98; importer grep counts 53 files; `ls products/` has no `sales` entry. Any mismatch falsifies the corresponding claim in this document and must be reconciled before `-02`.
