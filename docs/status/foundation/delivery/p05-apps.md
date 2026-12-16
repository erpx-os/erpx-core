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

Submission date: 2026-12-16. Checkout HEAD `81f63f2437` (`codex/erpx-dioxus-foundation`). Crate evidence from the swept pattern slice (`7d31565671` "apps sweep uses direct post detail route and code-aware 404", on `0aacdc18d4` "apps product UI pattern slice"): `products/apps/ui-dioxus/` (`src/port.rs`, `src/screens.rs`, `tests/screen_tests.rs`, crate `erpx-apps-product-ui`). This section is append-only evidence for the `-05` readiness pack defined in §3. Submitting records readiness only; it does not authorize release and is not certification (§3, GOAL.md P08 pattern: a separate approval decision per product). Anything labeled unproven below stayed open, not waived.

Crate suite (Foundation container, bind-mounted checkout; run 2026-12-16):

```bash
DOCKER_CONTEXT=colima-erpx-foundation docker ps
DOCKER_CONTEXT=colima-erpx-foundation ERPX_FOUNDATION_KEY=erpx-3595247530-arm64 docker-compose -f .devcontainer/foundation/compose.yaml exec -T workspace sh -c 'export PATH=/usr/local/cargo/bin:$PATH RUSTC_WRAPPER=""; cargo test --locked -p erpx-apps-product-ui'
```

Verbatim result:

```text
    Finished `test` profile [unoptimized] target(s) in 0.13s
     Running unittests src/lib.rs (target/debug/deps/erpx_apps_product_ui-c00ce0c6f597b095)

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

     Running tests/screen_tests.rs (target/debug/deps/screen_tests-dd727d2a90641949)

running 19 tests
test empty_pages_have_no_rows ... ok
test error_lines_and_retry_flags ... ok
test http_detail_denied_and_transport_are_errors ... ok
test http_get_notice_parse_detail ... ok
test http_get_notice_malformed_replies_are_unavailable ... ok
test http_get_post_malformed_replies_are_unavailable ... ok
test http_get_post_parse_detail ... ok
test http_list_notices_parse_array ... ok
test http_list_notices_malformed_replies_are_unavailable ... ok
test http_list_posts_malformed_replies_are_unavailable ... ok
test http_list_posts_parse_page ... ok
test http_list_posts_request_shape ... ok
test http_unauthorized_maps_to_error ... ok
test http_not_found_detail_is_none ... ok
test http_unavailable_on_transport_and_server_errors ... ok
test mock_failure_surfaces_error ... ok
test mock_notice_list_then_record_selection ... ok
test http_validation_errors_stay_local ... ok
   Doc-tests erpx_apps_product_ui
test mock_post_list_then_record_selection ... ok

test result: ok. 19 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s


running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```

What the suite is: 0 library unit tests; 19 integration tests over `HttpAppsPort` against a recording fake `Transport` (`Rec` in `tests/screen_tests.rs`) plus pure screen helpers (`post_rows`, `notice_rows`, `pick_post`, `pick_notice`, `find_post`, `find_notice`, `error_line`, `retryable`). No test renders a Dioxus screen, opens a browser, or touches a database. Renderer, width, keyboard/focus, reduced-motion, loading/empty/error/offline, Blitz-vs-DOM and Shell evidence (§3 `-03`/`-04`) is therefore unproven for this crate, not passed.

### 7.1 Journey-to-evidence (per §2 J1–J12)

Covered pattern slice (the only covered slice): Posts list/detail and Notices list/detail **reads** in `products/apps/ui-dioxus/src/port.rs` (`HttpAppsPort: list_posts`, `get_post`, `list_notices`, `get_notice`) with screens `PostList`/`PostRecord`/`NoticeList`/`NoticeRecord`/`AppsHome` in `src/screens.rs`. Post detail uses the **direct** `GET /api/v1/holdings/{slug}/posts/{id}` route (`read_post_detail`, `POST_NOT_FOUND` when absent/unreadable), not the lossy thread route (see §7.4 G-a). Notices use `GET .../inbox/notices` and `GET .../inbox/notices/{id}` (`read_notices`/`read_notice`, `NOTICE_NOT_FOUND`).

| Journey (§2) | Covered pattern slice | Absent remainder (unproven, still open) |
| --- | --- | --- |
| J1 sign-in / account continue | None in this crate | Sign-in handoff, `account/continue` return, SSO redirect — absent |
| J2 product entry / workspace choice / launch | None (`AppsHome` shows Posts/Notices count tiles only; no chooser, launch, or navigation) | Workspace picker, single-workspace open, `/applications` redirect, `/launch` semantics — absent |
| J3 work-role choice | None | Role choice and stale-choice rejection — absent |
| J4 holding shell | None (screens render a local head only) | Holding shell framing nested pages — absent |
| J5 Home/Feed (`T-dfc4e0d7cfce`) | Posts slice: feed list read + direct post detail read (below) | Rest of Home/Feed: feed filters (following/team/records), stories, comments, reactions, follows, reports, composer/writes — absent |
| J6 Inbox (`T-a9cbdf24eb55` etc.) | Notices slice only: notices list read + notice detail read (below) | Messages, teams, notifications, people, summary reads and all inbox writes/states — absent |
| J7 Work queues (13 intents) | None | Every Work queue surface and action — absent |
| J8 Calendar (4 intents) | None | Mine/team/coverage reads and calendar writes — absent |
| J9 Knowledge / handbook (11 intents) | None | Guides, handbook published/drafts/editors, help, roadmap — absent |
| J10 Projects-routines / tasks / operations / routines | None | All list/detail surfaces and task create — absent |
| J11 Insights / Executive | None | Executive list/reports/source records — absent |
| J12 Leave / Overtime / Posts / Staff tasks / Requests / Tasks / unmatched panel | Posts entry read slice only, as in J5 (intent `T-ea1e4e748aa5` posts entry) | Leave (incl. blank new-form intent `T-9ff1f7e065ae`), Overtime, Staff tasks, Requests, people_payroll tasks, `@record/[...path]` unmatched panel — absent; no writes |

All writes are absent for every journey. The port trait exposes four reads and no command method (`list_posts`, `get_post`, `list_notices`, `get_notice`); the recording transport's `post` returns an error by construction ("post is not used by reads"). Server writes reached from APPS in §3 `-04` (post/comment publish, reaction/follow/report/action, notice create/state, Work actions, Calendar commands, messaging sends, leave/overtime submits, drafts/handover) have no client, no test, and no witness here. §1.2/G5 product API exports (posts reaction/follow/task, handover, operations, stories) are likewise not bound by this crate.

Covered-slice case matrix (test names in `tests/screen_tests.rs`):

| Case | Posts | Notices |
| --- | --- | --- |
| Found / parse | `list_posts` → `GET /feed[?cursor=]` (`http_list_posts_request_shape`, `http_list_posts_parse_page`: `items[].audience` Holding, cursor/`hasMore` consistency); `get_post` → `GET /posts/{id}` (`http_get_post_parse_detail`: `author_name`, `audienceLabel` → `Post.audience`, id-mismatch rejected) | `list_notices` → `GET /inbox/notices` bare-array `data` (`http_list_notices_parse_array`); `get_notice` → `GET /inbox/notices/{id}` (`http_get_notice_parse_detail`, id-mismatch rejected) |
| Not found (code-aware) | 404 `POST_NOT_FOUND` → `Ok(None)` → "Post not found" panel; generic 404 `NOT_FOUND` → `Err(NotFound)`, not empty (`http_not_found_detail_is_none`); server detail raises `POST_NOT_FOUND` when post absent/unreadable (`social_home.rs read_post_detail`, `social_http.rs read_post_detail`) | 404 `NOTICE_NOT_FOUND` → `Ok(None)` → "Notice not found" panel; generic 404 → `Err(NotFound)` incl. list 404 (`http_not_found_detail_is_none`); server maps null notice reply to 404 `NOTICE_NOT_FOUND` (`inbox_http.rs read`) |
| Malformed → fail-closed `Unavailable` | Missing `items`, non-array items, missing `authorName`/`commentCount`, bad/empty cursor, `hasMore`≠cursor presence, bare-array `data`, wrong detail wrapper, missing `audienceLabel`, camelCase `authorName` in detail, wrong id (`http_list_posts_malformed_replies_are_unavailable`, `http_get_post_malformed_replies_are_unavailable`) | Non-array `data`, missing `title`/`delivered_count` in list; missing `body`/`title`, wrong id in detail (`http_list_notices_malformed_replies_are_unavailable`, `http_get_notice_malformed_replies_are_unavailable`) |
| Denied (401/403) | 401 `UNAUTHENTICATED` → `Unauthorized` (`http_unauthorized_maps_to_error`); 403 `COLLABORATION_SCOPE_REQUIRED` on detail → `Unauthorized` (`http_detail_denied_and_transport_are_errors`); screens show sign-in-required `fail_block`, retryable (`error_line`/`retryable`, `error_lines_and_retry_flags`) | 403 `MEMBERSHIP_REQUIRED` on detail → `Unauthorized` (`http_unauthorized_maps_to_error`) |
| Transport / server 5xx | Refused connection and 503 `FEED_READ_UNAVAILABLE` → `Unavailable(message)` (`http_detail_denied_and_transport_are_errors`, `http_unavailable_on_transport_and_server_errors`); mock failure surfaces verbatim (`mock_failure_surfaces_error`) | Refused connection → `Unavailable`; 503 `COLLABORATION_UNAVAILABLE` on detail → `Unavailable` (same two tests) |
| Local validation (no request) | Empty slug / empty post id → `Invalid`, zero transport calls (`http_validation_errors_stay_local`) | Empty notice id → `Invalid`, zero transport calls (same test) |
| Selection helpers | `mock_post_list_then_record_selection`, `empty_pages_have_no_rows` (`Pick::Show`/`Pick::Missing`, `find_post`) | `mock_notice_list_then_record_selection`, `empty_pages_have_no_rows` (same helpers for notices) |

Request-shape proof (found case): URL is `{base}/api/v1/holdings/{escaped-slug}/feed?cursor={escaped}`; stale caller context headers are stripped and replaced from `Context` (`x-erpx-context-company/-assignment/-revision/-assignment-version`, branch only when present, department omitted when `None`), `accept: application/json` added (`http_list_posts_request_shape`).

### 7.2 Allowed / denied summary

Client behavior (from the tests above; the client branches on no role — authorization is server-side): allowed = valid `Context` headers + HTTP 200 with the exact native envelope parses into rows/detail; denied = 401/403 map to `AppsError::Unauthorized` (sign-in-required panel, retry offered), 400/422 stay `Invalid` (not retryable), transport failure and 5xx map to `Unavailable(message)` (retryable for `Unauthorized`/`Unavailable` only), malformed 200 bodies map to `Unavailable` with no partial rows (list decode collects `Result` before returning; detail id-mismatch fails), generic 404 maps to `Err(NotFound)` ("That record was not found."), and only code-aware 404s (`POST_NOT_FOUND`, `NOTICE_NOT_FOUND` via `get_opt`) map to `Ok(None)` ("Post/Notice not found … may belong to another workspace"). Read-only proof: the four port methods issue GETs only; local validation fails before any transport call.

Collaboration-section roles (`it_admin` claim, verified precisely): the earlier-wave shorthand "`it_admin` carries the collaboration module as the only business role" is **true only in one minting path and false as a universal role claim**. Verified in code: (1) Beta-join minting `SQL_IT_ASSIGNMENT_INSERT` (`modules/identity-access/server/src/adapters/account_join_postgres.rs`; generated twin `identity_write_generated.rs w_ca99a9314958`) inserts `it_admin` assignments with `modules_json = ["collaboration"]` (sole module, `holding` scope), while the generic join insert writes `modules_json = "[]"` — so on that path `it_admin` is the only role minted carrying `collaboration`. (2) The generic IAM grant path derives modules from the role's `module.*` permissions (`insert_iam_grant` in `iam_grants.rs`: `holding_owner` gets every catalog `module.*` module; any other role gets the modules named by its `module.*` permissions), so `holding_owner` — and any custom role holding `module.collaboration.read` — also carries `collaboration` there. (3) Built-in `it_admin` **role permissions** in identity test seeds are IAM/people only (`iam.read`, `iam.manage`/`iam.access.apply`, `iam.roles.manage`, `people.relationships.*` in `people_grants_postgres.rs`/`people_access_postgres.rs` setups, with fixture assignments at `modules_json = "[]"`) — no `module.collaboration.read` and no `records.read` permission is seeded for `it_admin`. Server social reads authorize as permission `records.read` + module `collaboration` (`WorkAuthorizationRequest` in `platform/composition/src/collaboration.rs` feed/comments paths) plus current selected-actor revalidation, so module carriage alone does not prove an `it_admin` session can read feed/notices live. Allowed/denied **role** evidence at the HTTP layer (signed-in allowed role, signed-out, other-holding, wrong-company/branch) is absent from this crate's suite: tests fabricate 401/403 replies and never exercise a real session, assignment, or scope check. That proof is owed with the live round trip (§7.3).

### 7.3 Round-trip statement

Recording-transport proof only — no live database proof. `Rec` records method/URL/headers and replays a canned `(status, body)` or transport error; it proves request shape, header replacement, envelope parsing, cursor/pagination consistency, and error-code mapping against fixtures copied from the server shapes. It does not prove the live server emits those shapes, that `GET /feed` → `GET /posts/{id}` agree on the same post, that `GET /inbox/notices` rows join to `GET /inbox/notices/{id}` details, or that reads leave business state unchanged against PostgreSQL. Owed before any `-04` correctness claim: (1) live Holding-scoped read of a seeded post: feed list row then direct detail read returning the same id/body/counts, unreadable/absent id returning 404 `POST_NOT_FOUND` (not an empty 200); (2) live notices list → detail for a sender-owned notice, other-sender/absent id returning 404 `NOTICE_NOT_FOUND`; (3) allowed vs denied sessions (signed-out, other-holding, missing collaboration module/`records.read`) failing closed with no partial data; (4) native-transport feed envelope confirmed end-to-end through composition (see §7.4 G-e); (5) rendered screens (Blitz and DOM) showing loading/empty/error/not-found states at narrow/medium/wide widths with keyboard focus. No write round trip exists to witness (§7.1).

### 7.4 Server gaps and code issues found (reported, not fixed here)

- **G-a Thread route lossy for other consumers.** `GET /feed/{post_id}` (`read_thread_http` → `read_thread` in `modules/collaboration/server/src/adapters/social.rs`) loads the newest 100 feed rows (`read_feed(..., 100)`) and filters in memory; a readable post older than the newest 100 returns an empty thread instead of the post. This crate correctly bypasses it via direct `GET /posts/{id}`, but any other consumer of `/feed/{id}` inherits the loss. Server fix owed (direct by-id read); client workaround must not be cited as the route being correct.
- **G-b `Post.audience` has no common server field.** List rows carry `FeedPost.audience: "Holding" | "Branch"` (derived, `social.rs read_feed_page`); the detail card carries no `audience` field and instead adds `audienceLabel` (a human label such as `Everyone in the company`, `Branch · X`, `Department · X`, `Team · X`, from `social_home.rs audience()`/`project_card`). The port maps both into the single `Post.audience` string (`post_list_of` reads `audience`; `post_detail_of` reads `audienceLabel`) and screens render it verbatim (`post_row` sub joins `kind · audience`; `post_detail` Audience field), so the same post shows `Holding` in the list and `Everyone in the company` in detail. No normalization exists; list and detail vocabularies must be reconciled server-side (one field, one vocabulary) before either is presented as the audience fact.
- **G-c `FeedPost` audience derivation ignores `department_id`.** `read_feed_page` sets `audience = if branch_id.is_some() { "Branch" } else { "Holding" }` from the `branch_id` column only; the feed query selects no `department_id` for the projection (department visibility is enforced in the WHERE clause via the actor's department). A department-scoped post with null `branch_id` is therefore labeled `Holding` in every list consumer. The detail label (G-b) does distinguish department; the list derivation does not.
- **G-d Notice list rows omit `body` by design.** Server `notices()` (`modules/collaboration/server/src/adapters/inbox_pg.rs`) selects `id,title,recipient_count,created_at,delivered_count` only (sender-owned, `LIMIT 50`, no cursor); the port sets `Notice.body = String::new()` for list rows (`notice_list_of`) and only `get_notice` carries `body` (`notice_detail_of`). List screens must never render the empty list-body as an empty notice body; current list rows show title/accepted/delivered only, which is correct. Related truncation risk: the 50-row server cap with no pagination cursor silently truncates longer notice history for this client (`NoticePage` has no cursor).
- **G-e Public-transport bare-array feed variant rejected fail-closed.** Native feed replies are `SocialFeedData { data: { items, nextCursor, hasMore } }`; with header `x-erpx-api-transport: public` the same handler returns `{ data: [ ...items ], hasMore, nextCursor }` (bare array under `data`, `social_http.rs read_feed` public branch; pinned by server test `public_feed_preserves_the_existing_list_and_created_response`). This port never sends the public header and requires the native object envelope, so a public-variant reply fails closed as `Unavailable("missing post items")` (covered by the bare-array case in `http_list_posts_malformed_replies_are_unavailable`) — no wrong data is shown, but the feed is unavailable if a gateway ever negotiates public transport for this client. The native-only assumption is currently implicit; it needs an explicit transport contract or a bare-array decoder before any public-transport deployment.
- **G-f (additional) No render or live-shape evidence.** The suite never mounts `AppsHome`/`PostList`/`PostRecord`/`NoticeList`/`NoticeRecord`; `use_resource` reactivity (including reading the `picked` signal inside the record resource in `PostList`/`NoticeList`), Blitz/DOM rendering, and live server field casing (e.g. detail `author_name`/`created_at` from the `to_jsonb(p)` card vs the port's snake_case reads) are unproven. Fixture/scripted replies pass; a live-shape mismatch would fail closed as `Unavailable`, which is safe but would still mean the slice does not work live. Live proof owed per §7.3.

### 7.5 Recommendation: NO-GO for release/certification; pattern slice submitted for review only

**No-go.** This submission proves one read-only pattern slice (Posts + Notices list/detail against recording transport) and nothing else GOAL.md P05 requires per family ("trace real user journeys to legacy intent, test allowed and denied roles and verify data round trips; a scaffold or screenshot alone cannot close a product"). Blockers to any go decision:

1. Journeys J1–J4 and J7–J11 absent; J5/J6/J12 remainder absent (§7.1 table). Per §3, any journey without allowed+denied evidence stays open — here that is every journey at the HTTP/session layer.
2. **All writes absent** — no client method, test, idempotency, or round-trip witness for any APPS-reached mutation.
3. **Live round trip unproven** (§7.3): no database, session, composition, or browser evidence; role allowed/denied unproven (§7.2, incl. the bounded `it_admin` finding).
4. **Renderer/Shell matrix unproven**: no mounted-screen, Blitz/DOM, width, keyboard, reduced-motion, or Shell/deep-link (`-03`) evidence in this suite.
5. **Server gaps G-a–G-e** (§7.4): lossy thread route for other consumers, split audience vocabulary, department-blind list audience, notice list truncation/body design constraint, and the implicit native-only feed transport assumption.

Retained TypeScript consumers (§4: `apps/launcher`, `products/apps/ui`, `platform/workplace`, owner TS) all remain in service; no retirement criterion in §4 is met by this slice, and the Dioxus sample inbox remains labeled samples, not evidence. Next executable step: bind the live read witnesses in §7.3 items (1)–(4) for the Posts+Notices slice, fix or explicitly contract G-b/G-c/G-e server-side, then extend journey-by-journey (J1–J4 entry/shell first, per §3 `-02` order) with allowed/denied HTTP evidence before re-submitting. Submission ≠ certification (§3 `-05`; GOAL.md P08): unproven items above remain unproven.
