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

## 7. Release review submission (P05-SALES-05)

Submission for release review of the Dioxus slice in `products/sales/ui` (`erpx-sales-product-ui`), refreshed against live code at checkout HEAD `6777bc0fd500ca4a67e1f903b378ca71992503be` on `codex/erpx-dioxus-foundation`, inspected in the working tree on 2026-12-18. This section packages evidence only; it does not certify the Sales family, retire any retained TypeScript (§4), or authorize release. Per GOAL.md P05, each §2 journey is traced to legacy intent, allowed/denied roles are tested, and data round trips are verified. Anything not proven below is labelled unproven.

Provenance matters for reproduction. `products/sales/ui/src/lib.rs`, `port.rs`, `screens.rs` and `sales.css` are committed at HEAD. Two files the counts below rely on are uncommitted modifications in this checkout at inspection time: `products/sales/ui/tests/screen_tests.rs` (72 `#[test]` functions in the working tree; 56 at HEAD) and `apps/launcher/src/sales.rs` (312 lines, 10-screen standalone host in the working tree; 22 lines rendering only `SalesHome` at HEAD). A clean checkout of HEAD alone therefore does not reproduce the working-tree test count or the standalone wiring. The Shell wiring in `platform/ui/src/foundation.rs` is identical for Sales at HEAD and in the working tree (that file's uncommitted diff touches the POS panel only).

The slice is no longer read-only. `SalesPort` (`products/sales/ui/src/port.rs`) declares 22 methods: the original four reads (`list_quotes`, `get_quote`, `list_orders`, `get_order`), detail reads (`get_quote_detail`, `get_order_detail`), document commands (`transition`, `change_reservation`, `complete_service`, `invoice_fulfillment`), filtered lists (`list_quotes_filtered`, `list_orders_filtered`), pricing (`pricing_workspace`, `create_price_list`, `update_price_list`, `decide_price_list`), service catalogue (`service_view`, `create_service_product`), and follow-ups (`followup_workspace`, `followup_detail`, `create_followup`, `change_followup`). Trait defaults return `SalesError::Unavailable` for sources that do not implement a method; `HttpSalesPort` implements all 22. Its endpoints are `GET /api/v1/holdings/{slug}/sales/documents?kind=quote|sales[&q=…][&status=…][&cursor=…]`, `GET /api/v1/holdings/{slug}/commerce/orders/{id}`, `POST …/commerce/orders/{id}/transition`, `…/reservations`, `…/fulfill`, `POST …/commerce/fulfillments/{id}/invoice`, `GET …/sales/price-list-workspace`, `POST …/sales/pricing`, `…/sales/pricing/{id}/edit`, `…/sales/pricing/{id}`, `GET|POST …/commerce/sales-service-products`, and `GET|POST …/customer-followups[?orderId=…]` plus `GET|PATCH …/customer-followups/{id}` (exact suffixes in `port.rs`). Screens (`products/sales/ui/src/screens.rs`, re-exported by `lib.rs`) are ten: `SalesHome`, `QuoteList`, `QuoteRecord`, `OrderList`, `OrderRecord`, `PricingList`, `PricingRecord`, `ServiceCatalogue`, `FollowupList`, `FollowupRecord`. There is still no document create/edit-draft method or screen, no Today, notes, reports, or posting-settings surface, and no `[recordSection]` or `@record` drawer variant.

### 7.1 Journey-to-evidence

| Journey (§2) | Slice coverage (recording-transport/unit level unless stated) | Remainder (absent or unproven) |
| --- | --- | --- |
| J01 Entry (sign-in, launch, work-role picker, shells, index) | None owned by this slice. No entry-chain port kind or screen; `SalesHome` remains a quotations/orders count summary, not the destination index. Generic host selection/shell lives in `apps/launcher` (`select::stand("SALES")`) and `platform/ui` (`FoundationScreen`), shared by all products. | Sign-in form, account-continue, launch redirect, role picker, root/holding shells, and return-destination handling as Sales journeys. Unproven. |
| J02 Today (tasks, CRM items, documents; owner/status filters) | None. No Today port/screen; `SalesHome` counts first-page quotations and orders only (`list_quotes(None)` / `list_orders(None)`). | `salesToday` read, owner/status filters, task mix. Unproven. |
| J03 Quotations (list, record full/drawer, section; create/edit drawer) | List (filtered by `q`/`status`, cursor load-more with de-duplication in `list_screen`), record detail by id, and record commands (transition incl. convert, reservation, service completion, fulfilment invoicing) in `record_screen`. Tests incl. `mock_quote_list_then_record_selection`, `http_list_orders_parse_page` (sales twin), `http_list_quotes_request_shape`, `http_get_quote_parse_detail`, `http_quote_detail_read_is_by_id_only`, `http_detail_missing_fields_are_unavailable`, `http_get_doc_incomplete_lines_are_unavailable`, `http_detail_not_found_denied_and_transport_semantics`, `http_kind_mismatch_detail_is_none`, `http_not_found_detail_is_none`, `http_detail_generic_404_is_error_not_none`, `http_list_malformed_bodies_are_unavailable`, `http_detail_malformed_bodies_are_unavailable`, `http_transition_shape_and_receipts`, `http_transition_validation_stays_local`, `http_transition_forbidden_and_unknown_lock`, `http_reservation_reason_counts_scalars`, `http_reservation_release_forbidden_and_unknown_lock`, `http_complete_service_shape_and_receipt`, `http_complete_service_validation_stays_local`, `http_complete_service_forbidden_and_unknown_lock`, `http_invoice_fulfillment_shape_and_receipt`, `http_invoice_fulfillment_validation_stays_local`, `http_invoice_fulfillment_forbidden_and_unknown_lock`. | Requested section (`[recordSection]`), `@record` drawer variant, create/edit draft drawer (`OrderEditor`), and any live behaviour. Unproven live. |
| J04 Sales orders (list, record full/drawer, section; create/edit drawer) | Same shared `list_screen`/`record_screen` with `kind=sales`: `mock_order_list_then_record_selection`, `http_list_orders_parse_page`, `http_get_order_parse_detail`, plus the J03 not-found/malformed/denied/transport/command test set above. | Same remainders as J03 (legacy section allows only `overview`). Unproven live. |
| J05 Document notes | None. No notes port method or screen. | Entire journey absent. Unproven. |
| J06 Follow-ups (list/record; create from Today, order-linked) | `FollowupList`/`FollowupRecord` screens over `followup_workspace` (unscoped and, in the record screen, re-read scoped to the item's `order_id`), `followup_detail`, `create_followup`, `change_followup`. Tests: `http_followup_workspace_shape`, `http_followup_detail_and_not_found`, `http_followup_workspace_malformed_and_denied`, `http_create_followup_shape`, `http_change_followup_shapes`, `followup_validation_stays_local`, `fu_helpers_gate_actions`, `http_create_followup_forbidden_and_unknown_lock`, `http_change_followup_forbidden_and_unknown_lock`, and `mock_has_no_followups` (the test `Mock` implements none of these; trait defaults return `Unavailable`). | Create-from-Today entry (J02 absent), linked-source fail-closed notice as a rendered journey, and live behaviour. Unproven live. |
| J07 Pricing (workspace list; record/section; draft edit) | `PricingList`/`PricingRecord` over `pricing_workspace`, `create_price_list`, `update_price_list`, `decide_price_list` (activate/cancel with `expectedVersion`). Tests: `http_pricing_workspace_parse`, `http_pricing_workspace_rejects_malformed`, `http_pricing_workspace_errors`, `http_create_price_list_shape`, `http_update_and_decide_shapes`, `http_pricing_validation_stays_local`, `http_pricing_command_errors` (incl. 409 → `SalesError::Conflict` on stale version), `http_create_price_list_unknown_lock`, `http_update_price_list_forbidden_and_unknown_lock`, `http_decide_price_list_forbidden_and_unknown_lock`, `price_helpers_format_and_parse`, `price_form_input_builds_and_rejects`, `price_rows_filter_and_items`. | Record sections, live stale-version refusal against the server, and the no-branch/no-department pricing gate as a live case. Unproven live. |
| J08 Reports | None. No report port/screen. | Entire journey absent. Unproven. |
| J09 Posting settings (prepare/approve; readiness gate) | None. No posting port/screen/write. | Entire journey absent, including document-create unblocking. Unproven. |
| J10 Services settings (catalogue configuration) | `ServiceCatalogue` over `service_view` and `create_service_product`, gated by the view's `can_create`/`unavailable_reason`. Tests: `http_service_view_request_and_parse`, `http_service_view_unavailable_reasons_gate_create`, `http_service_view_malformed_bodies_are_unavailable`, `http_create_service_product_shape`, `http_create_service_product_defaults_unit`, `http_create_service_product_receipt_and_errors`, `http_create_service_product_validation_stays_local`, `http_create_service_product_unknown_lock`, `svc_helpers_format_parse_and_gate`, `svc_form_input_validates_fields`, and `mock_has_no_service_catalogue`. | Live catalogue behaviour. Unproven live. |
| J11 Initial-stock settings (Inventory-owned boundary) | None in this crate (correctly not absorbed). | Entire journey absent from the slice; assignment still owed per §5. Unproven. |
| B01 Pipeline (CRM boundary) | None. | Absent by boundary; ownership still unassigned (§2 Gaps). Unproven. |
| B02 Customers / B03 Reviews (Customer boundary) | None. No directory/contacts/prospects/reviews port/screen. | Absent by boundary; assignment still owed. Unproven. |
| B04 Ecommerce / B05 Marketing (boundary) | None. | Absent by boundary; assignment still owed. Unproven. |

Shared screen behaviour proven at unit level: empty list (`empty_pages_have_no_rows`), minor-unit money (`money_formats_minor_units`), error lines and retry flags (`error_lines_and_retry_flags`), mock failure surfacing (`mock_failure_surfaces_error`), request shape including context-header replacement and cursor escaping (`http_list_quotes_request_shape`), approve-reason code-point counting (`approve_reason_counts_code_points`), CSS token/focus/reduced-motion guards (`css_uses_horizon_pulse_tokens`, `css_keyboard_focus_and_reduced_motion_hold`), and a source scan banning mock rows in screens (`screens_source_has_no_mock_rows`). The test `Mock` implements only the original four read methods; pricing, service, and follow-up `Mock` tests assert the trait-default `Unavailable`, so those screens are proven only through `HttpSalesPort` recording transports and pure helpers, never through a rendered screen.

### 7.2 Standalone and Shell wiring (as inspected now)

Standalone (`apps/launcher`): `main.rs` routes `select::Product::Sales` to `sales::SalesStandalone`. In the working tree that host builds one `HttpSalesPort` from the shared launcher selection (`select::stand("SALES")`, optional `select::context("SALES")`, `erpx_ui::live_transport()`) and offers ten tabs — Home, Quotations, Quotation, Sales orders, Sales order, Pricing, Price list, Services, Follow-ups, Follow-up — each rendering the matching slice screen; the four record tabs first take a number-or-ID lookup (non-blank, ≤100 chars, Enter or button) and then render the record screen keyed by that id. This 10-tab host is the uncommitted working-tree version; at HEAD the standalone rendered `SalesHome` only.

Shell (`platform/ui`): `FoundationScreen` constructs one live `HttpSalesPort` (`live_sales_port`, with inbox-cookie/host headers and `live_context()` when present) and renders `SalesPanel` only when `sales_active` holds (area `sales` plus a `sales` section or tile). `SalesPanel` stacks exactly three screens — `SalesHome`, `QuoteList`, `OrderList` — unconditionally, with no tab navigation and no record, pricing, service, or follow-up screen. Shell therefore exposes three of the ten screens, and neither host was exercised against a live gateway or rendered DOM for this review (see §7.4).

### 7.3 Allowed and denied roles

Server gate (list read): `SalesDocumentReadActor::require_documents` in `modules/sales/server/src/domain/sales_documents.rs` requires `commerce.read` plus the `sales` module, scoped to the actor's company/branch/department; failure returns `403 SALES_PERMISSION_REQUIRED` or `SALES_MODULE_FORBIDDEN`, and an expired work context returns `409 WORK_CONTEXT_CHANGED`. Legacy navigation (`modules/sales/server/src/domain/navigation.ts`, `salesCustomerAccess`) refines reads the same way and additionally requires `commerce.sales` for document creation and no branch/department scope for pricing.

Client mapping proven by recording-transport tests: `401` → `SalesError::Unauthorized` (sign-in-required text), `403` → `SalesError::Forbidden` (permission text, distinct from sign-in), `404` → `SalesError::NotFound`, `409` → `SalesError::Conflict`, `400`/`422` → `SalesError::Invalid` (stays local, no request sent), transport/server failure → `SalesError::Unavailable` (`http_unauthorized_maps_to_error`, `http_detail_denied_and_transport_are_errors`, `http_transition_forbidden_and_unknown_lock`, `http_pricing_command_errors`, `*_validation_stays_local`, `http_unavailable_on_transport_and_server_errors`). Allowed reads/writes are proven by the 200-parse tests in §7.1. Not proven: any live denial against a real actor, wrong-holding denial, expired-context `409` from a real server (the client maps 409 to `Conflict` and one stale-version 409 case is tested), and absence of data/write side effects on denial beyond the asserted error return and the local-validation no-request cases (denial tests assert the error return only).

### 7.4 Data round trips

Proven (recording transport only): `Rec`/`PostRec` stubs in `products/sales/ui/tests/screen_tests.rs` capture method, URL, headers and POST body (including idempotency key) and replay canned bodies. Tests prove `kind`/`q`/`status`/`cursor` URL construction, context-header substitution, list/detail/pricing/service/follow-up JSON parsing (total derived as `subtotal_minor + tax_minor` with declared-total match, `party_id` and `party_name` required, `kind` and detail `id` must match, detail `lines` must be a non-empty complete object array), command request shapes and receipt parsing, version/idempotency-key handling, and fail-closed rejection of malformed variants as `Unavailable` with no partial rows.

Still owed (unproven): the §3 round trip — Dioxus read/command → Rust owner port (`erpx-sales-server` lists/pricing/follow-ups, `erpx-commerce-server` order detail/transitions/reservations/fulfilment, service catalogue) → PostgreSQL → independent re-read showing the same holding's data. No live database, gateway, or server process was exercised by this crate's tests; list-vs-detail consistency, holding isolation, replay/no-duplicate behaviour against a real store, and money equality against stored rows remain unproven. Rendered DOM is likewise unproven: `screen_tests.rs` contains no `VirtualDom` render (it drives the port and pure helpers directly), so Blitz rendering, DOM fallback, keyboard focus, reduced motion, and loading/empty/error/offline presentation in a browser were not exercised for this slice. Server route constants for the pricing workspace, service catalogue, and follow-up workspace/detail exist in the server tree, and sales-document/price-list targets are registered in `platform/composition`, but live mounting of every command route above was not exercised here.

### 7.5 Known server gaps affecting journeys

- **Commerce detail `party_name` gap is closed.** `SalesOrderRow` (`modules/commerce/server/src/domain/order.rs`) now carries `party_name`, its detail wire emits it (server test `detail_wire_carries_party_name`), and the client requires it (`text_req(row, &["party_name"])` in `doc_of`; a detail body without it is `Unavailable`, `http_detail_missing_fields_are_unavailable`). The blank-Counterparty defect recorded in the previous version of this section no longer applies; list and detail rows both carry the name in the canned wires. Live equality with stored rows remains unproven (§7.4).
- **Code-aware 404 dependency.** Detail not-found mapping depends on the Commerce `ORDER_NOT_FOUND` code (`get_opt` returns `None` only for a 404 carrying that code); any other 404 (generic `NOT_FOUND`, codeless) correctly surfaces as an error screen rather than a not-found screen (`http_detail_generic_404_is_error_not_none`). Server-side code stability is therefore load-bearing for J03/J04.
- **Command-route mounting unproven live.** The client now POSTs transitions, reservations, fulfilment, invoicing, price-list creation/update/decision, service-product creation, and follow-up creation/changes. Server path constants and composition targets exist for the sales-document, price-list, service-catalogue, and follow-up surfaces, but no live gateway request was made for this review, so a missing or mis-mounted command route would only appear at first live use.
- **Shell surface lag.** `SalesPanel` exposes only home and the two lists (§7.2). Record detail/commands, pricing, services, and follow-ups are unreachable from the Shell even though standalone (working tree) reaches all ten screens, so Shell integration for J03–J07/J10 is thinner than the slice itself.

### 7.6 Test evidence (verbatim)

Command (Foundation container, `DOCKER_CONTEXT=colima-erpx-foundation`, `ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1`, `ERPX_BUN_BIN=/usr/local/bin/bun`, `CARGO_BUILD_JOBS=1`, run in `/workspace/erpx`):

```bash
docker-compose -f .devcontainer/foundation/compose.yaml exec -T workspace sh -c 'cd /workspace/erpx && export ERPX_BUN_BIN=/usr/local/bin/bun CARGO_BUILD_JOBS=1 PATH=/usr/local/cargo/bin:$PATH RUSTC_WRAPPER=""; cargo test --locked -p erpx-sales-product-ui --test screen_tests 2>&1 | tee /tmp/p05-sales05-screen-tests.log; echo EXIT:${PIPESTATUS:-na}'
```

Result:

```text
warning: profiles for the non root package will be ignored, specify profiles at the workspace root:
package:   /workspace/erpx/modules/ai-platform/server/Cargo.toml
workspace: /workspace/erpx/Cargo.toml
    Blocking waiting for file lock on build directory
    Finished `test` profile [unoptimized] target(s) in 11m 06s
     Running tests/screen_tests.rs (target/debug/deps/screen_tests-2d55e18c3f8973aa)

running 72 tests
test css_keyboard_focus_and_reduced_motion_hold ... ok
test approve_reason_counts_code_points ... ok
test error_lines_and_retry_flags ... ok
test empty_pages_have_no_rows ... ok
test fu_helpers_gate_actions ... ok
test css_uses_horizon_pulse_tokens ... ok
test followup_validation_stays_local ... ok
test http_change_followup_forbidden_and_unknown_lock ... ok
test http_complete_service_shape_and_receipt ... ok
test http_complete_service_validation_stays_local ... ok
test http_create_followup_forbidden_and_unknown_lock ... ok
test http_change_followup_shapes ... ok
test http_complete_service_forbidden_and_unknown_lock ... ok
test http_create_followup_shape ... ok
test http_create_service_product_defaults_unit ... ok
test http_create_price_list_unknown_lock ... ok
test http_create_service_product_receipt_and_errors ... ok
test http_create_price_list_shape ... ok
test http_create_service_product_shape ... ok
test http_create_service_product_unknown_lock ... ok
test http_create_service_product_validation_stays_local ... ok
test http_decide_price_list_forbidden_and_unknown_lock ... ok
test http_detail_denied_and_transport_are_errors ... ok
test http_detail_generic_404_is_error_not_none ... ok
test http_detail_malformed_bodies_are_unavailable ... ok
test http_detail_not_found_denied_and_transport_semantics ... ok
test http_followup_detail_and_not_found ... ok
test http_detail_missing_fields_are_unavailable ... ok
test http_followup_workspace_malformed_and_denied ... ok
test http_followup_workspace_shape ... ok
test http_get_doc_incomplete_lines_are_unavailable ... ok
test http_get_order_parse_detail ... ok
test http_get_quote_parse_detail ... ok
test http_invoice_fulfillment_forbidden_and_unknown_lock ... ok
test http_kind_mismatch_detail_is_none ... ok
test http_list_malformed_bodies_are_unavailable ... ok
test http_list_orders_parse_page ... ok
test http_list_quotes_request_shape ... ok
test http_not_found_detail_is_none ... ok
test http_pricing_command_errors ... ok
test http_pricing_validation_stays_local ... ok
test http_pricing_workspace_errors ... ok
test http_pricing_workspace_parse ... ok
test http_invoice_fulfillment_shape_and_receipt ... ok
test http_quote_detail_read_is_by_id_only ... ok
test http_invoice_fulfillment_validation_stays_local ... ok
test http_reservation_release_forbidden_and_unknown_lock ... ok
test http_reservation_reason_counts_scalars ... ok
test http_service_view_malformed_bodies_are_unavailable ... ok
test http_service_view_request_and_parse ... ok
test http_service_view_unavailable_reasons_gate_create ... ok
test http_transition_forbidden_and_unknown_lock ... ok
test http_transition_shape_and_receipts ... ok
test http_transition_validation_stays_local ... ok
test http_unauthorized_maps_to_error ... ok
test http_unavailable_on_transport_and_server_errors ... ok
test http_pricing_workspace_rejects_malformed ... ok
test http_update_and_decide_shapes ... ok
test http_validation_errors_stay_local ... ok
test mock_failure_surfaces_error ... ok
test mock_has_no_service_catalogue ... ok
test mock_has_no_followups ... ok
test mock_order_list_then_record_selection ... ok
test mock_quote_list_then_record_selection ... ok
test money_formats_minor_units ... ok
test price_form_input_builds_and_rejects ... ok
test price_helpers_format_and_parse ... ok
test price_rows_filter_and_items ... ok
test svc_form_input_validates_fields ... ok
test svc_helpers_format_parse_and_gate ... ok
test http_update_price_list_forbidden_and_unknown_lock ... ok
test screens_source_has_no_mock_rows ... ok

test result: ok. 72 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.04s
```

### 7.7 Recommendation

**GO to submit this refreshed evidence package for review; NO-GO to certify or release the slice as the Sales product.** The package now covers, at recording-transport level, J03/J04 lists (filtered, paginated), details and record commands, J06 follow-ups, J07 pricing, and J10 service catalogue across 22 port methods and 10 screens. Blockers to any stronger claim: (1) J01, J02, J05, J08, J09, J11 and B01–B05 have no port, screen, or write in the slice, and J03/J04 still have no create/edit draft, record section, or drawer variant; (2) no live round trip against PostgreSQL or the running gateway, and no rendered-DOM/Blitz/Web verification — all proof is `Rec`/`PostRec` recording-transport and pure-helper level, with the test `Mock` covering only the original four reads; (3) Shell reaches only `SalesHome`/`QuoteList`/`OrderList`, and the standalone 10-tab host plus the expanded test file are uncommitted in this checkout, so a clean HEAD checkout reproduces neither; (4) live allowed/denied, wrong-holding, expired-context, and stale-version cases are unproven. Reviewers should commit or otherwise pin the working-tree `screen_tests.rs` and `apps/launcher/src/sales.rs`, re-run the §7.6 command, extend the Shell panel or record the lag as an accepted gap, and run one allowed plus one denied live case per covered journey (J03, J04, J06, J07, J10) on a live holding before recording any readiness verdict. Submission is not certification, and no legacy route retires under §4 on this evidence.
