# P05-APPS scope

Task `P05-APPS-01` (Define scope) in the [queue](../queue.json). This document defines the APPS family for `-02` standalone use, `-03` Shell integration ("Open in ERPX"), `-04` correctness ("Verify correctness") and `-05` release review. It changes no code. A journey listed here was traced to a file read for this task; gaps are recorded instead of filled by inference.

Sources read: [GOAL.md](../../../../GOAL.md) delivery-sequence table (P05 row) and P04 row; the Foundation section of [production-plan.md](../../../production-plan.md) and its Apps/Feed passages; [p03.md](p03.md) for document style; legacy intent maps under [intents/](../intents/) (`account.csv` holds the `apps` owner rows); the trace register [cases.csv](../trace/cases.csv); current behavior under `docs/contracts/next/` (see §1.3); and the Next/Rust surfaces named in §1.

## 1. Family-to-owner mapping

### 1.1 What "APPS" is

APPS is the launcher/Feed product. Per `AGENTS.md` ("Apps keeps the stable `apps` app/CLI identity in `apps/launcher/`"), per `docs/contracts/next/product-separation.md` ("Apps is a product at `apps/launcher`, port 3216" and ADR-050 summary: Apps is the Feed product; the separate Work application and SSO audience are retired), and per `docs/contracts/next/route-table.md` ("Apps owns Feed"), the family owns entry, workspace choice, role choice, and the holding-scoped daily surfaces (Home/Feed, Inbox, Work queues, Calendar, Knowledge, Projects-routines, Insights/Executive, Leave/Overtime, Posts, Staff tasks, Requests) that a signed-in member opens inside one holding. It does not own the business records those surfaces point at; each destination's owner still enforces its own authority (route-table and product-separation notes).

### 1.2 Surfaces and owners (exact paths)

| Surface | Path | Role |
| --- | --- | --- |
| Next app (stable `apps` identity, `@erpx/app-apps`) | `apps/launcher/` (`package.json`, `src/app/**`) | Host composition only. Representative files read (`src/app/page.tsx`, `login/page.tsx`, `product-entry/page.tsx`, `choose-work-role/page.tsx`, `layout.tsx`, `launch/route.ts`) re-export from `@erpx/platform-workplace`; holding pages (e.g. `holdings/[holdingSlug]/home/page.tsx`, `inbox/page.tsx` as read) re-export from `@erpx/product-apps-ui`. 83 `page.tsx` files under `apps/launcher/src/app` (counted); only 2 `route.ts` files: `account/continue/route.ts`, `launch/route.ts`. |
| Rust launcher (`erpx-launcher`) | `apps/launcher/Cargo.toml`, `apps/launcher/src/main.rs`, `apps/launcher/index.html`, `apps/launcher/FALLBACK.md` | Dioxus entry point. `main.rs` launches `erpx_ui::FoundationScreen` (Blitz/native, Blitz/WASM, or DOM `dioxus::launch`). `FALLBACK.md` defines the `/blitz/` + `/dom/` serving contract from P03-RENDER. Today it renders the in-memory sample inbox (see §2, J12 note and §4), not holding data. |
| Shared Dioxus screen | `platform/ui/src/lib.rs`, `platform/ui/src/foundation.rs` (`FoundationScreen`, `visible()`/`step()`/`snapshot()`), `platform/ui/src/foundation.css` | The only Dioxus business screen for this family today. P03-RENDER records its limits: completing an item changes the current session only; reload restores fixtures; no action changes a payroll, payment or order. |
| Product assembly (`@erpx/product-apps-ui`) | `products/apps/ui/` (`package.json` exports, `src/routes/holdings/[holdingSlug]/**`, `src/components/inbox-preview.tsx`) | Composes the holding pages. Representative read: `products/apps/ui/src/routes/holdings/[holdingSlug]/home/page.tsx` delegates to `@erpx/platform-workplace/routes/holdings/[holdingSlug]/_presenters/home/screen`. 77 `page.tsx` files under `products/apps/ui/src/routes` (counted). `inbox-preview.tsx` is explicitly design samples only ("This screen does not read or write messaging data"). |
| Workplace presenters/shell (`@erpx/platform-workplace`) | `platform/workplace/src/entries/workspace.tsx`, `platform/workplace/src/routes/**` (incl. `holdings/[holdingSlug]/_presenters/**`, `choose-work-role/`, `launch/route.ts`, `login/`) | Where the Next behavior actually lives: workspace chooser/Feed entry, role choice, launch, and the holding presenters the product pages delegate to. Read directly: `entries/workspace.tsx` (session, SSO redirect, `productLaunchChoices`, `adminLaunchChoices`, `buildAppsCompanies`, remembered-workspace redirect) and `routes/launch/route.ts` (workspace/front launch, role-recovery redirect). The full presenter tree was listed, not read file-by-file (gap G3). |
| Business owners (server + UI) | `modules/collaboration/server/` (`@erpx/collaboration-server`, `erpx-collaboration-server`) + `modules/collaboration/ui/` (`@erpx/collaboration-ui`); `modules/operations/server/` (`@erpx/operations-server`) + `modules/operations/ui/` (`@erpx/operations-ui`); `modules/work-projection/server/` (`@erpx/work-projection-server`) + `modules/work-projection/ui/` (`@erpx/work-projection-ui`) | The trace register proposes `erpx-collaboration-server;erpx-operations-server` for every `apps` case read, and `products/apps/ui/package.json` depends on collaboration/operations/work-projection (server and UI) plus files, identity-access, manage-erpx, support, records, projects, field-service. `work-projection` supplies the launcher reads the entry uses (`product-launcher`, `admin-launcher`, `account-switcher`, `workspace-entry-presentation-query` — imports read in `entries/workspace.tsx` and `account/continue/route.ts`). Collaboration supplies Inbox/Calendar/Work/knowledge behavior (crate/test names listed under `modules/collaboration/server/Cargo.toml`, e.g. `inbox_http`, `messaging_http`, `collaboration_work_http`, `handbook`); Operations supplies queue/routing/staff-work/routine behavior (e.g. `operations_queue_read`, `staff_work_http`, `routine_run_http`). |
| Adjacent authorities (not APPS owners) | `modules/identity-access/server/` (`@erpx/identity-access-server`), `modules/commercial/server/` (`@erpx/commercial-server` product registry), `platform/composition/`, `platform/client/` (`erpx_client::Inbox` used by `foundation.rs`) | Session/SSO, product registry and package/purchase gating, and the typed client. APPS calls them; it must not reimplement their decisions. |

No `modules/apps/` exists (module list read: `modules/` contains collaboration, operations, work-projection, identity-access, commercial, etc., but no `apps`). APPS is a product/app identity over those owners, not a business-owner module. Creating one is out of scope for `-01`; `-02` must state explicitly whether Dioxus screens land in `platform/ui` + `products/apps/ui` (Rust) or in an owner UI crate (gap G4).

### 1.3 Contracts

The task brief names `contracts/next/`; in this tree the directory is `docs/contracts/next/`. There is no single APPS contract file. Behavior is split across:

- `docs/contracts/next/route-table.md` — Feed ownership, `/` on Apps, `/applications` redirect, `/account/continue`, destination catalog notes.
- `docs/contracts/next/product-separation.md` — Apps/Feed entry, workspace picker, role/package gating, dirty-draft launch guard, notifications-only entry, source-record entry rules.
- `docs/contracts/next/workplace-ux.md` — daily navigation (Feed, My work, Calendar, Messages), launcher/search/sidebar sharing one permission-filtered mapping.
- `docs/contracts/next/messaging.md` — Inbox HTTP contract under `/api/v1/holdings/[holdingSlug]/messaging`.
- `docs/contracts/next/calendar.md` — Calendar reads/writes under the workspace base.
- `docs/contracts/next/identity-access.md` — holding entry / Apps workspace picker (linked from route-table).

Gap: no intent row or contract section defines an APPS-owned write command. Every `apps` intent read is a GET/list/entry/record-section load except the form-open and sign-in/role-choice notes below. `-02` must not invent APPS writes; mutations stay with the owning server (Work actions, Calendar commands, messaging POSTs, Leave/Overtime submits) reached through the owner contract.

## 2. User-journey inventory

All 87 `apps` rows in `docs/status/foundation/intents/account.csv` were counted; the journeys below group them. Each cites at least one intent `case_id` and the Next path(s) read or listed for that URL. "Launcher" = `apps/launcher/src/app/...`; "Product" = `products/apps/ui/src/routes/...` (the launcher re-export target for holding pages, verified by reading Home and Inbox; per-file equivalence for the remaining pages is listed from the trace register, not individually read — gap G3). Deny/failure wording follows the intent `deny`/`failure` columns: signed-out or other-holding actors see none of the holding data; load failure shows an error without partial data.

Entry journeys (no holding scope yet):

- J1 — Sign in, then continue to the requested workspace. Intent `T-3968d87fe37f` (Launcher sign-in GET; viewing signs nobody in), `T-b4c0c55c63ad` (Account continue GET handler). Next: `apps/launcher/src/app/login/page.tsx` → `@erpx/platform-workplace/routes/login/page`; `apps/launcher/src/app/account/continue/route.ts` → `@erpx/work-projection-server/public/account-switcher` (`accountContinueRequest`). Route-table: `/account/continue` checks the source workspace after SSO or returns to Apps.
- J2 — Open Apps, choose a workspace (or open the only one directly), then open an app. Intents `T-0a66e2fc6fa8` (Product entry), `T-803ac764fedd` (Apps home), `T-4bdc9aabd9c3` (Applications redirect to `/?launcher=open` with all applications open). Next: `apps/launcher/src/app/page.tsx` and `product-entry/page.tsx` → `platform/workplace/src/entries/workspace.tsx`; `apps/launcher/src/app/applications/page.tsx` (read: `redirect("/?launcher=open")`); `apps/launcher/src/app/launch/route.ts` → `platform/workplace/src/routes/launch/route.ts` (workspace target, front-launch exception for POS/PMS, GET HTML 403/404 → role-recovery 303; JSON/POST failures keep status, never cross-host redirect). Anonymous → SSO sign-in; only authorized workspaces listed; entry failure opens nothing.
- J3 — Choose a work role for an in-progress launch. Intent `T-36c4721f4b78` (viewing selects no role; stale choices rejected at selection). Next: `apps/launcher/src/app/choose-work-role/page.tsx` → `@erpx/platform-workplace/routes/choose-work-role/page`. Anonymous → sign-in; launch without an authorized workspace offers no roles.
- J4 — Holding shell frames nested pages. Intents `T-788dbfa4b327` (Apps layout shell), `T-3110672f010d` (Holding layout shell). Next: `apps/launcher/src/app/layout.tsx` → `@erpx/platform-workplace/routes/layout`; `apps/launcher/src/app/holdings/[holdingSlug]/layout.tsx` (listed; content not read — gap G3). Signed-out/other-holding cannot use the shell to reach holding data; shell failure renders no nested data.

Holding-scoped daily journeys (signed-in member of the target holding; pattern: Launcher page → Product page → workplace presenter):

- J5 — Home/Feed. Intents `T-dfc4e0d7cfce` (Home list). Next: `holdings/[holdingSlug]/home/page.tsx` in both trees (read in both; product delegates to `_presenters/home/screen`).
- J6 — Inbox: list, messages, teams, notifications. Intents `T-a9cbdf24eb55`, `T-994424d8321f`, `T-ff6c9120dff0`, `T-e2b7d8dafc9f`. Next: `holdings/[holdingSlug]/inbox/{page,messages/page,teams/page,notifications/page}.tsx` in both trees (Inbox root read in both). Behavior contract: `docs/contracts/next/messaging.md`; product-separation adds the notifications-only restricted entry (no chats/teams composition). The Dioxus `InboxPreview`/sample-inbox screens are design samples, not this journey's data path.
- J7 — Work queues. Intents `T-53886438739f` (Work list), `T-10f7c67f8ef5` (for-me), `T-a40a10f60131` (all), `T-e016e250a37a` (waiting), `T-de74b7198f35` (completed), `T-44d7c031201a` (actions), `T-493f70a4255f` (tracking), `T-ee758d86954c` (reports), `T-65c45e47ced4` (requests), `T-5ead7aaa07b3` (team), `T-9e6741e26aa0` (approvals), `T-7f42238fbf56` + `T-417a26b346c3` (routing list/entry), `T-836620a4916f` + `T-088d2f5db587` (department-approvals list/entry). Next: `holdings/[holdingSlug]/work/{page,for-me,all,waiting,completed,actions,tracking,reports,requests,team,approvals,routing,department-approvals}/page.tsx` in both trees, plus `@record/work/...` detail pages for routing/department-approvals entries.
- J8 — Calendar: mine, team, coverage. Intents `T-b0a641ddaaae`, `T-b094566cb2d6`, `T-57bada180a99`, `T-82406612da1b`. Next: `holdings/[holdingSlug]/calendar/{page,mine/page,team/page,coverage/page}.tsx` in both trees. Contract: `docs/contracts/next/calendar.md` (reads never initialize approvals or execute transitions).
- J9 — Knowledge: guides, handbook (published/drafts/editors), help, roadmap. Intents `T-a72437f52de6`, `T-dc1709863056`, `T-618dba08c497`, `T-105d7f60de1a`, `T-e75d61b3846d`, `T-62f65fd25fa5`, `T-a9d6f47bcddb`, `T-220c682678a9`, entries `T-2287963f16ae`/`T-7f38be203425`/`T-a269c232b905`/`T-ac3e69106c06`. Next: `holdings/[holdingSlug]/knowledge/{page,guides,help,roadmap,handbook,handbook/published,handbook/drafts,handbook/editors}/page.tsx` in both trees, plus `@record/knowledge/handbook/published/[id]/...`.
- J10 — Projects-routines: tasks, operations, routines. Intents `T-3613eff9766c`, `T-797f51e72a2d`/`T-89863f928293`/`T-9388db297d1d`/`T-aac5f9b977c3` (tasks), `T-204a56502d68`, `T-3ca872ee2eee`/`T-a23682e5e405`/`T-e0f04422b276`/`T-aaa78775e9f1` (operations), `T-709164659a16`, `T-095c72b69cc6`/`T-94062f8a5573`/`T-9ab08161db19` (routines). Next: `holdings/[holdingSlug]/projects-routines/{tasks,operations,routines}/page.tsx` and `[id]/[recordSection]` pages in both trees, plus `@record/projects-routines/...` and `tasks/new` (create-form open only; no intent read claims a submit).
- J11 — Insights/Executive: list, reports, source records. Intents `T-5dd702a4e9c6`, `T-cfde82e3e30d`, `T-3e2ea4c5746b`, `T-0daaed07b816`/`T-b6bf86207b7b`/`T-dcb4060a8750`/`T-dce35073ce43` (executive_source), `T-0791b7864dd3`/`T-a839aa2bbc83`/`T-e686ae6d04be`/`T-ef424f5a28e1` (executive_sources). Next: `holdings/[holdingSlug]/insights/executive/{page,reports/page,reports/[reportId]/page,records/...}` in both trees. Product-separation: Company Executive library/report/canvas and scoped MCP are Apps workflows but keep their independent permission/release; moving the destination adds no Finance purchase or IAM authority.
- J12 — Leave, Overtime, Posts, Staff tasks, Requests, Tasks (people_payroll), and the unmatched record panel. Intents `T-9ff1f7e065ae` (new leave form opens blank, submits nothing), `T-d28cef6abdc0`, `T-291a4e066d23`, `T-c4ef46a754b9` (overtime), `T-ea1e4e748aa5` (posts entry), `T-8826156ff521` (staff tasks), `T-70a7f4e47b61` (requests), `T-caabc5e2918a`/`T-d07a39a53bb2` (tasks/people_payroll), `T-1296b72f0560` (unmatched `@record/[...path]` panel). Next: `holdings/[holdingSlug]/{leave,leave/new,overtime,overtime/[id],posts/[id],staff-tasks,requests,tasks/people_payroll/[id]}/page.tsx` and `@record/[...path]/page.tsx` in both trees.

Not a journey: the Dioxus sample inbox in `platform/ui/src/foundation.rs` and `products/apps/ui/src/components/inbox-preview.tsx`. Both are explicitly fixture/design-sample state (P03-RENDER; component header). They prove rendering/filter/keyboard behavior only and must not be cited as J6/J7 data behavior.

Gaps and conflicts:

- G1 — No `apps` intent file exists; the 87 rows live in `intents/account.csv` with `owner=apps` while their URLs belong to the launcher app. The trace register confirms the split (`legacy_app=launcher`, `review_owner_proposed=apps`). `-02` should treat `account.csv` `owner=apps` as the APPS intent source and not create a parallel map.
- G2 — Duplicate intent rows: the same label appears more than once (e.g. Work department approvals entry `T-088d2f5db587` and `T-2b86c0dc6caf`; several handbook-published and executive-source entries). They are distinct case IDs over parallel `@record` and main-slot pages. `-04` must test both slots or record why they are one behavior; do not silently deduplicate.
- G3 — Only representative pages were read in full (entry, login, role, applications, Home, Inbox root, layouts, launch, continue). The remaining holding pages are evidenced by directory listing + trace rows + product `package.json` exports, not by reading each presenter. `-02` entry work must read the presenter for each journey it claims.
- G4 — Ownership of new Dioxus screens is undecided (platform/ui vs owner ui crates vs a new products/apps Rust crate). The architecture file-placement table (`docs/status/foundation/architecture.md`) puts program startup in `apps/<id>`, multi-module assembly in `products/<product>/ui`, and business screens in `modules/<owner>/ui`. APPS screens compose several owners, so the split must be decided in `-02` before Shell work starts.
- G5 — `products/apps/ui/src/routes/api/**` contains no files today (directories listed, no `route.ts` found), although `package.json` exports several `.../routes/api/v1/...` route paths (posts reaction/follow/task, handover, operations, stories). The exports may be stale. `-02` must verify each export resolves before promising an API surface; the only launcher `route.ts` files actually present are `launch` and `account/continue`.
- G6 — Contract conflict to resolve, not guess: route-table/workplace-ux describe Feed/My work/Calendar/Messages as daily navigation, while product-separation describes holding entry requiring explicit Company/branch/department selection with remembered choice never auto-selecting. Both can hold (picker orders, authority selects), but `-03` Shell behavior must state which rule governs auto-open when exactly one destination exists (`entries/workspace.tsx` currently auto-opens a single-workspace product root directly).

## 3. Dioxus scope for -02 to -05

Order is fixed by GOAL.md P05: scope → standalone → Shell → correctness → release review, per family. A scaffold or screenshot alone cannot close the product.

### P05-APPS-02 Standalone use

Deliver the launcher as a standalone Dioxus app (web Blitz, web DOM fallback, macOS native — the three builds in `apps/launcher/src/main.rs` + `FALLBACK.md`) that completes J1–J5 end to end against a real Account session: sign-in handoff, workspace chooser with only authorized workspaces, single-workspace direct open, role choice with no selection on view, holding shell, Home/Feed. Data round trips: session/workspace/role reads via the existing owner ports (`identity-access`, `work-projection` launcher/account-switcher reads); no APPS-owned writes. Allowed: signed-in user with an authorized workspace in the selected holding. Denied: anonymous (→ SSO), other-holding membership (sees none of that holding's choices), stale role choice (rejected at selection). Includes the `/applications` → `/?launcher=open` redirect and `/account/continue` return-to-requested-page behavior. Excludes J6–J12 record data until their owner reads are bound (see `-03`/`-04`); standalone must show loading/empty/error/offline states instead of fixture rows.

### P05-APPS-03 Open in ERPX (Shell integration)

Open the same screens inside the Shell/launcher surface without relearning steps: deep links from other products land on the same holding journey (including `@record` drawer/panel variants, J12), product-switch dirty-draft guard preserved (Keep editing / Escape / close keep the draft; explicit discard only), company/branch/role independent per window, role-allowed start page selectable. Data round trips: launch handoff through `/launch` semantics (GET HTML denial → role/package recovery; JSON/POST denial keeps status), remembered-workspace presentation without auto-selecting authority. Allowed/denied as in `-02`, plus: a user with only Admin/another product can still open the picker modal but gains no destination authority; selecting a picker node previews without mutating page or browser memory.

### P05-APPS-04 Verify correctness

For every journey J1–J12: allowed role succeeds, denied roles fail closed (signed-out, other-holding, unauthorized, wrong-company/branch where the intent scopes it), failure shows error without partial data and changes nothing. Verify reads change no business state; verify each owner mutation reached from APPS (Work actions, Calendar appointments/announcements, messaging sends/reads, leave/overtime submits) round-trips through its owner with idempotency/version rules from `messaging.md`/`calendar.md`, and that APPS adds no second writer. Reconcile duplicate intent rows (G2) slot by slot. Render checks at narrow/medium/wide widths, keyboard/focus, reduced motion, loading/empty/error/offline per GOAL.md UX rules; Blitz and DOM fallback both exercised.

### P05-APPS-05 Submit for release review

Assemble the readiness pack: journey-by-journey evidence (allowed/denied/failure per journey), data-round-trip witnesses, renderer matrix results, retained-consumer list (§4) with retirement proofs, known issues. Submitting records readiness only; it does not authorize release (GOAL.md P08 pattern applies per product). Any journey without allowed+denied evidence stays open here, not waived.

## 4. Retained TypeScript consumers and retirement criteria

Must keep working until replacement is proven (GOAL.md: "Retire a legacy route only after proving its replacement"; P03-CUT open items require signed-in/denied, replay, logout and rollback proof before switching traffic or deleting legacy consumers):

- `apps/launcher` Next app (`@erpx/app-apps`): all 83 pages + `launch`/`account/continue` routes. This is the production entry today (Holding hosts via gateway 3100; package `dev` script runs `bun run dev -- --app=apps`).
- `products/apps/ui` (`@erpx/product-apps-ui`): 77 product pages re-exported by the launcher, plus `inbox-preview.tsx` samples.
- `platform/workplace` (`@erpx/platform-workplace`): entries, launch, login, layout, choose-work-role, and every `_presenters/*` screen the product pages delegate to.
- Owner TypeScript: `modules/work-projection/server` + `ui` (launcher/entry/account reads), `modules/collaboration/server` + `ui`, `modules/operations/server` + `ui`, and the `products/apps/ui` dependencies on identity-access, commercial (via workplace entry), files, support, records, projects, field-service servers/UIs.
- Rust today: only `erpx-launcher` + `platform/ui` `FoundationScreen` sample inbox. It replaces rendering, not data behavior.

Retirement criteria (all required per route/journey, in order): (1) Dioxus standalone passes the journey's allowed case against the real owner read; (2) denied and failure cases match the intent `deny`/`failure` text with no partial data; (3) Shell/deep-link entry reaches the same journey; (4) data round-trip witness recorded for any mutation; (5) no remaining caller imports the TS page/presenter (search + typecheck). Only then may the Next page/presenter be deleted. The sample inbox (`foundation.rs` fixtures, `inbox-preview.tsx`) retires when J6/J7 read real owner data; until then it must stay labeled as samples and must never be reported as replacement evidence.

## 5. Entry criteria for -02, blockers and risks

Entry requires reviewed P04-READY evidence first (GOAL.md P04 row: "Require reviewed P04-READY evidence before dispatching product implementation"; queue `P04-READY` = "Certify the shared base for per-app teams", currently `planned`, as are `P04-LOGIN`, `P04-SHELL`, `P04-LOCAL`). `-02` dispatch is therefore blocked until P04-READY closes with: first-administrator bootstrap, branch/organization login, role-specific Tiles/Inbox start page with deep links, per-window context isolation, and macOS Local/Server/LAN modes proven. This `-01` scope document may be prepared in parallel; product implementation may not start on it alone.

Blockers:

- P04-READY open (above). APPS standalone depends on login, role start pages and window isolation that P04 owns.
- G4 undecided: where Dioxus APPS screens live. Starting `-02` without this decision forks the screen set between standalone and Shell, which GOAL.md forbids ("one product interface across standalone, embedded and detached windows").
- G5: stale product API exports. Any `-02` plan that assumes `products/apps/ui` API routes exist must first prove they resolve.
- Owner-read binding: J6–J12 presenters delegate to workplace screens whose owner reads (collaboration/operations/work-projection Rust ports) were not verified in `-01`. `-02` must name, per journey, the exact read port or record the journey as blocked — not substitute fixtures.

Risks:

- Fixture leakage: the existing Dioxus sample inbox looks complete (filter, search, keyboard, drawer). Treating it as J6/J7 progress would fake the round trip GOAL.md requires.
- Authority widening: the workspace picker, remembered choice, or single-destination auto-open (`entries/workspace.tsx`, G6) must never grant a destination; owner pages still enforce purpose/current authority/release/record policy.
- Duplicate-slot drift (G2): fixing the main page but not its `@record` twin (or vice versa) leaves a denied/allowed mismatch on the same URL family.
- Renderer drift: Blitz canvas focus behavior is DOM-build-only per P03-RENDER; `-04` keyboard evidence must be recorded per renderer, not assumed shared.

## 6. Evidence commands (rerunnable)

Run from the repository root. These confirm today's claims without starting services:

```bash
# Queue state for this family and the P04 gate
python3 -c "import json; d=json.load(open('docs/status/foundation/queue.json')); [print(t) for t in d['tasks'] if t['id'].startswith(('P05-APPS','P04'))]"

# Intent source: 87 apps rows in account.csv; trace agrees (launcher app, apps owner)
grep -c ",apps," docs/status/foundation/intents/account.csv
grep -c "apps/launcher" docs/status/foundation/trace/cases.csv

# Launcher surface inventory (83 pages, 2 routes) and product mirror (77 pages)
find apps/launcher/src/app -name "page.tsx" | wc -l
find apps/launcher/src/app -name "route.ts" | sort
find products/apps/ui/src/routes -name "page.tsx" | wc -l
find products/apps/ui/src/routes/api -type f | wc -l   # G5: expect 0

# Entry chain reads (J1-J4)
cat apps/launcher/src/app/page.tsx apps/launcher/src/app/applications/page.tsx
cat apps/launcher/src/app/account/continue/route.ts apps/launcher/src/app/launch/route.ts

# Dioxus launcher today: sample inbox only, three renderer builds
grep -n "FoundationScreen" apps/launcher/src/main.rs platform/ui/src/lib.rs
cargo test --locked -p erpx-edge -p erpx-catalog -p erpx-client -p erpx-ui
```

Behavioral confirmation (signed-in browser, development hosts only; never staging): open the Apps entry on a Holding host, confirm anonymous → SSO, authorized workspaces only, `/applications` landing on `/?launcher=open`, role choice offering roles without selecting one, and a wrong-holding account seeing no choices. Record device, renderer, viewport and results per journey; health checks alone do not establish completion.

Unverified in `-01` (by design — documentation/discovery only, no services started, no Cargo run): live presenter behavior for J5–J12 beyond directory/trace evidence (G3), owner-read parity for each journey, and any APPS write round trip. `-02` must close these with executable evidence before claiming standalone use.

## 7. Release review submission — P05-APPS-05

Refresh date: 2026-12-18. Checkout HEAD `6777bc0fd500ca4a67e1f903b378ca71992503be` (`codex/erpx-dioxus-foundation`); the working tree was dirty with other lanes' uncommitted work at run time, and test counts were re-grepped after the run and matched the runner. This refresh replaces the 2026-12-16 §7 text, which is stale: it described 19 reads-only integration tests over Posts+Notices and no writes. The crate, the standalone wiring, and the Shell wiring have all changed since. Evidence cited here is the family crate suite run below plus source inspection of `apps/launcher` (standalone) and `platform/ui` (Shell) as they exist in this tree. Submitting records readiness only; it does not authorize release and is not certification (§3, GOAL.md P08 pattern). Anything labeled unproven below stayed open, not waived.

Crate suite (Foundation container, bind-mounted checkout; run 2026-12-18 on the prescribed context/key):

```bash
DOCKER_CONTEXT=colima-erpx-foundation ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1 docker-compose -f .devcontainer/foundation/compose.yaml exec -T workspace sh -c 'cd /workspace/erpx && export ERPX_BUN_BIN=/usr/local/bin/bun CARGO_BUILD_JOBS=1 PATH=/usr/local/cargo/bin:$PATH RUSTC_WRAPPER=""; cargo test --locked -p erpx-apps-product-ui'
```

The build waited on the shared build-directory lock before compiling (`Blocking waiting for file lock on build directory`, then `Finished test profile ... in 10m 09s`); test execution itself was 0.01s per binary. Verbatim result summary:

```text
     Running unittests src/lib.rs (target/debug/deps/erpx_apps_product_ui-66e2dc8d4d9ca152)
running 77 tests
test result: ok. 77 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s

     Running tests/screen_tests.rs (target/debug/deps/screen_tests-299f60ce2fb7126c)
running 53 tests
test result: ok. 53 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s

   Doc-tests erpx_apps_product_ui
running 0 tests
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```

Exact counts: **130 tests passed, 0 failed** (77 library unit tests + 53 `screen_tests` integration tests, 0 doc-tests). By source file the unit tests are `port.rs` 39, `screens.rs` 23, `calendar.rs` 10, `compose.rs` 5. No cargo ran on the host in this lane; the two wiring crates touched below (`erpx-launcher`, `erpx-ui`) were inspected, not test-run, in this lane.

### 7.1 What the crate is now

`products/apps/ui-dioxus/` (crate `erpx-apps-product-ui`; `src/lib.rs` exports `calendar`, `compose`, `port`, `screens`): `port.rs` 3,217 lines, `screens.rs` 5,188, `calendar.rs` 1,311, `compose.rs` 448, `tests/screen_tests.rs` 2,996. The `AppsPort` trait (`port.rs:315`) now has 17 operations, not the old four reads: `list_posts`, `get_post`, `list_notices`, `get_notice`, `list_post_comments`, `publish_comment`, `publish_comment_reply`, `publish_post`, `set_post_reaction`, `set_post_follow`, `publish_notice`, `list_notifications`, `set_notification_state`, `get_published_menu`, `list_published_menus`, `submit_menu`, `list_milestones`, plus default scope helpers (`company_audience`/`branch_audience`/`department_audience`/`branch_scoped`/`in_scope`/`scope_stamp`). Components in `screens.rs`/`compose.rs`/`calendar.rs`: `AppsHome`, `PostList`, `PostRecord`, `PostActions`, `PostComments`, `PostCompose`, `NoticeList`, `NoticeRecord`, `NoticeCompose`, `NotificationList`, `MenuForm`, `Calendar`, `CalendarView`, `CalendarViewAt`. HTTP base is `{base}/api/v1/holdings/{escaped-slug}` plus suffixes `/feed`, `/posts/{id}`, `/posts/{id}/comments`, `/feed/{id}/reactions`, `/feed/{id}/follows`, `/inbox/notices`, `/inbox/notices/{id}`, `/inbox/notifications`, `/inbox/notifications/{id}/state`, `/agent/supplementary-menus/{id}/published`, `/agent/supplementary-menus` (published list), `/agent/supplementary-menus/{id}/submissions`, and milestones via `GET .../page?skipDay=1[&tag=]` in `calendar.rs:91` (`fetch_milestones`).

What the suite is: 77 unit tests over port parsing/error mapping, screen pure helpers (draft/lock/intent matrices, cursors, joins/dedupes, field parsing, gated-field handling), compose helpers, and calendar date/grouping/parsing; 53 integration tests over `HttpAppsPort` against a recording fake `Transport` (`Rec`, which records method/URL/headers/body and replays a canned `(status, body)` or transport error, with a separate post reply slot) and a fixture `Mock` implementing `AppsPort`. No test mounts a Dioxus component, builds a `VirtualDom`, opens a browser, or touches a database or a live server. Two unit tests named `stylesheet_uses_ui_tokens_reduced_motion_and_44px_targets` (in `calendar.rs` and `screens.rs`) assert CSS source strings; they are not rendered-DOM evidence.

### 7.2 Standalone wiring — `apps/launcher` as it exists now

`erpx-launcher` (`apps/launcher/Cargo.toml`) depends on `erpx-apps-product-ui` and `erpx-ui`. Entry is `src/main.rs`: `select::selection()` picks a product, `catalog::open(Some(product))` verifies the catalog bundle for the context, and `Product::Apps => apps::AppsStandalone` (`main.rs:249`) is mounted through `ProductRoot`; denial renders `DeniedRoot` and no selection renders `ShellRoot`, both wrapping `erpx_ui::FoundationScreen()` (the Shell), and password recovery renders `RecoveryRoot`. The old §1.2/§7 claim that the launcher only renders the in-memory sample inbox is no longer true for the Apps product path.

`AppsStandalone` (`apps/launcher/src/apps.rs:270`, 422 lines) builds one `HttpAppsPort` from `select::stand("APPS")` (non-WASM: `ERPX_APPS_SLUG`, base `ERPX_APPS_BASE_URL` or `ERPX_INBOX_BASE_URL` or `http://127.0.0.1:3100`, `cookie` from `ERPX_INBOX_COOKIE`, `host` from `ERPX_APPS_HOST` or a derived `{slug}.erpx.localhost:3443`; WASM: slug from hostname, empty base/headers) with `erpx_ui::live_transport()`, and attaches `select::context("APPS")` when present (WASM context is always `None` via `context_checked`). It exposes a 14-tab `Screen` enum (`Home`, `Posts`, `Post`, `PostActions`, `PostComments`, `PostCompose`, `Notices`, `NoticeCompose`, `Notice`, `Notifications`, `MenuForm`, `Calendar`, `CalendarView`, `CalendarViewAt`) with unique keys/labels; record screens (`Post`, `PostActions`, `PostComments`, `Notice`) are reached by typing an ID into a lookup box (non-blank, ≤100 chars, button or Enter). `apps.rs` carries 2 unit tests (`every_screen_has_unique_key_and_label`, `lookup_ready_needs_short_nonblank_text`); those are in the `erpx-launcher` crate and were **not** run in this lane — the run above is only `-p erpx-apps-product-ui`. Renderer selection remains compile-time in `main.rs` (Blitz native/WASM or DOM `dioxus::launch`) per `FALLBACK.md`; no renderer was exercised here.

### 7.3 Shell wiring — `platform/ui` as it exists now

`erpx-ui` (`platform/ui/Cargo.toml:32`) depends on `erpx-apps-product-ui`. In `platform/ui/src/foundation.rs`, `live_apps_port()` builds `HttpAppsPort` from `live_config()` (base/slug/anchor plus `client_transport(fingerprint)`), falling back to `default_base()` with an empty slug and `blocked_transport(error)` on config error, sets the `cookie` header from `ERPX_INBOX_COOKIE` and a `host` header from the anchor on non-WASM, and attaches `live_context()` when present. `AppsPanel` mounts only three components — `AppsHome`, `PostList`, `NoticeList` — stacked in one `fx-card` section; the other standalone screens (`PostRecord` as a standalone route, `PostActions`, `PostComments`, `PostCompose`, `NoticeCompose`, `NoticeRecord`, `NotificationList`, `MenuForm`, all three Calendar screens) are **not** mounted in the Shell panel. The panel renders only when `apps_active(area, sections, tiles)` (`foundation.rs:575`): the current area is exactly `collaboration` and either a server section with id `collaboration` or a tile whose term is `collaboration` is present. Two unit tests gate this (`apps_active_requires_the_collaboration_area_and_an_entitlement`, `apps_active_ignores_the_module_and_records_tiles_without_a_server_section`); they are in the `erpx-ui` crate and were **not** run in this lane. Shell context (company/branch/role per window, dirty-draft guard, deep links) is `FoundationScreen` behavior and was not exercised here.

### 7.4 Journey-to-evidence (per §2 J1–J12), refreshed

Coverage below means recording-transport/fixture tests in this crate plus the wiring inspected above. It does not mean live HTTP, session, database, or rendered evidence, which §7.6 records as unproven for every row.

| Journey (§2) | Covered slice (client + fixture tests) | Absent remainder (unproven, still open) |
| --- | --- | --- |
| J1 sign-in / account continue | None in this crate | Sign-in handoff, `account/continue` return, SSO redirect — absent from crate and from both wirings inspected |
| J2 product entry / workspace choice / launch | Standalone product selection only: `main.rs` routes `Product::Apps` through catalog verification to `AppsStandalone`; Shell gate `apps_active` (inspected, its 2 unit tests not run here) | Workspace picker, single-workspace open, `/applications` redirect, `/launch` semantics, picker authority rules — absent |
| J3 work-role choice | None | Role choice and stale-choice rejection — absent |
| J4 holding shell | Shell `AppsPanel` inside `FoundationScreen`; standalone tab navigation | Holding layout, per-window company/branch/role isolation, deep-link/drawer variants — not exercised |
| J5 Home/Feed (`T-dfc4e0d7cfce`) | Posts slice expanded: feed list/detail reads, post compose (`publish_post`), comments list/publish/reply, reaction/follow state — all against `Rec`/`Mock` | Feed filters (`following`/`team`/`records`), stories, reports, mentions/topics rendering, live round trip, rendered states — absent/unproven |
| J6 Inbox | Notices slice expanded: notices list/detail/publish, notifications list (view/category/search/cursor) and read/archive state, against `Rec`/`Mock` | Messages, teams, people, summary reads, notifications-only restricted entry, live round trip — absent/unproven |
| J7 Work queues (13 intents) | None | Every Work queue surface and action — absent |
| J8 Calendar (4 intents) | Milestones only: `Calendar`/`CalendarView`/`CalendarViewAt` over `GET .../page?skipDay=1[&tag=]` (`list_milestones`), grouped by day/month in `calendar.rs` | Mine/team/coverage appointment reads and all calendar writes — absent; milestones are not J8 appointments |
| J9 Knowledge / handbook (11 intents) | None (`MenuForm` is agent supplementary menus, not handbook/knowledge) | Guides, handbook published/drafts/editors, help, roadmap — absent |
| J10 Projects-routines / tasks / operations / routines | None | All list/detail surfaces and task create — absent |
| J11 Insights / Executive | None | Executive list/reports/source records — absent |
| J12 Leave / Overtime / Posts / Staff tasks / Requests / Tasks / unmatched panel | Posts entry slice only, as in J5 (`T-ea1e4e748aa5`) | Leave (incl. `T-9ff1f7e065ae`), Overtime, Staff tasks, Requests, people_payroll tasks, `@record/[...path]` panel — absent |

Writes now exist at the client-port level (the old §7 statement "all writes are absent" is superseded): `publish_post`, `publish_comment`, `publish_comment_reply`, `set_post_reaction`, `set_post_follow`, `publish_notice`, `set_notification_state`, and `submit_menu` each post with an idempotency key and check a typed receipt; supplementary-menu reads (`list_published_menus`, `get_published_menu`) support the `MenuForm` submit flow. No write has a live round-trip witness (§7.6), and no APPS-reached mutation outside this list (Work actions, Calendar commands, messaging sends/reads, leave/overtime submits, drafts/handover) has a client here.

### 7.5 What the suite proves (and the allowed/denied meaning of that)

Proven against `Rec`/`Mock` fixtures copied from server shapes: request URLs, methods, and context-header replacement (`x-erpx-context-*`, branch only when present, department omitted when `None`, `accept: application/json`); envelope parsing and malformed-body fail-closed mapping to `Unavailable` with no partial rows (posts, post detail, notices, notice detail, comments, notifications, menus, milestones); code-aware not-found (`POST_NOT_FOUND`/`NOTICE_NOT_FOUND`/`MENU_PUBLISHED_NOT_FOUND` → `Ok(None)` panels, generic 404 → `Err(NotFound)`); write request shapes, receipt checks (mismatched/draft/malformed receipts rejected), local validation with zero transport calls (blank/overlong/over-bound inputs, empty slug/ids, bad audience, gated menu fields), and forbidden/unavailable mapping without success for every write; draft/intent lock matrices (uncertain outcomes hold the same idempotency key, definite outcomes release); cursor/pagination consistency, page joins/dedupes, search/filter helpers, and calendar grouping/date parsing (including ISO/string/float timestamps and invalid-date rejection).

Allowed/denied at this layer is client error mapping only: the client branches on no role. A fabricated 401/403 maps to `Unauthorized`/`Forbidden` (sign-in-required text, retryable only for `Unauthorized`/`Unavailable`), 400/422 stay `Invalid` (not retryable), transport failure and 5xx map to `Unavailable(message)`, and malformed 200 bodies map to `Unavailable`. No test signs in, sends a real `Context` from a real assignment, or exercises signed-out, other-holding, wrong-company/branch, or missing-permission authorization at the HTTP layer. Role evidence remains owed with the live round trip. The precise `it_admin`/collaboration-module claim in the 2026-12-16 text is not carried forward: it was not re-verified against identity-access in this refresh, and nothing in this crate's suite proves it either way.

### 7.6 What remains unproven

- **Live round-trip (all reads and writes).** Recording-transport proof only — no live database, gateway, composition, or session proof in this lane. `Rec` replays canned replies; it does not prove the live server emits those shapes or casing, that a published post/comment/notice/menu submission persists and re-reads identically (including idempotency-key replay and version conflicts server-side), that list rows join to detail reads for the same record, or that reads leave business state unchanged in PostgreSQL. Owed before any `-04` correctness claim: (1) live Holding-scoped posts flow — publish, feed list row, direct detail read, comment/reply, reaction/follow state receipts re-read from the server, absent/unreadable id returning code-aware 404; (2) live notices list → detail → publish and notifications list → state round trips; (3) live supplementary-menu published read → submit → receipt re-read; (4) live milestones page read; (5) allowed vs denied sessions (signed-out, other-holding, wrong company/branch, missing permission/module) failing closed with no partial data, for both the standalone transport (`select::stand` + `live_transport`) and the Shell transport (`live_apps_port` + `live_context`).
- **Rendered DOM / Blitz (both renderers, both wirings).** No test mounts `AppsHome`, `PostList`, `PostRecord`, `PostActions`, `PostComments`, `PostCompose`, `NoticeList`, `NoticeRecord`, `NoticeCompose`, `NotificationList`, `MenuForm`, `Calendar`, `CalendarView`, or `CalendarViewAt`, and no browser, WASM, or native run was made in this lane. `use_resource` reactivity (including the shared feed/notice revision restart effects in `AppsHome`), loading/empty/error/not-found/offline appearance, narrow/medium/wide widths, keyboard/focus (including the standalone lookup Enter path and Blitz canvas focus limits), reduced motion beyond CSS-string assertions, and the `/blitz/` + `/dom/` serving contract in `FALLBACK.md` are all unproven for this family. The Shell panel's stacked three-list layout has likewise never been rendered as evidence.
- **Server-shape risks carried from the prior review, re-spot-checked 2026-12-18.** (a) Audience vocabulary is still split and department-blind in list rows: `read_feed_page_inner` derives `"Branch"`/`"Holding"` from `branch_id` presence only (`modules/collaboration/server/src/adapters/social.rs`), while the detail card carries `audienceLabel` text (`social_home.rs`); the port maps both into `Post.audience`, so list and detail can disagree, and a department-scoped post with null `branch_id` lists as `Holding`. (b) Notice list rows still come from a sender-owned query capped at `LIMIT 50` with no cursor and no `body` column (`inbox_pg.rs`); the port sets list `Notice.body` empty by design, and histories longer than 50 truncate silently for this client. (c) The native-object feed envelope assumption is still implicit: with `x-erpx-api-transport: public` the server returns a bare array under `data` (`social_http.rs read_feed` public branch, re-read this refresh), which this port rejects fail-closed as `Unavailable` — safe, but the feed breaks if a gateway negotiates public transport for this client. (d) The prior G-a thread-route gap is **fixed and not carried forward**: `read_thread` now binds `only_id` into `read_feed_page_inner` instead of scanning the newest 100 rows (re-read this refresh). This crate's direct `GET /posts/{id}` detail read is unaffected either way.
- **Wiring-crate tests not run here.** `erpx-launcher` (`apps.rs` 2 tests) and `erpx-ui` (`apps_active` 2 tests) were inspected only; their pass/fail state in this tree is not evidence from this lane, and neither was re-run after the crate suite.

### 7.7 Recommendation: NO-GO for release/certification; expanded slice submitted for review only

**No-go.** The refresh proves substantially more client behavior than the 2026-12-16 text claimed — 130 fixture tests over reads and writes for Posts, comments, reactions/follows, Notices, Notifications, supplementary menus, and milestones, wired into a real standalone launcher path and a gated Shell panel — and it still does not meet GOAL.md P05 ("trace real user journeys to legacy intent, test allowed and denied roles and verify data round trips; a scaffold or screenshot alone cannot close the product"). Blockers to any go decision:

1. Journeys J1–J4, J7, J9, J10, J11 absent at the client level; J5, J6, J8, J12 only partially covered (§7.4). Per §3, any journey without allowed+denied evidence stays open — here that is every journey at the session/HTTP layer.
2. **Live round-trip unproven for every read and write** (§7.6): no database, gateway, session, or composition evidence; write receipts, idempotency, and persistence are fixture-proven only.
3. **Rendered DOM/Blitz unproven** (§7.6): no mounted screen in either renderer, at any width, in either wiring; Shell mounts only 3 of the 14 standalone screens.
4. **Role authorization unproven**: fabricated 401/403 mapping only (§7.5); no signed-in allowed role, signed-out, other-holding, or wrong-context case against a real session.
5. **Server-shape risks (a)–(c)** in §7.6 remain open (split/department-blind audience, 50-row notice truncation, implicit native-only feed envelope).

Retained TypeScript consumers (§4: `apps/launcher`, `products/apps/ui`, `platform/workplace`, owner TS) all remain in service; no retirement criterion in §4 is met by this slice. Next executable step: bind the live witnesses in §7.6 item (1)–(5) for the already-built Posts/Notices/Notifications/Menus/Milestones client through both transports, render the standalone and Shell surfaces in Blitz and DOM at narrow/medium/wide widths, then extend journey-by-journey (J1–J4 entry/shell first, per §3 `-02` order) before re-submitting. Submission ≠ certification (§3 `-05`; GOAL.md P08): unproven items above remain unproven.
