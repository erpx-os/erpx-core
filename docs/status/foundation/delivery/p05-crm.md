# P05-CRM scope

Task `P05-CRM-01` (Define scope) in the [queue](../queue.json). This document defines the CRM family for `-02` standalone use, `-03` Shell integration ("Open in ERPX"), `-04` correctness ("Verify correctness") and `-05` release review. It changes no code. A journey listed here was traced to an intent `case_id` and to a Next path read for this task; behavior that exists only in code or in the catalogue is marked as such and gaps are recorded instead of filled by inference. Discovery HEAD is `a3cde48e0329c16c6721cc97e18579af6efbd79b` (confirmed with `git rev-parse HEAD`).

Sources read: [GOAL.md](../../../../GOAL.md) delivery-sequence table (P05 row) and P04 row; the Foundation section of [production-plan.md](../../../production-plan.md); [p03.md](p03.md) for document style and [p05-sales.md](p05-sales.md) for the sibling SALES boundary; legacy intent maps under [intents/](../intents/) (`it.csv` holds the `crm` owner rows); the trace register [cases.csv](../trace/cases.csv); the route inventory under `../inventory/`; current behavior in `docs/contracts/next/catalogue.md` (§CRM), `docs/contracts/next/product-separation.md` and `docs/contracts/next/route-table.md`; and the Next/Rust surfaces named in §1. The task brief's `contracts/next/` resolves to `docs/contracts/next/` in this tree, as in [p05-sales.md](p05-sales.md).

## 1. Family-to-owner mapping

### 1.1 What "CRM" is, and what it is not

CRM is the customer-relationship selling pipeline: prospects and contacts held apart from reviewed customers, leads captured against a branch/account/campaign, qualification into one opportunity, activities scheduled and completed on a named eligible owner, and the win finished only against an actual confirmed Sales source order. The catalogue states the five capabilities in one sentence each — Accounts, Activities, Leads, Opportunities, Sales handoff (`docs/contracts/next/catalogue.md`, §CRM) — and the code in `modules/crm/` implements exactly that owner. CRM does not own the quotation/order facts it links to (Commerce via Sales), the reviewed customer directory and identity reviews (Customer owners, see below), follow-up assignment from an order (Sales/Customer-360), or the public portals below.

Three families share the word "customer" and must not be merged:

| Family | Intent source | Owner(s) | Surfaces |
| --- | --- | --- | --- |
| CRM (`P05-CRM`, this document) | 6 rows with `owner=crm` in [it.csv](../intents/it.csv) | `crm` (`erpx-crm-server`, `@erpx/crm-server`, `@erpx/crm-ui`) | Pipeline list/record/section and prospects list hosted in the Sales app (see §1.2); lead capture, qualification, activities, identities and CRM reporting in code. |
| CUSTOMER (`P05-CUSTOMER`) | 26 rows with `owner=customer` in [it.csv](../intents/it.csv) | Public portal apps (`portal`, `booking`, `legal-portal`, `forms` in the trace register); the `customer-360` and `customer-authority` server owners are a separate held question (G5) | Anonymous/invited customer portal, booking, legal portal and forms shells. None of these is a CRM surface. |
| SALES (`P05-SALES`) | 87 rows with `owner=sales` in [sales.csv](../intents/sales.csv) | `sales` plus Commerce-owned document facts | Today, documents/quotes/orders, pricing, posting and service settings; hosts the CRM pipeline and prospects screens today (see [p05-sales.md](p05-sales.md) J01–J11, B01–B03). |

The product inventory groups six owners under the legacy `sales` product — `sales`, `crm`, `ecommerce`, `marketing`, `customer-360`, `customer-authority` (`../inventory/owners.csv`, each with `legacy_products_by_normalized_id=sales`) — while the Foundation queue splits P05 into separate `SALES`, `CRM` and `CUSTOMER` families. This document follows the queue split. Every journey below names which side of that split it sits on; boundary journeys are listed so `-02` neither absorbs nor drops them silently.

### 1.2 Surfaces and owners (exact paths)

| Surface | Path | Role |
| --- | --- | --- |
| Next app host (`@erpx/app-sales`) | `apps/sales/` (`package.json`, `src/app/**`) | Host composition only. The 6 CRM routes are thin app-owned re-exports of the matching `modules/sales/ui` route (read: pipeline list, pipeline `[id]`, prospects). App totals counted for this task: 89 `page.tsx`, 2 `route.ts` (`launch/route.ts`, `account/continue/route.ts`); there is no CRM-specific app or `route.ts`. |
| CRM intent routes (hosted in Sales) | `apps/sales/src/app/holdings/[holdingSlug]/customers-sales/sales/pipeline/{page.tsx,[id]/page.tsx,[id]/[recordSection]/page.tsx}`, `.../customers-sales/customers/prospects/page.tsx`, plus `@record/.../pipeline/[id]/page.tsx` and `@record/.../pipeline/[id]/[recordSection]/page.tsx` | The only routes the trace register assigns to CRM: 6 cases, `legacy_app=sales`, `review_owner_proposed=crm`, `rust_crates_proposed=erpx-crm-server` (counted in [cases.csv](../trace/cases.csv); full case list in §2). The route inventory agrees: 6 rows with `review_lane_hint=crm`, all still `assessment: pending_owner_review` with blank `verified_owner` (`../inventory/routes.csv`). |
| Owner UI routes (canonical) | `modules/sales/ui/src/routes/holdings/[holdingSlug]/customers-sales/sales/pipeline/**` and `.../customers/prospects/page.tsx` (85 `page.tsx` in the sales-ui tree, counted) | Canonical route payloads. Pipeline list forces `view=pipeline` and delegates to the workplace pipeline screen; prospects forces `view=contacts&kind=prospect` and delegates to the workplace prospects screen; pipeline record/section delegate to the workplace sales presenter with `detailKind=crm_lead` and guard `recordSection` against `recordSections["crm_lead"]` (`notFound()` otherwise). The `@record` pipeline pages instead delegate to the workplace CRM presenter inside `RecordDetailBoundary` (read). |
| Workplace screens | `platform/workplace/src/routes/holdings/[holdingSlug]/customers-sales/sales/pipeline/_screen.tsx`, `.../customers/prospects/_screen.tsx`, `.../_presenters/sales/screen.tsx`, `.../_presenters/crm/[id]/screen.tsx` | Where the gated behavior lives. Both hub screens call `requireWorkContext` + `salesCustomersAccess(actor)` and `forbidden()` when the view is not allowed, then render inside `HubShell` (read). The sales presenter routes a pipeline record to the CRM lead page only in demo staging (`oasisDemoStagingEnabled`), otherwise it renders the pipeline hub list; the CRM presenter always renders the lead detail: `crmDetail` + `nativeCrmActivityWorkspace` → `CRMConsole` + `CRMActivityConsole`, with links to the reviewed customer, linked quotation, confirmed Sales order and PMS reservation (read). |
| Hub views (sales-ui components) | `modules/sales/ui/src/components/customers/sales-views.tsx` (`SalesPipelineView`, `SalesReportsView`), `modules/sales/ui/src/components/customers/customer-views.tsx` (`CustomerContactsView`) | `SalesPipelineView` reads `nativeCrmPipeline` first and falls back to `crmWorkspace` only when no native page is configured; in demo staging an unconfigured native pipeline throws 503 `NATIVE_CRM_PIPELINE_UNAVAILABLE` instead of falling back (read). Stage filter values: open/Lead, discovery, proposal, negotiation, won, lost, disqualified. Rows link to the canonical `${base}/crm/{id}`. `CustomerContactsView` is only `crmIdentities` → `CRMIdentityConsole` (read). |
| CRM owner UI (no routes) | `modules/crm/ui/` (`@erpx/crm-ui`): `src/components/crm-console.tsx`, `crm-activity-console.tsx`, `crm-identity-console.tsx`, `draft-boundary.tsx`, `use-crm-command.ts`; `src/lib/command-fetch.ts`, `command-attempt.ts`, `purchase-controls.ts`, `analytics-access.ts`, `oasis-command-transport.ts` (10 files, 0 `page.tsx`, counted) | The three consoles are components, not pages: `CRMConsole` (capture lead, qualify, reopen, link-guest and opportunity actions with `expectedVersion` per lead/opportunity), `CRMActivityConsole` (schedule/complete activities), `CRMIdentityConsole` (prospect accounts/contacts and reviewed customer/guest links; read: "Prospects stay separate until their customer link is reviewed"). Commands flow through `useCRMCommand`/`oasis-command-transport`, not through Next `route.ts` files in this tree. |
| CRM owner server (TS + Rust) | `modules/crm/server/` (`@erpx/crm-server`, crate `erpx-crm-server`): `src/domain/`, `src/application/`, `src/adapters/`, `src/public/` (49 TS, 126 RS files, counted) | Public facades include `src/public/crm.ts` (`crmWorkspace`, `crmDetail`, `getCRMLead`, `createCRMLead`, `changeCRMLead`, `changeCRMOpportunity`, `crmWork`), `crm-identities.ts`, `crm-marketing-report.ts`, `lead-handoff.ts` and the `native-crm-*` reads. `src/adapters/leads.ts` (read) gates reads with `requireCRMPurchasedRead` and writes with idempotency key + expected version. Cargo tests declared in `modules/crm/server/Cargo.toml` cover pipeline, accounts, activities, activity workspace, leads, calendar lead facts, sales projection, case-event/guest history, collaboration lead, command/account/activity/lead-intake HTTP, pipeline entitlement and pipeline PostgreSQL. |
| Access law | `modules/sales/server/src/domain/navigation.ts` (`salesCustomersAccess`, `salesCustomerLegacyDestination`) | Read requires `commerce.read`; pipeline, reports and contacts additionally require the `crm` app enabled; today allows `crm` or `sales`; directory allows `crm` or `sales` or `customer_360` (read). Legacy `crm` list URLs redirect to the Sales hub `pipeline` view, or `reports` when `from`/`to` filters are present. Canonical owner records and commands do not move. |
| Neighbor owners (not CRM) | `modules/customer-360/server/` (19 TS, 68 RS) + `ui/`; `modules/customer-authority/server/` (37 TS, 92 RS) + `ui/`; `modules/commerce/server/` + `ui/`; `modules/marketing/server/` + `ui/` | Customer-360 supplies the follow-up form and timeline; Customer-Authority supplies identity/duplicate/access review workspaces rendered by `CustomerReviewsView`; Commerce owns quotation/order facts the CRM win links to; Marketing owns consented lead candidates handed off to CRM. CRM consumes their ports; it must not reimplement their decisions. |
| Product assembly | *(none)* | There is no `products/sales/`, `products/crm/` or `products/customer/` (`products/` holds `account`, `admin`, `apps`, `booking`, `forms`, `learn`, `legal-portal`, `people`, `portal`, `recruit`, `service`, `supply`). Sales assembly today is `apps/sales` + `modules/sales/ui` routes + workplace screens (see [p05-sales.md](p05-sales.md) §1). `-02` must create or explicitly waive a product assembly entry for CRM. |
| Dioxus today | *(no CRM screen)* | `erpx-crm-server` is a server crate only; no CRM Dioxus screen exists in `apps/launcher/` or `platform/ui/` (searched). The shared `FoundationScreen` sample inbox (see [p03.md](p03.md)) is not a CRM surface and proves no CRM behavior. |

### 1.3 Contracts

There is no dedicated CRM contract file. Behavior is split across:

- `docs/contracts/next/catalogue.md` §CRM — the five capabilities (Accounts, Activities, Leads, Opportunities, Sales handoff) with workflows, required results/controls and executable sources (`tests/integration/crm/crm.test.ts`, `crm-activities.test.ts`, `crm-marketing-analytics.test.ts`, `tests/e2e/crm/demo-crm-activities.spec.ts`). The Marketing §Lead candidates/Engagement rows are the adjacent handoff contract.
- `docs/contracts/next/product-separation.md` — purchased-capability ∧ release ∧ authority ∧ owner-record-policy decisions, including CRM/Marketing metric catalogue and owner-reader passages; it also records that complete CRM product enforcement remains open and must not be treated as accepted (§67 passage in that file).
- `docs/contracts/next/route-table.md` — CRM category/destination notes only.
- Owner `public/` modules in `modules/crm/server/src/public/` as the de-facto API contract, plus the native read/command adapters.

Gap: no intent row or contract section scopes CRM write commands as user journeys. All 6 CRM intents are GET list/record/section loads (§2). Capture, qualify, activity, identity and win/lost/reopen/reassign commands are evidenced by `CRMConsole`/`CRMActivityConsole`/`CRMIdentityConsole`, the catalogue workflows and the Rust command tests. `-02` must scope command behavior from those sources and record it; it must not present code-only commands as intent-covered.

## 2. User-journey inventory

Counts: [it.csv](../intents/it.csv) has 122 rows (support 35, it 55, crm 6, customer 26); [sales.csv](../intents/sales.csv) has 272 rows and none with `owner=crm` (sales 87, supply 81, manufacturing 31, assets 28, service 24, projects 21). The trace register has 1681 cases; exactly 6 propose `review_owner_proposed=crm`, all with `legacy_app=sales` and `rust_crates_proposed=erpx-crm-server`. All 6 CRM intents share one permission — "Authenticated holding member with sales access for the path holding" — with allow = only the path holding's data, deny = anonymous/unauthorized/other-holding actors see none of it, failure = error without exposing another holding's record (load failure) or without partial data and no writes. In code this is refined by `salesCustomersAccess`: `commerce.read` + `crm` app enabled for pipeline/prospects (see §1.2). Entry/shell journeys (sign-in, launch, role picker) have no CRM intent rows; they are shared workplace behavior owned by P04/SALES (see [p05-sales.md](p05-sales.md) J01) and are not re-counted here.

Intent-covered journeys (in `-01` scope; each cites its `case_id`(s) and the Next path(s) read):

- J1 — Pipeline list: holding-scoped opportunities with search (`q`) and stage filter, cursor pagination on the native path. Intent `T-cb03153727fd` (GET list of sales pipeline deals). Next: `apps/sales/.../sales/pipeline/page.tsx` → `modules/sales/ui/.../sales/pipeline/page.tsx` → workplace `pipeline/_screen.tsx` → `SalesPipelineView` → `nativeCrmPipeline` else `crmWorkspace`. Dioxus destination: standalone pipeline list screen in `-02` (see §3); Shell keeps the same screen behind the Sales hub `view=pipeline` destination.
- J2 — Pipeline record (full page) and one record section by id. Intents `T-3d2abcc5b1e2` (record), `T-36945040c2e3` (record section). Next: `.../sales/pipeline/[id]/page.tsx` and `.../[id]/[recordSection]/page.tsx` → workplace `_presenters/sales/screen.tsx` with `detailKind=crm_lead`, section guarded by `recordSections["crm_lead"]`. Note G4: outside demo staging this presenter renders the hub list, so the full-page record intent is served by the hub today; the always-detail presenter is J3/J6. Dioxus destination: lead detail screen opened from J1 rows and from the canonical `/crm/{id}` link; section URLs keep resolving.
- J3 — Record-panel (drawer) pipeline record and section. Intents `T-e86556f85474` (record-panel record), `T-0c9225bb42b5` (record-panel section). Next: `apps/sales/.../@record/customers-sales/sales/pipeline/[id]/page.tsx` → sales-ui `@record` page → workplace `_presenters/crm/[id]/screen.tsx` inside `RecordDetailBoundary` (read). Dioxus destination: same lead detail as J2 in a verify/replace drawer panel; form presentation follows the right-drawer rule (fixed header, scrolling body).
- J4 — Prospects list. Intent `T-26cbaa5a7312` (GET list of sales prospects). Next: `.../customers/prospects/page.tsx` → `modules/sales/ui/.../customers/prospects/page.tsx` (forces `view=contacts&kind=prospect`) → workplace `prospects/_screen.tsx` → `CustomerContactsView` → `crmIdentities` → `CRMIdentityConsole`. Dioxus destination: prospects/contacts list screen in `-02`, sharing the identities port with J7; the intent wording ("list") must be reconciled with the contacts console it opens today (G3).

Code- and catalogue-evidenced journeys with no CRM intent row (read in code; `-02` must scope or explicitly defer each one — do not claim intent coverage):

- J5 — Capture a new lead from the pipeline. Next: `SalesPipelineView` `HubCreate` "New lead" (`?new=1`) → `CRMConsole inlineCapture` (branch, account/contact, title, contact detail, source + source evidence, campaign, brief, due date; read in `crm-console.tsx`). Gate: `canCreate` + purchase `newWork`; success routes to `${base}/crm/{id}`. Catalogue: Leads/Accounts workflows. Dioxus destination: right-drawer capture form in `-02`.
- J6 — Lead detail commands and activities. Next: workplace `_presenters/crm/[id]/screen.tsx` → `crmDetail` (`getCRMLead`, quotes/sales versions, history, reservations, source orders/support/followups) + `nativeCrmActivityWorkspace` → `CRMConsole` (qualify-and-create-opportunity, reopen lead/opportunity, reassign, link-guest, win/lost decisions with reason + `expectedVersion`) and `CRMActivityConsole` (schedule activity on the current lead version to a named eligible owner; complete with outcome). Catalogue: Leads, Opportunities, Sales handoff, Activities — including "opportunity cannot win from a draft quote or unconfirmed Sales source" and "handoff replay does not create a second order". Dioxus destination: lead detail screen with command drawer/forms in `-02`/`-04`.
- J7 — Identities: prospect accounts and contacts, reviewed customer link, guest link/history. Next: `CRMIdentityConsole` via `CustomerContactsView` (J4 screen) and inside `CRMConsole` identity domain; guest-history read via owner command (read). Gate: identity commands require `canManage`. Catalogue: Accounts ("exactly one customer/opportunity handoff is recorded"; PMS guest-history sharing decisions stay with CRM per `docs/contracts/next/pms.md`). Dioxus destination: identities screen opened from prospects in `-02`; customer-link review actions only where the Customer boundary (G5) assigns them.
- J8 — CRM reports/analytics. Next: `SalesReportsView` (`AnalyticsReport kind="crm"`, native `nativeCrmReport` in demo staging else `crmAnalytics`/`analyticsOptions`; see [p05-sales.md](p05-sales.md) J08) and the legacy `crm?from=&to=` → `reports` redirect in `navigation.ts`. Access: `reports = crm` (commerce.read + crm app). Dioxus destination: reports screen in `-02` scope decision — current evidence places the screen in the Sales hub while its data and gate are CRM; `-02` must record the owner before building it (G7).
- J9 — Today CRM segment. Next: `SalesTodayView` kinds `crm`/`followups` shown only when `canReadCrm`, fed by `salesToday` (SALES-owned surface; see [p05-sales.md](p05-sales.md) J02/J06). Not a CRM-owned screen; inventoried because CRM items appear there. Dioxus destination: none in CRM `-02`; CRM `-04` verifies its rows deep-link to J2/J6 and that denied CRM segments stay hidden.

Boundary journeys hosted in the same app but outside CRM (listed so `-02` neither absorbs nor drops them):

- B1 — Customers directory, contacts-as-directory and customer reviews (identity/duplicates/access). SALES-owner intents in [sales.csv](../intents/sales.csv) (22 customer/review rows; see [p05-sales.md](p05-sales.md) B02/B03); code: `CustomerDirectoryView` (`customerWorkspaceDirectory`, Commerce `MasterEditor`), `CustomerReviewsView` (Customer-Authority workspaces + Customer-360 consoles). Contacts (`view=contacts`) is the J4/J7 screen; the rest is not CRM.
- B2 — Follow-ups list/create. SALES intents (5 rows) + `CustomerFollowupForm` from Customer-360 (see [p05-sales.md](p05-sales.md) J06). The order-linked create bypasses the hub gate by design; CRM `-04` must not re-gate it.
- B3 — Sales documents, pricing, posting/service settings, Today hub and shells. SALES J01–J11 in [p05-sales.md](p05-sales.md). CRM depends on their ports (quotation approval/confirmation for the win; linked quote/order reads) without owning them.
- B4 — Public customer portals (customer portal home/tickets/enroll, booking, legal portal, forms). CUSTOMER intents (`owner=customer`, 26 rows in [it.csv](../intents/it.csv); trace `legacy_app` = `portal`/`booking`/`legal-portal`/`forms`). No CRM data path except reviewed guest-history sharing (J7); assignment belongs to `P05-CUSTOMER`.

Gaps and conflicts:

- G1 — Intent home is [it.csv](../intents/it.csv), not [sales.csv](../intents/sales.csv). A reader who looks only in `sales.csv` finds zero CRM rows and may wrongly conclude CRM has no intents (or invent pipeline rows from inventory hints). `-02` must treat `it.csv owner=crm` + trace `review_owner_proposed=crm` as the CRM intent source and not create a parallel map.
- G2 — No write intents. Capture/qualify/win/lost/reopen/reassign/link, activity schedule/complete, identity link/review and report-filter commands (J5–J8) have no intent rows. Their allowed/denied/failure text must be derived from the consoles, `navigation.ts`, the catalogue controls and the Rust tests, then recorded in `-02` before implementation — not back-filled as if the CSV covered them.
- G3 — Prospects intent vs screen. `T-26cbaa5a7312` says "GET list of sales prospects", but the route forces `view=contacts&kind=prospect` and renders the identities console (accounts/contacts segments, guest links). Whether the Dioxus prospects destination is a plain list or the full identities console is undecided; `-02` must state it and test both segments or record why one behavior covers both.
- G4 — Dual pipeline-record entry. Main `[id]` pages go through `_presenters/sales/screen.tsx` (detail only in demo staging, hub list otherwise), `@record` pages always render `_presenters/crm/[id]/screen.tsx`, and hub rows link to canonical `/crm/{id}`. Three entries, one record. `-02` must pick one Dioxus detail destination and keep all three URLs resolving to it; `-04` must test full, section, drawer and canonical-link entries separately.
- G5 — CUSTOMER boundary undefined. The 26 `owner=customer` portal intents do not mention `customer-360`/`customer-authority` at all, yet those owners carry 91 catalogue suites (counted in `tests/catalogue/suite-manifest.json`: `customer_360` + `customer_authority`) and zero trace crate proposals (only `erpx-crm-server` ×6 is proposed for any customer-adjacent case). Whether `P05-CUSTOMER` means the portals, the 360/authority owners, or both — and who owns directory/reviews/followups (B1/B2) — needs a recorded assignment before `-02` entry. CRM `-02` must not absorb B1/B2/B4 by inertia.
- G6 — No product assembly, no verified owner, no dedicated contract. `verified_owner` is blank on all 6 CRM routes; there is no `products/crm` entry; CRM behavior is split across catalogue/product-separation/owner `public/` modules (§1.3). `-02` entry requires the assembly decision (new product entry vs Sales-hosted screens) recorded, mirroring the SALES gate in [p05-sales.md](p05-sales.md) §5.
- G7 — Reports ownership split. The reports screen renders in the Sales hub (`SalesReportsView`) with a CRM gate (`reports = crm`), CRM data ports (`crmAnalytics`) and a native demo path (`nativeCrmReport`), but no CRM intent row covers it. Assign J8 to CRM or SALES explicitly in `-02`; until then treat it as CRM-data/SALES-hosted boundary, not silently closed by either family.

No journey above is invented: J1–J4 cite intent `case_id`s read from [it.csv](../intents/it.csv) and Next files read in this checkout; J5–J9 cite the console/screen files and catalogue rows read, with the missing intent recorded as G2/G7.

## 3. Dioxus scope for -02 to -05

Order is fixed by GOAL.md P05: scope → standalone → Shell → correctness → release review, per family. A scaffold or screenshot alone cannot close the product. Shared constraints: one Dioxus business UI for standalone and Shell; company, branch and role independent per window; preserve outcomes, permissions, links and data; long forms open as a right drawer (legacy `HubCreate`/`CRMConsole inlineCapture` pattern) with fixed header and scrolling body; legacy deep links (`/holdings/[holdingSlug]/customers-sales/sales/pipeline/...`, `@record` drawer and `[recordSection]` forms, canonical `/crm/{id}`, `/customers-sales/customers/prospects`, legacy `/crm` with `from`/`to`) must keep resolving. Data round trip means Dioxus command → existing Rust owner port (`erpx-crm-server`, and `erpx-commerce-server` for quote/order facts) → PostgreSQL → independent re-read shows the change.

### P05-CRM-02 Standalone use

Deliver J1 pipeline list and J4 prospects as standalone Dioxus screens (Blitz primary, DOM fallback, macOS + web) against a real Account session, plus J2/J3 lead detail as one destination (G4) with J5 capture in a right drawer and the J6 command set reachable from detail. J7 identities ships as the prospects destination's second segment only if G3 is decided in favor of the console; otherwise J7 stays explicitly deferred with the reason recorded. J8 reports enters `-02` only if G7 assigns it to CRM. Data round trips: capture lead → pipeline re-read shows title/customer/stage/owner/value with minor-unit money equality (J5→J1); qualify → exactly one opportunity + customer handoff recorded, source evidence preserved (J6); schedule activity on the current lead version → Work/history re-read shows it, complete with outcome removes it from actionable Work (J6); win only against the current confirmed Sales source order — draft quote or unconfirmed source refuses and writes nothing (J6, catalogue control). Allowed: authenticated holding member with `commerce.read` + `crm` app; create additionally `canCreate` + purchase `newWork`; manage actions (reassign/reopen/identity) additionally `canManage`. Denied: anonymous → sign-in with sanitized return; other-holding/unauthorized → no CRM data (`forbidden()` today); missing record/section → not-found without exposing another holding's record; ineligible owner → visible reassignment notice, no silent reassignment. Standalone must show loading/empty/error/offline states instead of fixture rows; the demo-staging 503 fail-closed behavior (configured native unavailable never falls back to TS reads) must survive.

### P05-CRM-03 Open in ERPX (Shell integration)

Open the same screens inside the Shell/launcher surface without relearning steps: Sales hub `view=pipeline` and prospects destinations land on J1/J4; pipeline rows, Today CRM rows (J9), Inbox/deep links and canonical `/crm/{id}` land on the J2/J6 detail in a detached window; `@record` drawer variants (J3) open as panels over the originating list; legacy `/crm` list URLs keep the `salesCustomerLegacyDestination` redirect (pipeline, or reports with `from`/`to`). Data round trips: Shell launch with company/branch/role → pipeline → open lead in a second window → capture/qualify/activity → close → reopen from Inbox/deep link shows persisted state, versions and decision history; linked quotation/Sales order opened from detail shows the same Commerce facts (no CRM-local copy). Allowed/denied as in `-02`, plus: only role-allowed start pages offered (pipeline/reports/contacts require the `crm` entitlement); a role without it gets no CRM tile/link and direct deep links deny without data; revoked/expired grant denies despite stale Shell cache; window context switches never leak company/branch/role, drafts or identity selections across windows; the order-linked follow-up bypass (B2) is preserved, not re-gated by CRM.

### P05-CRM-04 Verify correctness

For every journey J1–J9 (plus B1–B4 denial/redirect behavior from CRM surfaces): allowed role succeeds, denied roles fail closed (signed-out, other-holding, missing `commerce.read`, missing `crm` app, `canCreate`/`canAct`/`canManage` splits, purchase `newWork`/`settleExisting` boundaries), failure shows error without partial data and changes nothing. Verify reads change no business state; verify each command round-trips through `erpx-crm-server` (and Commerce for quote/order confirmation) with idempotency key + `expectedVersion` replay creating no duplicate and stale versions refusing without overwriting — lead and opportunity versions move independently (read in `crm-console.tsx` `deal()`). Verify catalogue controls verbatim: one qualification commits; lost/reopen keep original evidence as separate immutable events; win requires approved quote + confirmed Sales order and persists source linkage once; activity completion retains outcome/history; prospects stay unlinked until customer link is reviewed; guest-history sharing follows current authority on every read. Reconcile G3 (prospects list vs console) and G4 (full/section/drawer/canonical entries) slot by slot. Render checks at narrow/medium/wide widths, keyboard/focus, reduced motion, loading/empty/error/offline per GOAL.md UX rules; Blitz and DOM fallback both exercised, with the native-configured vs unset-fallback vs demo-503 paths tested with selectors explicitly configured and unset.

### P05-CRM-05 Submit for release review

Assemble the readiness pack: journey-by-journey evidence (allowed/denied/failure per journey J1–J9), data-round-trip witnesses (capture, qualify-once, activity lifecycle, win-against-confirmed-order, replay/stale-version refusals), renderer matrix results, retained-consumer list (§4) with retirement proofs, known issues. Rerun the `-04` suite on the release candidate against a restored backup; compare lead/opportunity/activity/identity counts before/after upgrade. Submitting records readiness only; it does not authorize release. Any journey without allowed+denied evidence stays open here, not waived.

## 4. Retained TypeScript consumers and retirement criteria

Must keep working until replacement is proven (GOAL.md: retire a legacy route only after proving its replacement; [p03.md](p03.md) P03-CUT requires signed-in/denied, replay, logout and rollback proof before switching traffic or deleting legacy consumers):

- `apps/sales/` (89 pages, 2 routes) and `modules/sales/ui/src/routes/` (85 pages) — the hosted surface for all 6 CRM routes including `@record` mirrors, plus the B1–B3 neighbor surfaces. CRM routes retire per journey, never by deleting the host app.
- `platform/workplace/.../customers-sales/sales/pipeline/_screen.tsx`, `.../customers/prospects/_screen.tsx`, `.../_presenters/sales/screen.tsx`, `.../_presenters/crm/[id]/screen.tsx` — gated server screens calling `salesCustomersAccess`, `nativeCrmPipeline`/`crmWorkspace`, `crmDetail`, `nativeCrmActivityWorkspace`.
- `modules/sales/ui/src/components/customers/sales-views.tsx` (`SalesPipelineView` native/fallback/503 logic) and `customer-views.tsx` (`CustomerContactsView`); `modules/sales/server/src/domain/navigation.ts` access + legacy-destination law.
- `modules/crm/ui/` consoles (`crm-console.tsx`, `crm-activity-console.tsx`, `crm-identity-console.tsx`, `draft-boundary.tsx`, `use-crm-command.ts` + lib transports) — the only lead/activity/identity editors today.
- `modules/crm/server/src/**/*.ts` (49 files: domain/application/adapters/public, e.g. `adapters/leads.ts`, `public/crm.ts`, `public/crm-identities.ts`) alongside 126 Rust files in `erpx-crm-server` — TS transport and public API for every presenter and console above.
- Cross-owner importers of `@erpx/crm-server`/`@erpx/crm-ui` outside `modules/crm/` (28 files at discovery, counted; reproducible by the §6 grep), including `modules/sales/ui/.../sales-views.tsx` and `customer-views.tsx`, `modules/customer-360/ui/.../customer-followups.tsx`, `modules/marketing/...` (lead-candidate handoff), `modules/records/ui/.../loaders/modules--crm-console.tsx` and `modules--crm-activity-console.tsx`, `modules/work-projection/.../calendar/crm.ts`, `modules/workflow/.../flow-work.ts`, `platform/runtime/.../executive/crm-evidence.ts` and `platform/workplace/.../_presenters/marketing/screen.tsx`. The list is evidence, not a freeze — new importers found later join the same rule.
- Neighbor owners CRM depends on: `modules/customer-360/server` + `ui` (follow-up form/timeline), `modules/customer-authority/server` + `ui` (reviews), `modules/commerce/server` + `ui` (quote/order facts for the win), `modules/marketing/server` + `ui` (candidate handoff). Retiring CRM UI must not strand these consumers or vice versa.

Retirement criteria (all required per route/journey, in order): (1) Dioxus replacement passes the §3 round trip on the same holding data, including allowed, denied (signed-out/wrong-holding/missing-permission/missing-app) and not-found/error cases; (2) deep links preserved — legacy pipeline/prospects URLs (drawer, `[recordSection]`, `q`/`stage`/`cursor`/`new=1` query forms), canonical `/crm/{id}` and legacy `/crm` redirects resolve in Dioxus or redirect without data loss; (3) at least one independent re-read (legacy Next or SQL) confirms Dioxus writes, including minor-unit expected-value equality and lead/opportunity version equality; (4) no remaining importer of the specific TS symbol (search + typecheck evidence); shared symbols (`salesCustomersAccess`, hub views, CRM consoles) retire only when their last consumer retires; (5) affected crm/sales suites still pass after deletion (60 `crm` suites in `tests/catalogue/suite-manifest.json`, all registered against the `sales` app except recipient-composition); no dual authoritative writer remains for the retired journey.

## 5. Entry criteria for -02, blockers and risks

Entry requires reviewed P04-READY evidence first (GOAL.md P04 row: "Require reviewed P04-READY evidence before dispatching product implementation"; queue `P04-READY` = "Certify the shared base for per-app teams", currently `planned`, as are `P04-LOGIN`, `P04-SHELL`, `P04-LOCAL`; `P05-CRM-02`..`-05` are likewise `planned`). `-02` dispatch is therefore blocked until P04-READY closes with: first-administrator bootstrap, branch/organization login, role-specific Tiles/Inbox start page with deep links, per-window context isolation, and macOS Local/Server/LAN modes proven. This `-01` scope document may be prepared in parallel; product implementation may not start on it alone.

Entry checklist (all must hold before `-02` dispatch):

- [ ] P04-READY reviewed and closed (above); P03 runtime proven for the host CRM will open in (gateway auth/denial/replay/logout, signed install/trust freshness/revocation, Blitz + automatic DOM fallback) per [p03.md](p03.md); open P03 items remain blockers for `-03` even if `-02` standalone proceeds.
- [ ] Family boundary assigned: the lead records whether B1 (directory/reviews), B2 (follow-ups) and B4 (portals) belong to `P05-CRM`, `P05-CUSTOMER`, `P05-SALES` or a shared hub contract, and settles G5 (portals vs `customer-360`/`customer-authority` owners) and G7 (reports J8).
- [ ] Assembly decided (G6): new product entry vs Sales-hosted Dioxus screens, and where screens live (`platform/ui` + product assembly vs owner UI crate), stated explicitly so standalone and Shell cannot fork (GOAL.md: one product interface across standalone, embedded and detached windows).
- [ ] Command scope recorded (G2): capture/qualify/win/lost/reopen/reassign/link, activity and identity behaviors written as `-02` journeys with allowed/denied/failure text derived from consoles/catalogue/Rust tests, or explicitly deferred.
- [ ] Live mount verified: reviewer confirms how `nativeCrmPipeline`/`nativeCrmReport` and the `oasis-command-transport` resolve in the running dev gateway (the tree shows no CRM `route.ts` handlers) and which native selectors are configured vs unset-fallback vs demo-503 in each environment.

Blockers at discovery: P04-READY `planned` (hard gate); no `products/crm` assembly entry; no CRM Dioxus crate/screen exists yet; `verified_owner` blank on all 6 CRM routes; CUSTOMER boundary (G5) and reports assignment (G7) unrecorded.

Risks:

- Split writer. Opportunity win state lives in CRM while quote approval and order confirmation live in Commerce/Sales. A Dioxus port that records wins against draft quotes or a CRM-local order copy breaks the catalogue control and creates a dual writer. Mitigate by contracting the Commerce/Sales ports first (§3) and retiring per journey (§4).
- Boundary bleed. The Sales app hosts five hubs; absorbing B1–B4/G5 by inertia couples `-02` to SALES/CUSTOMER schedules and to 91 customer-owner suites. Mitigate with the assignment gate above.
- Fallback masking. Unset-selector fallback (`crmWorkspace`, `crmAnalytics`) and the demo-only presenter shortcut (G4) can make a broken native path look healthy. `-04` must test with selectors configured and assert the 503 fail-closed path where legacy code throws.
- Permission subtlety. The `canCreate`/`canAct`/`canManage` split, purchase `newWork`/`settleExisting` boundaries, ineligible-owner notice and prospects-stay-unlinked rule are easy to lose in redesign. All are pinned in `crm-console.tsx`/`crm-identity-console.tsx`/`navigation.ts` and must become `-04` cases verbatim.
- Intent misread. Treating [sales.csv](../intents/sales.csv) as the CRM source (G1) or the 6 GET rows as full command coverage (G2) understates scope by the entire write surface. Mitigate by citing `it.csv` case IDs for J1–J4 and code/catalogue evidence for J5–J9, as in §2.

## 6. Evidence commands (rerunnable)

Run from the repository root. These confirm today's claims without starting services:

```bash
# Queue state for this family and the P04 gate
python3 -c "import json; d=json.load(open('docs/status/foundation/queue.json')); [print(t) for t in d['tasks'] if t['id'].startswith(('P05-CRM','P05-CUSTOMER','P04'))]"

# Intent source: 6 crm rows in it.csv, 0 in sales.csv; trace agrees (sales app, crm owner, erpx-crm-server)
grep -c ",crm," docs/status/foundation/intents/it.csv
grep -c ",crm," docs/status/foundation/intents/sales.csv   # expect 0
grep "review_owner_proposed=crm" docs/status/foundation/trace/cases.csv | wc -l   # header differs; use python below if 0
python3 -c "import csv; rows=[r for r in csv.DictReader(open('docs/status/foundation/trace/cases.csv')) if r['review_owner_proposed']=='crm']; print(len(rows)); [print(r['case_id'], r['legacy_app'], r['source_path']) for r in rows]"

# CRM route inventory (6 routes, verified_owner blank) and surface counts
find apps/sales/src/app -name "page.tsx" | wc -l    # 89
find apps/sales/src/app -name "route.ts" | sort    # launch, account/continue only
find modules/crm/ui/src -name "page.tsx" | wc -l   # 0
find modules/crm/server/src -name "*.ts" | wc -l; find modules/crm/server/src -name "*.rs" | wc -l   # 49, 126
ls products/   # no sales/, crm/ or customer/ entry

# Access law and pipeline wiring (J1)
grep -n "pipeline\|reports\|contacts" modules/sales/server/src/domain/navigation.ts | head
grep -n "nativeCrmPipeline\|crmWorkspace\|NATIVE_CRM_PIPELINE_UNAVAILABLE" modules/sales/ui/src/components/customers/sales-views.tsx

# Cross-owner TS consumers of CRM (outside modules/crm)
grep -rl "@erpx/crm-server\|@erpx/crm-ui" --include="*.ts" --include="*.tsx" modules apps platform products | grep -v node_modules | grep -v "/crm/" | wc -l   # 28 at discovery

# Test suites: 60 crm suites, 91 customer_360/authority suites
python3 -c "import json; d=json.load(open('tests/catalogue/suite-manifest.json')); print(len([s for s in d['suites'] if s['owner']=='crm'])); print(len([s for s in d['suites'] if s['owner'] in ('customer_360','customer_authority')]))"
```

Behavioral confirmation (signed-in browser, development hosts only; never staging): open the Sales pipeline on a Holding host, confirm anonymous → sign-in, authorized holding data only, stage/search filters, row → `/crm/{id}` detail, prospects opening the identities console, and a role without the `crm` entitlement seeing no pipeline/reports/contacts. Record device, renderer, viewport and results per journey; health checks alone do not establish completion.

Unverified in `-01` (by design — documentation/discovery only, no services started, no Cargo run): live presenter behavior beyond the files read (only pipeline/prospects routes, both hub screens, both presenters, the three consoles, `navigation.ts` and `leads.ts` were read in full; remaining CRM adapters and the full `crmDetail` payload were listed, not read), owner-read parity for each journey, native-selector configuration in the running gateway, and any CRM write round trip. `-02` must close these with executable evidence before claiming standalone use.

## 7. Release review submission (P05-CRM-05)

Submission date context: HEAD `4832027a36` (includes CRM sweep `f51ef29262` code-aware not-found + strict lists, and `f7a39955ab` inline activities under picked lead). This section is append-only evidence for the `-05` task. Submitting records readiness only; it does not authorize release and certifies nothing (see §3 `-05` rule).

The pattern slice is read-only. `CrmPort` (`products/crm/ui/src/port.rs`) exposes exactly four methods — `list_leads`, `get_lead`, `list_activities`, `get_activity` — implemented by `HttpCrmPort` over `GET` only. Screens (`products/crm/ui/src/screens.rs`) are `CrmHome`, `LeadList`, `LeadRecord`, `ActivityList`, `ActivityRecord`. There is no write/command method, no form, and no other port kind. Recording-transport evidence is in `products/crm/ui/tests/screen_tests.rs` (`Rec`/`RouteRec` transports and a `Mock` port); screens themselves have no rendered-DOM tests, only pure-helper tests (`money`, `error_line`, `retryable`, `lead_rows`, `activity_rows`, `pick_lead`, `pick_activity`, `activities_lead`, `qualified_count`).

Verbatim crate test result, run in the Foundation container (`erpx-foundation-erpx-3595247530-arm64-workspace-1`, bind-mounted checkout) with `cargo test --locked -p erpx-crm-product-ui` (35 passed):

```text
running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s


running 35 tests
test empty_pages_have_no_rows ... ok
test error_lines_and_retry_flags ... ok
test http_get_activity_collaboration_404_propagates ... ok
test http_get_activity_collaboration_denied_propagates ... ok
test http_get_activity_collaboration_missing_lead_id_is_unavailable ... ok
test http_get_activity_absent_from_lead_list_is_none ... ok
test http_get_activity_derives_lead_then_record ... ok
test http_get_activity_missing_lead_is_none ... ok
test http_get_activity_second_hop_lead_gone_is_none ... ok
test http_get_activity_second_hop_missing_items_is_unavailable ... ok
test http_get_lead_denied_is_unauthorized_not_none ... ok
test http_get_lead_malformed_row_is_unavailable_not_none ... ok
test http_get_lead_missing_row_is_unavailable_not_none ... ok
test http_get_lead_parse_workspace_row ... ok
test http_get_lead_source_not_found_is_none ... ok
test http_get_lead_unregistered_target_404_is_error_not_none ... ok
   Doc-tests erpx_crm_product_ui
test http_list_activities_absent_lead_is_not_found_error ... ok
test http_list_activities_missing_items_is_unavailable_not_empty ... ok
test http_list_activities_request_shape_and_parse ... ok
test http_list_leads_missing_items_is_unavailable_not_empty ... ok
test http_list_leads_parse_page ... ok
test http_list_leads_request_shape ... ok
test http_not_found_detail_is_none ... ok
test http_rows_never_show_ids_as_names ... ok
test http_unauthorized_maps_to_error ... ok
test http_unavailable_on_transport_and_server_errors ... ok
test http_validation_errors_stay_local ... ok
test mock_activity_list_then_record_selection ... ok
test mock_failure_surfaces_error ... ok
test mock_lead_list_then_record_selection ... ok
test money_formats_minor_units ... ok
test picked_empty_lead_id_is_port_error_not_empty_page ... ok
test picked_lead_mounts_activities_for_picked_id ... ok
test qualified_counts_only_opportunities ... ok
test http_get_activity_transport_error_propagates ... ok

test result: ok. 35 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s


running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```

### Journey-to-evidence table (§2 journeys J1–J9)

Verdicts: **Covered (slice)** means the port method and screen exist and the cited recording-transport/mock tests prove found, not-found, malformed, denied and transport behavior at the port/helper level. **Absent remainder** means no port kind, screen or write exists in this crate.

| Journey | Verdict | Port method / screen | Evidence (test names) or remainder |
| --- | --- | --- | --- |
| J1 pipeline list | Covered (slice) | `list_leads` (cursor only); `LeadList`, `CrmHome` tiles | found `http_list_leads_parse_page`, `mock_lead_list_then_record_selection`; request shape `http_list_leads_request_shape`; malformed `http_list_leads_missing_items_is_unavailable_not_empty`; denied/transport `http_unauthorized_maps_to_error`, `http_unavailable_on_transport_and_server_errors`; list 404 `http_not_found_detail_is_none`. Remainder: server `q`/`stage` params unexposed, no search/stage UI, no cursor paging UI beyond first page |
| J2 pipeline record (full page) | Covered (slice, inline) | `get_lead`; detail reachable inline in `LeadList`, plus standalone `LeadRecord` | found `http_get_lead_parse_workspace_row`, `mock_lead_list_then_record_selection`; not-found `http_not_found_detail_is_none`, `http_get_lead_source_not_found_is_none`; malformed `http_get_lead_missing_row_is_unavailable_not_none`, `http_get_lead_malformed_row_is_unavailable_not_none`; denied `http_get_lead_denied_is_unauthorized_not_none`. `LeadRecord` is a standalone screen duplicating the `LeadList`-internal detail pattern; detail is reachable inline under the picked lead. Section URLs (`[recordSection]`) and canonical `/crm/{id}` routing absent |
| J3 record-panel (drawer) record | Covered (slice, inline only) | same `get_lead` inline detail in `LeadList` | same `get_lead` evidence as J2; no drawer/panel presentation, no `@record` parallel-route resolution |
| J4 prospects list | Absent remainder | none | no identities/prospects port kind or screen; G3 (list vs console) still undecided |
| J5 capture a new lead | Absent remainder | none; no writes at all | no form/screen; `canCreate`/`newWork` purchase gate unexercised |
| J6 lead detail commands + activities | Partial (activities read only) | `list_activities`/`get_activity`; `ActivityList` (inline under picked lead in `LeadList` via `LeadActivities`), plus standalone `ActivityRecord` | activities found `http_list_activities_request_shape_and_parse`, `http_get_activity_derives_lead_then_record`, `mock_activity_list_then_record_selection`, `picked_lead_mounts_activities_for_picked_id`; not-found `http_get_activity_missing_lead_is_none`, `http_get_activity_absent_from_lead_list_is_none`, `http_get_activity_second_hop_lead_gone_is_none`, `http_list_activities_absent_lead_is_not_found_error`; malformed `http_list_activities_missing_items_is_unavailable_not_empty`, `http_get_activity_collaboration_missing_lead_id_is_unavailable`, `http_get_activity_second_hop_missing_items_is_unavailable`; denied/transport `http_get_activity_collaboration_denied_propagates`, `http_get_activity_transport_error_propagates`, `http_get_activity_collaboration_404_propagates`. Commands (qualify, win/lost, reopen, reassign, link-guest, activity schedule/complete) absent; `ActivityRecord` duplicates the `ActivityList`-internal detail pattern |
| J7 identities | Absent remainder | none | no port kind/screen; customer-link review boundary (G5) unrecorded |
| J8 CRM reports/analytics | Absent remainder | none | no port kind/screen; owner assignment (G7) unrecorded |
| J9 Today CRM segment | Absent remainder | none in this crate | SALES-owned surface; no CRM-segment screen or deep-link proof here |

Boundary journeys B1–B4 (§2): absent from this crate by design; no B-journey evidence is claimed here. `-04` must still prove denial/redirect behavior from CRM surfaces toward B1/B2 before any retirement.

### Allowed and denied roles

Server side (routes the port uses): `GET /api/v1/holdings/{slug}/crm/leads` (pipeline HTTP), `GET .../crm/workspace/{lead_id}` (workspace detail HTTP), `GET .../crm/activities?leadId=` (activity workspace HTTP), `GET .../crm/collaboration-lead?id=` (collaboration-lead HTTP). Composition targets require work permission `commerce.read` plus the `crm` module/entitlement (`platform/composition/src/crm.rs`: `crm_entitlement`, `module: Some("crm")`, `require_permission("commerce.read")`; `crm_activity_workspace.rs` and `crm_collaboration_lead.rs` likewise). The port sends holding context as headers (`x-erpx-context-company`, `-assignment`, `-revision`, `-assignment-version`, optional branch/department), replacing any stale caller-supplied context headers; `http_list_leads_request_shape` proves the sent values, cursor escaping, host and `accept` headers against the recording transport.

Client side: HTTP 401 and 403 both map to `CrmError::Unauthorized`; screens render the sign-in-required block (`SIGN_IN_TEXT`, retryable). Code-aware not-found semantics (sweep `f51ef29262`): `get_lead` maps exactly `404` + `CRM_LEAD_NOT_FOUND`/`CRM_SOURCE_NOT_FOUND` to `Ok(None)` (not-found block), while a generic `404 NOT_FOUND` maps to `CrmError::NotFound` error block (`http_get_lead_unregistered_target_404_is_error_not_none` vs `http_get_lead_source_not_found_is_none`); denied (403 `CRM_MODULE_FORBIDDEN`) on `get_lead` stays `Unauthorized`, never `None` (`http_get_lead_denied_is_unauthorized_not_none`). `list_activities` for an absent lead surfaces `CRM_LEAD_NOT_FOUND` as a `NotFound` error, not an empty page (`http_list_activities_absent_lead_is_not_found_error`). Proven at port/helper level by `http_unauthorized_maps_to_error` (401 on lead list, 403 on activities), `error_lines_and_retry_flags` and `mock_failure_surfaces_error`.

Unproven: no test exercises a live signed-in, signed-out, wrong-holding or under-privileged role against the real gateway, so holding isolation, the `canCreate`/`canAct`/`canManage` and purchase splits (§5 risk), expiry/revocation and Shell-cache denial are all unproven for this slice. Note also that 401 (unauthenticated) and 403 (authenticated but forbidden, e.g. missing `crm` module) are conflated into the same "session has expired, sign in again" text; a forbidden user is told to sign in again. Recorded as a code issue below, not fixed here.

### Data round-trip statement

Proven by the recording-transport and mock tests: request shape (holding-scoped URLs `/api/v1/holdings/{slug}/crm/leads?cursor=`, `/workspace/{id}`, `/activities?leadId=`, `/collaboration-lead?id=` with escaping); response parsing with strict malformed-body rejection to `Unavailable` (missing `data` envelope, missing `items`, missing/malformed lead `row`, missing collaboration `lead_id`); minor-unit values preserved as `i64` through parsing (`250000` → `Some(250_000)`, `null` → `None`) and display formatting (`money_formats_minor_units`); rows never show ids as names (`http_rows_never_show_ids_as_names`); local validation (empty slug/id) failing before any transport call (`http_validation_errors_stay_local`, `picked_empty_lead_id_is_port_error_not_empty_page`).

Not proven and requiring live proof: every read against the real gateway and PostgreSQL (no live server is exercised by this crate's tests; `Rec`/`RouteRec`/`Mock` are in-process fakes whose fixtures were authored to the port's expected field names — lead `items[]`/`stage`/`expected_minor`, workspace `row`, activities `items[]`/`activity_type`, collaboration `lead_id` — cross-checked against server code by reading, not by a live call); server-side holding/company scoping of returned rows; money equality end-to-end in minor units against real rows. There are no writes in the slice, so no capture/qualify/win/activity-complete round trip, idempotency/replay safety, stale-version refusal, denial-leaves-no-partial-write, or re-read-after-write behavior is proven — the fake transports explicitly fail `POST` with "post is not used by reads". Any `-04` round-trip claim for mutations (J5/J6 commands) remains entirely open.

### Known server gaps affecting journeys

- **No single-activity GET.** The mounted activity routes are `GET .../crm/activities?leadId=` (list under a lead), `GET .../crm/activities/work` (work queue) and `POST .../crm/activities/{activity_id}/changes` (command). There is no `GET .../crm/activities/{id}`, so `get_activity` derives the lead via `GET .../crm/collaboration-lead?id=` (returns `lead_id`, or `data:null` when absent) and then scans that lead's activity list for the id. The two-hop derivation via collaboration-lead is the only honest path today; consequences: a standalone activity open costs two requests and a full per-lead list scan, absence is concluded from either hop, and a generic collaboration 404 propagates as a `NotFound` error rather than `None` (`http_get_activity_collaboration_404_propagates`) while `data:null` is `None` (`http_get_activity_missing_lead_is_none`).
- **`list_leads` filters unexposed.** The server pipeline read accepts search/stage filtering (J1 intent: `q` + stage); the port exposes only `cursor`. The Dioxus slice therefore cannot reproduce the J1 filtered list.
- **401/403 conflation (client-visible).** Module/permission denials (403) render the same sign-in-expired text as unauthenticated (401). See allowed/denied above.
- **Lenient list parsing asymmetry (minor, client).** Detail reads are strict (missing/malformed `row` → `Unavailable`), but list reads silently drop rows whose `id` is missing/non-string via `filter_map(lead_of)`/`filter_map(activity_of)`, and a missing/wrong-typed `nextCursor` silently becomes `None` (end of pages) instead of `Unavailable`. A malformed list row or cursor can therefore look like a shorter/complete page.

Code issues found during this review and deliberately not fixed (docs-only task): the 401/403 conflation, the lenient list-parsing asymmetry, and the `CrmHome` "Qualified" tile counting `expected_minor.is_some()` as a proxy for qualification (`qualified_count`, `qualified_counts_only_opportunities`) rather than lead/opportunity state. Also noted: `LeadRecord`/`ActivityRecord` standalone screens duplicate the `LeadList`/`ActivityList` inline-detail patterns (maintenance duplication, no behavioral defect observed). No other defects were observed in the slice; strict detail parsing, code-aware not-found mapping and transport-error mapping behaved as tested.

### Recommendation: go / no-go for release review

**GO for release review of the pattern slice as a pattern; NO-GO for release of the CRM product, for route retirement, or for any certification claim.**

The slice proves one repeatable read pattern — holding-scoped lead list + inline lead detail, and per-lead activity list + inline activity detail (with the two-hop single-activity derivation) — with found/not-found/malformed/denied/transport states well enough to review as the pattern for the remaining families. That is the whole of the GO.

Blockers that keep CRM itself out of release and keep every legacy CRM route retained:

1. No live data round trip: zero tests against the real gateway/PostgreSQL; fixture field names unproven live; no write path exists to round-trip (capture, qualify-once, win-against-confirmed-order, activity lifecycle, replay/stale-version refusals all unproven).
2. Coverage is J1/J2/J3 lead reads plus the J6 activities read out of J1–J9; J4 prospects/identities, J5 capture, J6 commands, J7 identities, J8 reports and J9 Today rows are absent remainders, and `list_leads` `q`/`stage` params remain unexposed.
3. Server gap above: missing single-activity GET forcing the two-hop collaboration-lead derivation.
4. Denied-role evidence is simulated (recorded 401/403), not live: no signed-out, wrong-holding or under-privileged live case has been run for this slice, and 403 renders misleading sign-in text.
5. No Shell-integration, drawer/section/deep-link, window-context, desktop/mobile or accessibility evidence exists in this crate; the §5 entry-criteria gate above was not re-evaluated by this submission.

Reviewer next action: rerun the crate suite command above, then pick one allowed and one denied live case per the `-05` rule in §3 against a restored candidate holding before any readiness status changes. Until blockers 1–4 close, no CRM journey may be retired per §4.




Container verification: 86 passed, 0 failed across 3 targets.
