# P05-PROJECTS scope

Scope definition for `P05-PROJECTS-01` on `codex/erpx-dioxus-foundation` (queue baseline `d1f9fee6ee`, checkout HEAD `032d25f17f` at discovery). The [queue](../queue.json) tracks `P05-PROJECTS-01` through `-05` as `planned`. This document defines scope only; it cites no Dioxus code, because none exists for Projects yet. Every journey below traces to a legacy intent row with `owner=projects` in [sales.csv](../intents/sales.csv) (21 rows; there is no dedicated `projects.csv`) and to a Next.js file read in this checkout.

GOAL.md delivery sequence, P05 row: run all registered product families in parallel where independent; for each family complete its five tasks in order from scope through standalone use, Shell integration, correctness and release review; trace real user journeys to legacy intent, test allowed and denied roles and verify data round trips; a scaffold or screenshot alone cannot close a product.

## 1. Family-to-owner mapping

| Layer | Path | Role |
| --- | --- | --- |
| App | `apps/projects/` (`@erpx/app-projects`) | Next.js app shell. 17 `page.tsx`, 2 `route.ts`, 2 `layout.tsx` under `apps/projects/src/app/`: `page.tsx`, `layout.tsx`, `login/page.tsx`, `product-entry/page.tsx`, `choose-work-role/page.tsx`, `launch/route.ts`, `account/continue/route.ts`, `holdings/[holdingSlug]/layout.tsx`, plus holding routes under `holdings/[holdingSlug]/projects-routines/...` and the `@record/projects-routines/...` parallel slot. Holding pages are thin re-exports, e.g. `projects-routines/projects/page.tsx` re-exports `@erpx/projects-ui/routes/holdings/[holdingSlug]/projects-routines/projects/page`. |
| Owner UI (routes + components) | `modules/projects/ui/` (`@erpx/projects-ui`) | Canonical Projects routes: `modules/projects/ui/src/routes/holdings/[holdingSlug]/projects-routines/...` (13 `page.tsx`), mirrored `@record/...` drawer routes, `src/components/` (project structure console, milestones, actuals, editor/record/structure command hooks, purchase context, worker startup, task source backdrop), `src/lib/` (`project-command.ts`, `project-editor-command.ts`, `project-record-command.ts`, `project-structure-command.ts`, `purchase-controls.ts`, `worker-display.ts`, `worker-startup-command.ts`), `src/adapters/server/` (`next-native-project-handoffs.ts`, `next-native-project-wbs.ts`), `src/public/` native reads (`native-project-wbs*.ts`, `native-project-structure.ts`, `native-project-handoffs.ts`, `native-project-attachment*.ts`). No `route.ts` handler exists under `modules/projects/ui/src/routes/` at discovery. |
| Owner server (TS + Rust) | `modules/projects/server/` (`@erpx/projects-server`, crate `erpx-projects-server`) | `src/domain/`, `src/application/`, `src/adapters/`, `src/public/` (70 TS files, 103 Rust files). Rust application modules name the command surface: `project_commands.rs`, `project_save.rs`, `project_structure.rs`, `project_wbs.rs`, `project_actuals.rs`, `project_handoffs.rs`, `project_handoff_work.rs`, `project_members.rs`, `project_graph.rs`, `project_attachment.rs`, `project_read.rs`; public HTTP twins (`project_*_http.rs`). Rust tests are wired in `modules/projects/server/Cargo.toml` (`tests/unit/projects/rust-project-*.test.rs`, `tests/integration/projects/rust-*-postgres.test.rs`). |
| Presenters (shared workplace) | `platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/projects/` | Only 2 `screen.tsx` files: `screen.tsx` (projects list) and `[id]/screen.tsx` (project detail). The list presenter calls `staffPresentationQueries` from `@erpx/work-projection-server`, gates worker preparation on `people.manage` + `organization.manage`, and gates the editor on `projectPurchased(purchases, "projects.wbs", "newWork")`. WBS, settings/workers and new-task routes bypass presenters and call owner/public reads directly (see §2). |
| Composition (Rust gateway) | `platform/composition/src/projects.rs` (`pub mod projects;` in `platform/composition/src/lib.rs`), plus `project_read.rs`, `project_members.rs`, `project_catchall_tasks.rs`, `staff_task_record_project_policy.rs` | Native Projects read assembly: selected visible project, WBS, cost allocations and work logs (`erpx-projects-server` `native_lane_27`), project attachment bind/read/intake through the Files owner ports, holding work-context authorization. Dioxus clients must target this composition, not the TS presenters. |
| Product assembly | `products/apps/ui/` (adjacent, not Projects-owned) | There is no `products/projects/`. `products/` holds `account`, `admin`, `apps`, `booking`, `forms`, `learn`, `legal-portal`, `people`, `portal`, `recruit`, `service`, `supply` only. The launcher host `apps/launcher/` (`@erpx/app-apps`) serves the sibling segment `projects-routines/{routines,operations,tasks}` from `@erpx/product-apps-ui` (16 `page.tsx`); only the two task-record backdrops import `@erpx/projects-ui`. That segment is recorded as a boundary in §2, not silently absorbed into PROJECTS. |
| Contracts | `docs/contracts/next/catalogue.md` §Projects (6 capabilities), `docs/contracts/next/product-registry.generated.json` (`id: "projects"`, landing `projects-routines/projects`) | There is no `docs/contracts/next/projects.md` behaviour contract (the `project` grep matches only the unrelated `rust-payroll-projection.md`). There is also no top-level `contracts/next/` directory: `contracts/` holds only `modules/` and `plugins/`. Behaviour must be scoped from the catalogue capability table, the intent map and the owner code; recorded as a gap, not guessed (§2). |

Adjacent owners Projects reads/writes through: Work Projection (staff presentation, task editor; `modules/work-projection/`), People Payroll (project worker startup; `modules/people-payroll/`), Finance (posted expense journals for actual costs, via catalogue Time & costs), Files (project attachments), Records (record loaders for project actuals/milestones/structure), Commercial (project purchases/capability purposes). Projects must not reimplement tasks, journals or files; it consumes those owners in its own transaction.

Tests that encode current behaviour: `tests/unit/projects/` (including `rust-project-*.test.rs` wired above) and `tests/integration/projects/` (`project-structure.test.ts`, `project-actuals.test.ts`, Rust PostgreSQL suites), cited as oracles in §3/-04, not as Dioxus proof.

## 2. User-journey inventory

Counts from `docs/status/foundation/intents/sales.csv` filtered to `owner=projects`: 21 rows — 8 entry/shell intents (sign-in, app root, product entry, launch, work-role picker, account continue, root layout, holding layout), 2 list intents (workspace home, projects list), 5 record intents (detail full page + record pane, requested-section full page + record pane, WBS detail), 1 blank-form intent (new task), 5 settings intents (project settings, workers settings + pane, workers detail + pane). Record rows repeat one record across presentation variants — full page, drawer over current page (`@record`), and requested `[recordSection]` — so the 15 principal journeys below group those variants. The trace projection [`trace/cases.csv`](../trace/cases.csv) carries the same 21 case IDs for `legacy_app=projects` (all `verification_status=not_verified`, `permission_status=pending_owner_review`, `rust_crates_proposed=erpx-projects-server`), plus 4 duplicate `lane_projects` rows (`T-a1b6fdab2f44`, `T-22ca3dc21e2f`, `T-0fc64827ac6c`, `T-bc1b0723fc5c`) pointing at the same two workers-settings pages with `unassigned_pending_review`; those duplicates are a gap to reconcile, not extra journeys.

Permission is almost uniform: `signed-in member of the target holding authorised for projects` for business journeys, `signed-in member ... authorised to administer project (workers) settings` for J13–J14, and the entry/shell permissions for J01–J08. Finer gates visible in code (presenter `people.manage`/`organization.manage`, purchase purpose `projects.wbs`/`newWork`, task-creation `canCreate`) are recorded per journey because the CSV does not name them.

| # | Journey | Legacy intent source ([sales.csv](../intents/sales.csv), `owner=projects`) | Current Next.js implementation |
| --- | --- | --- | --- |
| J01 | Sign-in form; anonymous visitor authenticates to this app host; directory lookup failure still shows the local form | `T-76f2ab5615b4` | `apps/projects/src/app/login/page.tsx` |
| J02 | App root workspace entry; signed-in member routed onward to their holding workspace | `T-3c24f4a234a2` | `apps/projects/src/app/page.tsx` |
| J03 | Product-entry workspace entry; same routing as J02 from the product-entry host path | `T-43c678bf3eba` | `apps/projects/src/app/product-entry/page.tsx` |
| J04 | Launch handler (GET/POST); signed-in browser routed to workspace or work-role recovery; failures keep original error status and grant no redirect | `T-1d2960ab2f49` | `apps/projects/src/app/launch/route.ts` |
| J05 | Work-role picker; signed-in user with an available role chooses role and product surface | `T-dcebcf3c18e0` | `apps/projects/src/app/choose-work-role/page.tsx` |
| J06 | Account continue; valid signed-in continuation reaches the chosen account workspace once; signed-out/expired/cross-holding rejected without changing account context | `T-dce8f404bbcf` | `apps/projects/src/app/account/continue/route.ts` |
| J07 | Root layout shell; shared chrome for every page, no holding business data rendered by the shell itself | `T-f2f0922c5e01` | `apps/projects/src/app/layout.tsx` |
| J08 | Holding layout shell; frames holding pages for the target holding only | `T-bd3075facabc` | `apps/projects/src/app/holdings/[holdingSlug]/layout.tsx` |
| J09 | Projects workspace home (destination index for `path="projects-routines"`) | `T-3729b46c5679` (trace resolves this case to the home route) | `apps/projects/src/app/holdings/[holdingSlug]/projects-routines/page.tsx` → `modules/projects/ui/src/routes/holdings/[holdingSlug]/projects-routines/page.tsx` (`DestinationIndex` from `@erpx/platform-workplace/components/destination-index`) |
| J10 | Projects list; holding-scoped list with search filter; empty view shows no-match notice; editor shown only with `projects.wbs` purchase for `newWork`; worker-preparation prompt only for holding-scope work context with `people.manage` + `organization.manage` | `T-edb565b6bb90` | `modules/projects/ui/src/routes/holdings/[holdingSlug]/projects-routines/projects/page.tsx` → presenter `platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/projects/screen.tsx` |
| J11 | Project detail; single holding item full page and record-pane (`@record`) variants | `T-d4e11c0be3b9`, `T-b29cb67da566` | `modules/projects/ui/src/routes/holdings/[holdingSlug]/projects-routines/projects/[id]/page.tsx` + `@record/projects-routines/projects/[id]/page.tsx` → presenter `platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/projects/[id]/screen.tsx` |
| J12 | Project record at a requested section; full page and record-pane variants | `T-d0a936fac21d`, `T-7afde777d682` | `.../projects/[id]/[recordSection]/page.tsx` + `@record/.../[recordSection]/page.tsx` (same [id] presenter) |
| J13 | Project work breakdown (WBS) detail; milestones with state, due date and `depends_on` titles from the native WBS read | `T-3154e1744c90` | `modules/projects/ui/src/routes/holdings/[holdingSlug]/projects-routines/projects/[id]/wbs/page.tsx` (calls `requireWorkContext` + `ownedProjectWbs` from `@erpx/projects-ui/public/native-project-wbs-owned`; shows "Project WBS unavailable" when the read returns nothing) |
| J14 | Blank new-task form scoped to the target project; viewing creates nothing; non-member cannot open the form | `T-6f36515a9fd0` | `modules/projects/ui/src/routes/holdings/[holdingSlug]/projects-routines/projects/[id]/tasks/new/page.tsx` (calls `projectTaskCreationWorkspace` from `@erpx/projects-server/public/task-creation`; task editor is the Work Projection `TaskEditor` with `fixedProjectId`) |
| J15 | Project settings; settings administrator only, ordinary/signed-out/other-holding actors see no settings values | `T-155e90c70cc7` | `modules/projects/ui/src/routes/holdings/[holdingSlug]/projects-routines/projects/settings/page.tsx` — currently re-exports the workers settings page verbatim ("The breadcrumb parent opens its existing authorized owner workflow"); there is no distinct project-settings screen (see Gaps) |
| J16 | Project workers settings; list configuration full page and record-pane variants | `T-484f96de5b2e`, `T-e881f53c9801` | `.../projects/settings/workers/page.tsx` + `@record/.../settings/workers/page.tsx` (`ProjectWorkerStartup` over `projectWorkerStartupWorkspace` from `@erpx/people-payroll-server/public/project-worker-startup`, gated by `requireWorkContext`) |
| J17 | Project workers settings detail; single named record full page and record-pane variants | `T-b2b4a7c0f55e`, `T-0d5699249676` | `.../projects/settings/workers/[personId]/page.tsx` + `@record/.../settings/workers/[personId]/page.tsx` (same worker-startup workspace) |

No journey above is invented: each cites an intent `case_id` read from [sales.csv](../intents/sales.csv) and a route/presenter file present in this checkout. The remaining trace rows for the same pages (`lane_projects` duplicates) and the `[recordSection]`/`@record` variants of J11–J17 are presentation duplicates, not additional journeys.

### Boundary: launcher `projects-routines/{routines,operations,tasks}`

Sixteen further rows mention "projects routines" in [account.csv](../intents/account.csv) with `owner=apps`; the trace resolves all 16 to `legacy_app=launcher` under `apps/launcher/src/app/holdings/[holdingSlug]/projects-routines/{routines,operations,tasks}` served by `products/apps/ui` (e.g. `T-3613eff9766c` tasks list, `T-f0a4218a8392` blank new-task form, `T-095c72b69cc6` routines entry). These are recorded here as an adjacent boundary surface: they share the `projects-routines` URL prefix and read project work, but their intent owner is `apps` and their assembly is the Apps product (P05-APPS), so PROJECTS `-02` to `-05` must not claim them. Whether the underlying routines/operations data is Projects-owned is not stated in either CSV; `-02` entry must record the lead's boundary decision instead of guessing.

### Gaps and conflicts in intent sources

- **No dedicated intent CSV and no behaviour contract.** PROJECTS intents live inside `sales.csv` under `owner=projects`; there is no `projects.csv` and no `docs/contracts/next/projects.md`. The brief's "no `contracts/next/`" resolves as: top-level `contracts/` holds only `modules/` + `plugins/`, while `docs/contracts/next/` exists but has no Projects page. Behaviour for writes must be scoped from `docs/contracts/next/catalogue.md` §Projects and owner code (below), not from intents.
- **No write/command intents.** All 21 rows are GET page/entry intents. Create/save/structure/WBS/actuals/handoff/member/attachment commands have no intent rows; their allow/deny must be derived in `-02` from the catalogue capabilities (Dependencies, Projects & WBS, Handoffs, Time & costs, Attachments, Project graph) and the Rust application modules listed in §1, and `-04` must record that derivation rather than claiming intent coverage for writes. J14 asserts only that viewing a blank form creates nothing.
- **Settings route collapse.** J15 (`settings/page.tsx`) re-exports the workers page, so project settings and workers settings are currently one screen. `-02` must decide whether Dioxus keeps one screen or splits them; do not claim two distinct settings surfaces exist today.
- **Duplicate trace rows.** Four `lane_projects` trace rows duplicate the two workers-settings pages (`unassigned_pending_review`) alongside the owned rows. Reconcile in `-02` entry; do not double-count journeys.
- **Uniform permission.** Business rows share one permission string; code-level gates (purchase purposes, `people.manage`/`organization.manage`, task-creation `canCreate`, `requireWorkContext` scope kinds) are finer. The intent permission alone is insufficient for denied-role coverage in `-04`.
- **API mount.** No Projects `route.ts` handler exists under `apps/projects/src/app/` beyond `launch` and `account/continue`, and none under `modules/projects/ui/src/routes/`. Reads/writes flow through workplace presenters, `@erpx/projects-server/public/*` reads and the native `/api/v1/holdings/{holdingSlug}/projects/...` endpoints composed in `platform/composition/src/projects.rs` (e.g. `.../projects/{projectId}/wbs`, `.../structure`, `.../handoffs`, `.../project-attachments/...`). Verify the live mount before `-02` (see §5).

## 3. Dioxus scope for `-02` to `-05`

Shared constraints for all four tasks: one Dioxus business UI for standalone and Shell; company, branch and role independent per window; preserve user outcomes, permissions, links and data; long forms use a right drawer in the legacy UI and must keep deep links (`/holdings/[holdingSlug]/projects-routines/projects/...`, `@record` drawer and `[recordSection]` forms) working in Dioxus navigation. Data round trip for every mutation journey means: Dioxus command → existing Rust Projects owner (`erpx-projects-server`, composed in `platform/composition/src/projects.rs`) or its successor port → PostgreSQL → re-read shows the change, with idempotency/`expectedVersion` replay safety where the owner commands require it. A screenshot or in-memory fixture cannot close any task (GOAL.md P05 row).

### `-02` Standalone use

- Surfaces: J01–J10 entry/shell/home/list as standalone Dioxus screens (web + macOS, Blitz primary, DOM fallback), plus J11/J13 detail + WBS and J14 blank new-task form, J16/J17 workers settings for at least one project in full-page and drawer presentations. J12 requested-section and J15 settings follow the §2 collapse decision. The launcher routines/operations/tasks segment (§2 boundary) is out of `-02` unless the lead records it in scope.
- Data round trips: sign-in → return destination (J01/J02); role choice → holding workspace (J03–J06); projects list → project detail → WBS re-read (J10/J11/J13); blank new-task form submit → task appears under the same project (J14); worker-startup selection → placement preview → worker settings re-read (J16/J17). Each round trip must work against the real Holding upstream on an isolated dev port, never the active gateway.
- Allowed/denied: authorized holding Project member allowed (sees only that holding); signed-out redirected to sign-in with sanitized return; wrong-holding, non-project-member (J14) and ordinary-non-admin (J15–J17) denied with no Projects data leaked; missing project/section shows not-found/error and writes nothing; list load failure shows error and writes nothing.

### `-03` Open in ERPX (Shell integration)

- Surfaces: J07/J08 shells replaced by the shared Shell host; J09 Projects home as a role-allowed start page (Tiles + Inbox deep link); J11/J12 drawer resolution inside Shell windows; J10 list opened from Shell with preserved search/context query.
- Data round trips: Shell launch with selected company/branch/role context → Projects home → open project/WBS in a detached window → mutate (e.g. create the J14 task or advance a WBS milestone through the owner command) → close and reopen from Shell Inbox shows persisted state; window context switches do not leak company/branch/role or project scope across windows.
- Allowed/denied: only role-allowed start pages offered; a role without Projects entitlement gets no Projects tile/link and a direct deep link denies without data; revoked/expired grant denies even with a stale Shell cache (trust freshness per P03-CAT).

### `-04` Verify correctness

- Surfaces: complete J11/J12/J13 record matrix (full page, `@record` drawer, every `[recordSection]`), J15/J16/J17 settings variants, the six catalogue capabilities as command round trips (milestone dependencies with cycle rejection; hierarchical WBS packages with close-child-before-parent; handoff prepare/accept/reopen with immutable evidence; reviewed time + posted Finance cost allocation with no duplicate source assignment; attachment stage/bind with outsider-read denial; project graph derivation with atomic cycle rollback), keyboard/screen-reader/reduced-motion/empty/error/offline states at narrow/medium/wide widths (GOAL.md P05 evidence rule).
- Data round trips: for each capability, create/update via Dioxus, verify by independent re-read (SQL or legacy Next read of the same holding), verify denial leaves no partial write, verify replay of the same command creates no duplicate. Money/time actuals round-trip exactly (catalogue oracle: approved minutes 125 and Finance cost 7501 minor THB in `tests/integration/projects/project-structure.test.ts` / `project-actuals.test.ts` semantics; Dioxus must assert minor-unit equality, never reformatted display values).
- Allowed/denied: matrix per journey — authorized member/admin allowed; signed-out, wrong-holding, non-project-member, ordinary-non-admin, unpurchased-purpose (`projects.wbs`/`newWork`) and missing `people.manage`/`organization.manage` (worker preparation) denied; denied cases assert both the refusal and the absence of data/write side effects. Write allow/deny derived from catalogue + owner code must be recorded as derived, since intents cover reads only.

### `-05` Submit for release review

- Surfaces: per-product readiness matrix row for Projects (install, N/N−1 upgrade, restore/data comparison), release notes, known issues, support instructions. No new screens; `-05` packages `-02`–`-04` evidence.
- Data round trips: rerun the `-04` round-trip suite on the release candidate binary against a restored backup; compare row counts for projects, WBS packages, milestones, handoffs and actuals before/after upgrade.
- Allowed/denied: reviewer reruns one allowed and one denied case per family from §2 on the candidate; any gap keeps the task open. `-05` records readiness and approval status separately and never infers release authorization (GOAL.md P08 rule applied early).

## 4. Retained TypeScript consumers and retirement criteria

Retained TS that must keep working until Dioxus proves replacement, per GOAL.md ("Retire a legacy route only after proving its replacement"):

- `apps/projects/` (17 pages) and `modules/projects/ui/src/routes/` (13 pages) — the entire legacy Projects UI. Retire per journey, never wholesale.
- `platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/projects/` (2 screens) — server-rendered list/detail calling Work Projection presentation queries and `@erpx/projects-ui` purchase/member helpers.
- `modules/projects/server/src/**/*.ts` (70 files) — TS server modules beside the Rust owner (domain/application/public facts, `native-project-commands.ts`, task-creation, purchases). Deleting them before Dioxus parity would break presenters and cross-owner readers below.
- Cross-owner consumers importing `@erpx/projects-server` / `@erpx/projects-ui` (must keep working through `-05`): Work Projection (`modules/work-projection/server/src/adapters/presentation-context-queries.ts`, `staff-api.ts`, `work-items.ts` and siblings; `modules/work-projection/ui/src/components/staff-work-controls.tsx`); Operations (`staff-tasks.ts`, `staff-task-read.ts`, `handover-policy.ts`, `record-purchases.ts` and siblings); Collaboration (`social-home.ts`, `staff-notifications.ts`, `work-package-obligations.ts` and siblings); People Payroll (`project-package-obligations.ts`, `performance-purchases.ts`, `people-evaluation.ts`); Finance (`project-package-obligations.ts`); Commercial (`owner-package-obligations.ts`); Files (`attachments/policy.ts`, `attachments/service.ts`); Identity Access (`product-workspace.ts` application + adapter); Records loaders (`modules--project-actuals.tsx`, `modules--project-milestones.tsx`, `modules--project-structure-console.tsx`, `source-record-presentation.ts`); Workflow (`flow-work.ts`); platform runtime executive evidence/metrics; workplace layout and staff-tasks presenters; the two `products/apps/ui` task backdrops. Full importer list is reproducible by the §6 grep.

Retirement criteria (all required per journey before its Next route/presenter may be deleted):

1. Dioxus replacement passes the §3 round trip for that journey on the same holding data, including allowed, denied (signed-out/wrong-holding/non-member/non-admin/unpurchased) and not-found/error cases.
2. Deep links preserved: legacy `/holdings/[holdingSlug]/projects-routines/projects/...` URLs (including `@record` drawer and `[recordSection]` forms) resolve in Dioxus or redirect without data loss.
3. At least one independent re-read (legacy Next or SQL) confirms Dioxus writes; fixture/screenshot evidence alone never retires a route.
4. No remaining importer of the specific TS symbol (grep evidence attached); shared symbols (e.g. `task-creation`, purchase facts) retire only when their last consumer retires.
5. `bun run typecheck`, `bun run structure:check` and the project test suites in §1 still pass after deletion.

## 5. Entry criteria for `-02`, blockers and risks

Entry criteria (all must hold before `-02` dispatch):

- [ ] **P04-READY gate (GOAL.md P04 row):** reviewed P04-READY evidence exists before dispatching product implementation. In the queue, `P04-READY` ("Certify the shared base for per-app teams") is still `planned`, as are `P04-LOGIN`, `P04-SHELL` and `P04-LOCAL`. `-02` must not start until P04-READY is reviewed and closed; this scope doc (`-01`) is the only Projects task allowed before the gate.
- [ ] First-administrator bootstrap, branch/organization login, offline expiry, role-specific Tiles/Inbox, deep links and isolated window contexts verified under P04 (GOAL.md P04 row); macOS Local, Server and free LAN modes exercised.
- [ ] P03 runtime proven for the Shell host Projects will open in (gateway auth/denial/replay/logout, signed install/trust, Blitz + DOM fallback) per [p03.md](p03.md); open P03 items there (real Account/Holding upstream behind the proxy, signed-in/denied verification before switching traffic) remain blockers for `-03` even if `-02` standalone proceeds.
- [ ] Boundary decisions recorded: launcher routines/operations/tasks ownership (§2 boundary), J15 settings collapse (one screen vs split), and the four duplicate `lane_projects` trace rows reconciled to single owners.
- [ ] Live Projects mount verified (see §2 gap): reviewer confirms how presenter/owner reads resolve in the running dev gateway (port 3100) and which `/api/v1/holdings/{holdingSlug}/projects/...` endpoints the Dioxus client will call, before `-02` points any client anywhere.
- [ ] Derived write-permission matrix (catalogue + owner code) recorded for `-04`; the uniform intent permission alone is insufficient.

Blockers at discovery: P04-READY `planned` (hard gate); no behaviour contract for Projects; no Projects Dioxus crate/screen exists yet; launcher-segment ownership undecided in the intent maps.

Risks:

- **Split intent ownership.** PROJECTS rows hide inside `sales.csv` (`owner=projects`) while the sibling launcher segment hides inside `account.csv` (`owner=apps`). A scope that reads only one CSV will either miss journeys or absorb the Apps product's surface. Mitigate by the explicit boundary in §2.
- **Write-surface invisibility.** Intents cover reads only, but the catalogue's six capabilities are mostly writes (structure, handoffs, actuals, attachments). A read-only Dioxus port would pass every intent row and still fail the product. Mitigate by making the catalogue round trips mandatory in `-04`.
- **Cross-owner coupling.** List/detail depend on Work Projection presentation queries and the task editor on Work Projection controls, while workers settings depend on People Payroll startup. Rebuilding those in Projects would fork authority; `-02` must consume the owning ports.
- **Drawer/section deep links.** `@record` parallel routes and `[recordSection]` segments are load-bearing URLs shared with the launcher segment; losing them breaks bookmarks and cross-app links even if screens look identical.
- **Settings collapse.** Treating J15 and J16 as two verified distinct screens would invent a surface the tree does not have (one re-exports the other).

## 6. Evidence commands

Rerun from the repository root to confirm today's claims. Bun is at `~/.bun/bin/bun` (1.4.3) if `bun` is not on PATH.

```bash
# Queue state: P04-READY and P05-PROJECTS-01..05 all planned; baseline/branch
python3 -c "import json; q=json.load(open('docs/status/foundation/queue.json')); print(q['branch'], q['baseline']); [print(t) for t in q['tasks'] if t['id']=='P04-READY' or t['id'].startswith('P05-PROJECTS')]"
git rev-parse --short HEAD && git branch --show-current

# Intent inventory: sales.csv owner=projects = 21 rows; account.csv project mentions = 16 rows (owner=apps, launcher segment)
python3 -c "import csv,collections; rows=list(csv.DictReader(open('docs/status/foundation/intents/sales.csv'))); p=[r for r in rows if r['owner']=='projects']; print(len(rows), len(p)); [print(r['case_id'], r['intent'][:80]) for r in p]"
python3 -c "import csv,collections; rows=[r for r in csv.DictReader(open('docs/status/foundation/intents/account.csv')) if 'project' in r['intent'].lower()]; print(len(rows), collections.Counter(r['owner'] for r in rows))"
wc -l docs/status/foundation/intents/sales.csv docs/status/foundation/intents/account.csv
ls docs/status/foundation/intents/   # no projects.csv

# Trace projection: legacy_app=projects = 25 rows (21 owned + 4 lane_projects duplicates)
python3 -c "import csv; rows=[r for r in csv.DictReader(open('docs/status/foundation/trace/cases.csv')) if r['legacy_app']=='projects']; print(len(rows)); [print(r['case_id'], r['review_owner_proposed'], r['source_path']) for r in rows]"

# Route/presenter/server counts: 17 app pages + 2 routes, 13 UI routes, 2 presenters, 16 launcher-segment pages, 70 TS + 103 RS server files
find apps/projects/src -name 'page.tsx' | wc -l; find apps/projects/src -name 'route.ts' | wc -l
find modules/projects/ui/src/routes -name 'page.tsx' | wc -l
find "platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/projects" -name 'screen.tsx' | wc -l
find products/apps/ui/src/routes -path '*projects-routines*' -name 'page.tsx' | wc -l
find modules/projects/server/src -name '*.ts' | wc -l; find modules/projects/server/src -name '*.rs' | wc -l
ls products/   # no projects/ entry
ls docs/contracts/next/ | grep -i project   # only rust-payroll-projection.md; no projects.md contract
ls contracts/   # modules + plugins only; no contracts/next/

# Cross-owner TS consumers of Projects (non-Projects importers)
grep -rln "@erpx/projects-server\|@erpx/projects-ui" --include="*.ts" --include="*.tsx" modules apps platform products | grep -v node_modules | grep -v "modules/projects/" | grep -v "apps/projects/"

# Spot-check the J10/J13/J15 wiring claimed in §1-2
cat "apps/projects/src/app/holdings/[holdingSlug]/projects-routines/projects/page.tsx"
head -25 "modules/projects/ui/src/routes/holdings/[holdingSlug]/projects-routines/projects/[id]/wbs/page.tsx"
cat "modules/projects/ui/src/routes/holdings/[holdingSlug]/projects-routines/projects/settings/page.tsx"
head -20 "platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/projects/screen.tsx"
```

Expected results at discovery HEAD `032d25f17f`: queue lines show `P04-READY` and all five `P05-PROJECTS-*` tasks `planned` on branch `codex/erpx-dioxus-foundation`; `sales.csv` has 272 data rows with 21 `owner=projects` rows; `account.csv` has 16 project-mention rows all `owner=apps`; trace `legacy_app=projects` count is 25 including the 4 `lane_projects` duplicates; route counts are 17/2 (app), 13 (owner UI), 2 (presenters), 16 (launcher segment); server counts are 70 TS / 103 RS; importer grep lists work-projection, operations, collaboration, people-payroll, finance, commercial, files, identity-access, records, workflow and platform files; `ls products/` has no `projects` entry; `docs/contracts/next/` has no `projects.md`. Any mismatch falsifies the corresponding claim in this document and must be reconciled before `-02`.

## 7. Release review submission (P05-PROJECTS-05)

Refreshed for `P05-PROJECTS-05` ("Submit for release review") on branch `codex/erpx-dioxus-foundation` at HEAD `6777bc0fd5`, against the working tree as it exists now. This rewrite supersedes the previous §7 text in full; §§1–6 above are retained unchanged and are not re-judged here. The crate files `products/projects/ui/src/port.rs` and `screens.rs` are clean against HEAD; `products/projects/ui/tests/screen_tests.rs`, `apps/launcher/src/projects.rs` and `platform/ui/src/foundation.rs` carry uncommitted changes in this checkout, so the test evidence below covers the working tree, not a committed candidate, until the lead lands those paths. Submission for review is not certification and not release authorization (see §3 `-05`): anything marked unproven or absent below must be treated as unproven by the reviewer, and no journey without allowed+denied evidence — and no write without a live round-trip witness — is waived.

The slice is no longer read-only. `ProjectsPort` (`products/projects/ui/src/port.rs`) exposes 16 methods: the four required reads `list_projects`, `get_project`, `list_milestones`, `get_wbs`, plus twelve more that the trait defaults to `Unavailable` and `HttpProjectsPort` (over `erpx_client::Transport`, GET for reads and POST for writes) implements — `list_members`, `save_project` (create and update), `transition_milestone`, `create_milestone`, `revise_milestone`, `list_work_logs`, `list_cost_allocations`, `save_work_log`, `decide_work_log`, `decide_cost`, `list_cost_sources`, `create_cost_allocation`. Mutations POST to holding-scoped paths under `/api/v1/holdings/{holding_slug}/projects/...` (`/{project_id}`, `/{project_id}/milestones`, `/{project_id}/milestones/{milestone_id}`, `.../transition`, `/{project_id}/work-logs`, `.../work-logs/{log_id}/decision`, `/{project_id}/cost-allocations`, `.../cost-allocations/{allocation_id}/decision`, `/{project_id}/cost-sources`) with an idempotency key per command and strict receipt parsing. Screens (`products/projects/ui/src/screens.rs`) are the seven public components `ProjectsHome`, `ProjectList`, `ProjectRecord`, `MilestoneList`, `ProjectMembers`, `WbsRecord`, `ProjectActuals`; editor panels are wired inside them — project create/edit in `ProjectsHome`/`ProjectList`/`ProjectRecord`, milestone create/transition/revise in `ProjectsHome`/`ProjectList`/`MilestoneList`, and work-log save/decide/revise plus cost decide/create/revise behind `ProjectActuals`. `ProjectMembers` and `WbsRecord` are reads only. There is still no structure/WBS-package, handoff, attachment, member-write, graph, task, settings or worker-startup method or screen. The `Mock` port in `screen_tests.rs` implements only six methods (`list_projects`, `get_project`, `list_milestones`, `list_cost_sources`, `create_cost_allocation`, `get_wbs`); every other method on that double falls through to the trait default. The Dioxus components themselves have no rendered-DOM tests anywhere in this crate: all evidence is recording-transport, mock-port, pure-helper and draft-builder level.

Standalone wiring (live): `apps/launcher/src/projects.rs` (`ProjectsStandalone`, selected when `ERPX_STANDALONE_PRODUCT=projects` resolves to `Product::Projects` in `apps/launcher/src/select.rs`/`main.rs`) builds an `HttpProjectsPort` from `select::stand("PROJECTS")` over `erpx_ui::live_transport()` with the optional selected context, and renders all seven screens behind a seven-tab bar (`Home`, `Projects`, `Project record`, `Milestones`, `Members`, `Work breakdown`, `Actuals`). `Home` and `Projects` render directly; `Record`, `Milestones`, `Members`, `Wbs` and `Actuals` render only after the user types a Project ID into that tab's lookup (non-blank, at most 100 characters, Open button or Enter) and are keyed by the picked id. Shell wiring (live): `platform/ui/src/foundation.rs` `ProjectsPanel` still renders only `ProjectsHome` + `ProjectList`, shown only when `projects_active` sees area `projects` plus a `projects` section or entitlement tile; its port comes from `live_projects_port()` (live config, inbox cookie, anchor host header off-WASM, optional live context). `ProjectRecord`, `MilestoneList`, `ProjectMembers`, `WbsRecord` and `ProjectActuals` — and therefore the actuals write panels — are reachable standalone only, not in the Shell.

Verbatim `screen_tests` result, run in the Foundation container (context `colima-erpx-foundation`, key `checkout-arch-rust1.99.1`, `ERPX_BUN_BIN=/usr/local/bin/bun`, `CARGO_BUILD_JOBS=1`) with `cargo test --locked -p erpx-projects-product-ui --test screen_tests`:

```text
running 65 tests
test error_lines_and_retry_flags ... ok
test day_text_formats_dates ... ok
test empty_pages_have_no_rows ... ok
test http_create_cost_forbidden_and_conflict_never_succeed ... ok
test http_context_headers_on_every_read ... ok
test http_create_cost_result_unknown_retries_with_same_key ... ok
test http_create_cost_revise_posts_and_reads_receipt ... ok
test http_create_cost_sends_context_and_idempotency_once ... ok
test http_create_cost_validates_before_any_request ... ok
test http_create_milestone_forbidden_conflict_and_missing_never_succeed ... ok
test http_create_milestone_posts_and_reads_receipt ... ok
test http_decide_cost_forbidden_and_conflict_never_succeed ... ok
test http_create_milestone_result_unknown_retries_with_same_key ... ok
test http_create_milestone_validates_before_any_request ... ok
test http_decide_cost_posts_and_reads_receipt ... ok
test http_decide_work_log_forbidden_and_conflict_never_succeed ... ok
test http_decide_cost_result_unknown_retries_with_same_key ... ok
test http_decide_work_log_posts_and_reads_receipt ... ok
test http_decide_cost_validates_action_before_any_request ... ok
test http_decide_work_log_result_unknown_retries_with_same_key ... ok
test http_generic_not_found_is_unavailable ... ok
test http_denied_and_transport_never_empty_or_none ... ok
test http_get_project_by_id_only_never_lists ... ok
test http_decide_work_log_validates_before_any_request ... ok
test http_get_project_denied_transport_generic_404_never_none ... ok
test http_get_project_parse_detail ... ok
test http_get_wbs_malformed_detail_is_unavailable ... ok
test http_get_project_malformed_detail_is_unavailable ... ok
test http_get_wbs_parse_detail ... ok
test http_list_cost_sources_down_never_empty ... ok
test http_list_milestones_parse_page ... ok
test http_list_projects_request_shape ... ok
test http_list_projects_parse_page ... ok
test http_list_cost_allocations_parse_and_finance_gate ... ok
test http_malformed_project_rows_are_unavailable ... ok
test http_malformed_milestone_rows_are_unavailable ... ok
test http_list_work_logs_parse_page_and_context ... ok
test http_milestone_owner_name_null_is_empty_owner ... ok
test http_revise_milestone_forbidden_conflict_and_missing_never_succeed ... ok
test http_not_found_detail_is_none ... ok
test http_revise_milestone_result_unknown_retries_with_same_key ... ok
test http_revise_milestone_validates_before_any_request ... ok
test http_save_post_sends_context_and_idempotency_once ... ok
test http_save_forbidden_and_conflict_never_succeed ... ok
test http_revise_milestone_posts_and_reads_receipt ... ok
test http_save_result_unknown_retries_with_same_key ... ok
test http_save_validates_before_any_request ... ok
test http_save_work_log_posts_new_and_revise_receipts ... ok
test http_save_work_log_forbidden_and_conflict_never_succeed ... ok
test http_save_update_posts_and_reads_receipt ... ok
test http_second_window_context_never_leaks_first_window ... ok
test http_save_work_log_validates_before_any_request ... ok
test http_save_work_log_result_unknown_retries_with_same_key ... ok
test http_transition_posts_and_reads_receipt ... ok
test http_transition_validates_before_any_request ... ok
test http_transition_forbidden_conflict_and_missing_never_succeed ... ok
test http_unauthorized_maps_to_error ... ok
test http_unavailable_on_transport_and_server_errors ... ok
test http_without_context_sends_no_context_headers ... ok
test http_validation_errors_stay_local ... ok
test http_transition_result_unknown_retries_with_same_key ... ok
test mock_cost_source_list_then_allocate_and_revise ... ok
test mock_failure_surfaces_error ... ok
test mock_milestone_list_then_record_selection ... ok
test mock_project_list_then_record_selection ... ok

test result: ok. 65 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.03s
```

The same container run of the full crate (`cargo test --locked -p erpx-projects-product-ui`) is recorded at the end of this section. The compile emitted 5 lib warnings in this crate: four deprecated-`key:` placements (`key:` not on the first node in the block) at the editor-panel call sites in `screens.rs` (lines 3315, 3639, 3705, 3837) and the non-snake-case `ProjectsHome` name warning. The deprecated keys are editor-panel identity hints (keyed by project id/version/roster); whether the renderer still honours them is unproven — see gaps.

### Journey-to-evidence table (§2 journeys J01–J17 and the launcher boundary)

Verdicts: **Partial (slice)** means the named port methods and screens/panels exist in this crate and the cited recording-transport/mock/helper tests prove found, not-found, malformed, denied, conflict, validation and transport behavior at the port/helper level; the journey as inventoried is still incomplete. **Absent remainder** means no port method, screen or write exists in this crate for that journey. Component rendering is unproven for every row (no rendered-DOM tests). Status mapping (`map_status` in `port.rs`) is now distinct: 401 → `Unauthorized`; 403 → `Forbidden(server message)`; 404 with code `PROJECT_NOT_FOUND` or `PROJECT_MILESTONE_NOT_FOUND` → `NotFound` (detail reads → `Ok(None)` via `get_opt`); every other 404 → `Unavailable`; 409 → `Conflict`; 400/422 → `Invalid`. Parent-id honesty holds as before: an absent parent project makes `list_milestones` fail with `NotFound` (never an empty page or `None`), and an empty id surfaces `Invalid("project id is required")` before any transport call in both screens and port (`http_validation_errors_stay_local`, `http_not_found_detail_is_none`).

| Journey | Verdict | Port method / screen | Evidence (test names) or remainder |
| --- | --- | --- | --- |
| J01 sign-in | Absent remainder | none; denial text only in `fail_block` | `http_unauthorized_maps_to_error`, `error_lines_and_retry_flags` prove 401 → sign-in-required error line; no sign-in form, already-signed-in redirect, sanitized return path or directory-failure local form |
| J02 app-root entry / J03 product-entry / J04 launch / J05 work-role picker / J06 account continue | Absent remainder | none | no entry-routing port/screen in this crate; holding routing, work-role choice, launch error-status preservation and continuation rejection all unproven here (shared P04 surface, not Projects-owned) |
| J07 root layout / J08 holding layout shells | Absent remainder | none (host chrome) | no shell/layout screen in this crate; standalone and Shell hosts frame the slice, but J07/J08 chrome behavior is unproven by this crate's evidence |
| J09 projects workspace home | Partial (slice) | `list_projects`/`list_milestones`/`list_members`/`get_project` + `save_project`/`create_milestone`/`transition_milestone`/`revise_milestone` (first project); `ProjectsHome` with create/edit and milestone panels | found `http_list_projects_parse_page`, `mock_project_list_then_record_selection`; write shape/conflict/retry `http_save_update_posts_and_reads_receipt`, `http_save_post_sends_context_and_idempotency_once`, `http_save_result_unknown_retries_with_same_key`, `http_transition_posts_and_reads_receipt`, `http_create_milestone_posts_and_reads_receipt`, `http_revise_milestone_posts_and_reads_receipt` (and their validates/forbidden-conflict siblings); empty `empty_pages_have_no_rows`; derived-tile pending state is now honest (`tile_stays_loading_while_derived_source_pending` in lib tests — "…" while the projects resource is pending, `0` only for a ready empty/first-project read). Absent: destination-index navigation parity, and Shell offers this screen but standalone lookup tabs do not deep-link into it |
| J10 projects list | Partial (slice) | `list_projects`/`get_project`/`list_members` + project/milestone writes; `ProjectList` (list + inline record + create/edit/milestone panels) | found `http_list_projects_request_shape`, `http_list_projects_parse_page`, `http_get_project_parse_detail`, `http_get_project_by_id_only_never_lists`, `mock_project_list_then_record_selection`; not-found `http_not_found_detail_is_none`, `http_get_project_denied_transport_generic_404_never_none`; malformed `http_malformed_project_rows_are_unavailable`; denied `http_unauthorized_maps_to_error` (401 list; 403 → `Forbidden`, never empty), `http_denied_and_transport_never_empty_or_none` (403 `PACKAGE_REQUIRED` → `Forbidden` with server message, never an empty page); writes as J09 plus lib `save_create_posts_to_collection_and_reads_strict_receipt`. Absent: search filter/no-match notice (no query input exists in `ProjectList`), purchase-gated editor visibility (panels render for any viewer and fail closed server-side with `Forbidden`), and the `people.manage` + `organization.manage` worker-preparation prompt — no prompt screen exists |
| J11 project detail (full page + record pane) | Partial (slice) | `get_project`/`list_members` + `save_project`; `ProjectRecord` (with `ProjectEditorPanel`), `ProjectList` inline record | found `http_get_project_parse_detail`, `mock_project_list_then_record_selection`; not-found `http_not_found_detail_is_none` (`PROJECT_NOT_FOUND` → `None` → not-found block; generic 404 → `Unavailable`, `http_generic_not_found_is_unavailable`); malformed `http_get_project_malformed_detail_is_unavailable`; members roster now read separately (`list_members_reads_roster_in_wire_order`, `list_members_rejects_malformed_and_duplicate_rows`, `list_members_denied_and_down_never_empty` in lib tests; server route in `project_members_http.rs`). Absent: `@record` drawer presentation as a route/deep link; `ProjectRecord` is standalone-only (typed-ID lookup), unreachable in the Shell |
| J12 project record at requested section | Absent remainder | none | no `[recordSection]` surface; section routing, unknown-section not-found and drawer-over-page resolution unproven. The standalone tab bar is launcher-local state, not section deep links |
| J13 project WBS detail | Partial (slice) | `get_wbs`/`list_milestones` + milestone create/transition/revise; `WbsRecord` (read), `MilestoneList` (with milestone panels) | found `http_get_wbs_parse_detail`, `http_list_milestones_parse_page`, `mock_milestone_list_then_record_selection`; not-found `http_not_found_detail_is_none` (WBS `PROJECT_NOT_FOUND` → `None`; absent parent milestones → `NotFound` error); malformed `http_malformed_milestone_rows_are_unavailable`, `http_get_wbs_malformed_detail_is_unavailable`, `http_milestone_owner_name_null_is_empty_owner` (the one lenient case); denied/transport `http_unauthorized_maps_to_error` (403 on WBS → `Forbidden`), `http_denied_and_transport_never_empty_or_none` (503 `PROJECT_WBS_SOURCE_INVALID` → `Unavailable`, never `None`/empty); milestone writes as J09. Absent: hierarchical WBS packages and structure commands beyond the flat milestone list; both screens are standalone-only (Shell renders neither) |
| J14 blank new-task form | Absent remainder | none | no task port/screen; "viewing creates nothing" and non-member denial have no Dioxus evidence (Work Projection task editor not consumed) |
| J15 project settings | Absent remainder | none | no settings screen; §2 settings-collapse decision still open and unimplemented here |
| J16/J17 project workers settings (+ detail) | Absent remainder | none | no worker-startup port/screen; People Payroll startup workspace, admin-only denial and placement round trip all absent. `ProjectMembers` is a project roster read, not the workers-settings surface |
| Boundary: launcher `projects-routines/{routines,operations,tasks}` | Absent (excluded) | none | correctly out of PROJECTS scope per §2 boundary (P05-APPS); no routines/operations/tasks screen in this crate |

Writes present at port/panel level (all proven only against recording transports and lib fakes, never live): project create/update (`save_project`), milestone transition/create/revise, work-log save (new and revise with `expectedVersion`) and decide, cost-allocation decide, cost-allocation create (new and revise, capped at source remaining) with cost-source listing — each with validate-before-any-request, forbidden/conflict-never-succeeds and result-unknown-retries-with-same-key cases in `screen_tests.rs` and/or the `port.rs` lib tests (`http_save_work_log_posts_new_and_revise_receipts`, `http_decide_work_log_posts_and_reads_receipt`, `http_decide_cost_posts_and_reads_receipt`, `http_create_cost_revise_posts_and_reads_receipt`, `http_list_cost_allocations_parse_and_finance_gate`, `http_list_work_logs_parse_page_and_context`, `mock_cost_source_list_then_allocate_and_revise`). Writes still absent: WBS structure/packages, handoffs (prepare/accept/reopen), attachments (stage/bind), member writes, project graph, and every task command. Against the six §3 catalogue capabilities: Dependencies is read-only here (`depends_on_titles`/`blocked_by_titles` parsed, no dependency write); Projects & WBS is partial (milestone lifecycle only); Time & costs is partial (work logs + cost allocations/sources at shape level, finance gate proven only as a fixture mapping); Handoffs, Attachments and Project graph are absent. The §2 gap stands: intents cover reads only, and no write has a live round-trip witness in this crate.

### Allowed and denied roles

Server side (routes the port uses, read for this submission): `GET /api/v1/holdings/{holding_slug}/projects`, `/projects/{project_id}` and `/projects/{project_id}/milestones` are served by `projects_read_router` (`modules/projects/server/src/adapters/project_read_http.rs`) over the composition backend `ProjectReadBackend` (`platform/composition/src/project_read.rs`), which requires `records.read` and enforces `projects.wbs` retained-history purchase admission fail-closed (`403 PACKAGE_REQUIRED`) before reads, then runs owner SQL scoped to Company/user; a missing or invisible point read fails with `PROJECT_NOT_FOUND`. `GET .../projects/{project_id}/wbs` is served by `projects_router` (`project_wbs_http.rs`) over `ProjectsService::wbs` (`platform/composition/src/projects.rs`) under the same `records.read` + `projects.wbs` history gates. `GET .../projects/{project_id}/members` has its own router (`project_members_http.rs`), and the actuals writes/reads the port posts to (`work-logs`, `work-logs/{log_id}/decision`, `cost-allocations`, `cost-allocations/{allocation_id}/decision` with `expectedVersion`, `cost-sources`) are routed in `project_actuals_http.rs`; milestone writes route through the composition catchall backend. Both read routers resolve an exact registered `(host, holding_slug)` target and answer generic `404 NOT_FOUND` for an unregistered host/slug or malformed target (see gaps). The port sends holding context as headers (`x-erpx-context-company`, `-assignment`, `-revision`, `-assignment-version`, optional branch/department), stripping any stale caller-supplied context headers, on reads and writes alike; `http_context_headers_on_every_read`, `http_second_window_context_never_leaks_first_window`, `http_without_context_sends_no_context_headers` (integration) and `http_save_post_sends_context_and_idempotency_once`, `http_create_cost_sends_context_and_idempotency_once` prove the sent values against the recording transport, including that a second window's context never leaks the first window's.

Client side: 401 maps to `ProjectsError::Unauthorized` (sign-in-required block, retryable) and 403 maps to `ProjectsError::Forbidden(server message)` (shown verbatim via `error_line`, never retryable — lib test `forbidden_line_uses_server_reason_and_never_retries`). The previous 401/403 conflation is closed at port/helper level: `http_unauthorized_maps_to_error` (401 list → `Unauthorized`; 403 WBS → `Forbidden("No access")`), `http_denied_and_transport_never_empty_or_none` (403 `PACKAGE_REQUIRED` → `Forbidden` with the purchased-capability message, never an empty page), `error_lines_and_retry_flags` and `mock_failure_surfaces_error`. Write denials likewise never succeed: each command family has forbidden/conflict cases (`http_save_forbidden_and_conflict_never_succeed`, `http_transition_forbidden_conflict_and_missing_never_succeed`, `http_create_milestone_forbidden_conflict_and_missing_never_succeed`, `http_revise_milestone_forbidden_conflict_and_missing_never_succeed`, `http_save_work_log_forbidden_and_conflict_never_succeed`, `http_decide_work_log_forbidden_and_conflict_never_succeed`, `http_decide_cost_forbidden_and_conflict_never_succeed`, `http_create_cost_forbidden_and_conflict_never_succeed`), and 409 → `Conflict`, 400/422 → `Invalid`. Not-found is a distinct outcome only for code-aware detail reads (`get_project`/`get_wbs` with `PROJECT_NOT_FOUND` → `Ok(None)` → not-found block, `http_not_found_detail_is_none`); a parent-scoped milestones read for an absent project is an error, not an empty list (same test, third case), and any generic/codeless 404 is `Unavailable` (`http_generic_not_found_is_unavailable`, `http_get_project_denied_transport_generic_404_never_none`). Local validation (empty slug/id, invalid drafts, `expectedVersion < 1`, bad dates/actions) fails before any transport call with zero recorded calls asserted (`http_validation_errors_stay_local`, `http_save_validates_before_any_request` and siblings per command family). Transport failure and 5xx map to `Unavailable` with the transport/server message, never to empty/`None`.

Unproven: no test exercises a live signed-in project member, signed-out visitor, wrong-holding user, non-project-member, ordinary non-admin, unpurchased-purpose (`projects.wbs`/`newWork`) actor, or actor missing `people.manage`/`organization.manage` against the real gateway, so holding/company isolation, visible-project scoping, purchase admission per role, context expiry/revocation, Shell-cache denial and every J01–J08/J12/J14–J17 denied case remain unproven for this slice. Editor/actuals panels render for any viewer who can open the screen and are rejected server-side on submit (fail closed); client-side role/purpose hiding of controls is helper-level at best and its rendered state is unproven.

### Data round-trip statement

Proven by the recording-transport, mock and lib-fake tests: request shapes for every read and write (holding-scoped URLs with escaped ids, context/host/`accept` headers, stale context headers stripped, `idempotency-key` sent exactly once per command — `http_list_projects_request_shape`, `http_save_post_sends_context_and_idempotency_once`, `http_create_cost_sends_context_and_idempotency_once`); strict response and receipt parsing that rejects malformed successes as `Unavailable` (missing/empty required fields, unknown `lifecycle_status`/`state` values, `version < 1`, negative dates, non-array/`null` `data`, id/parent-id mismatches between request, rows and receipts — `http_malformed_project_rows_are_unavailable`, `http_malformed_milestone_rows_are_unavailable`, `http_get_project_malformed_detail_is_unavailable`, `http_get_wbs_malformed_detail_is_unavailable`, plus the lib receipt cases); found values preserved through parsing (project, milestone, member, work-log, cost-allocation, cost-source and WBS envelope fields); code-aware not-found vs generic-404-`Unavailable` discrimination; validate-before-request with zero transport calls; stable idempotency keys with result-unknown retry reusing the same key (`http_save_result_unknown_retries_with_same_key`, `http_transition_result_unknown_retries_with_same_key`, `http_create_milestone_result_unknown_retries_with_same_key`, `http_revise_milestone_result_unknown_retries_with_same_key`, `http_save_work_log_result_unknown_retries_with_same_key`, `http_decide_work_log_result_unknown_retries_with_same_key`, `http_decide_cost_result_unknown_retries_with_same_key`, `http_create_cost_result_unknown_retries_with_same_key`, `save_project_key_is_stable_for_same_content_only` in lib tests); and `expectedVersion` carried on revise/decide writes.

Not proven and owing live proof: every read and every write against the real gateway and PostgreSQL. No live server or database is exercised by this crate's tests — `Rec`/`Mock`/lib fakes are in-process doubles whose fixtures were authored to the port's expected field names, cross-checked against server code by reading for this submission, not by a live call. Server-side holding/company scoping, visible-project policy, `projects.wbs` purchase admission per role, work-context expiry, list→detail→WBS re-read consistency, re-read-after-write against the database, denial-leaves-no-partial-write, idempotent replay against the server (same key submitted twice), and exact money/minute equality against real rows are all unproven end-to-end. The §3 `-04` "screen → owner port → PostgreSQL → independent re-read" round trip therefore remains open for every mutation, and even the read-only half has only recording-transport proof. No rendered-DOM evidence exists either: no component in this crate is rendered in any test, so layout, focus, keyboard, reduced-motion behaviour and control enabled/disabled state are unproven as rendered in both standalone and Shell.

### Server and port gaps affecting journeys

- **Composition/transport layers can still emit generic `NOT_FOUND` for scope/target failures; the client surfaces it honestly as `Unavailable`, and `PROJECT_NOT_FOUND` would be cleaner server-side.** The port maps only `404` + code `PROJECT_NOT_FOUND`/`PROJECT_MILESTONE_NOT_FOUND` to `NotFound`; generic `NOT_FOUND` and codeless 404 map to `Unavailable(message)` (`http_generic_not_found_is_unavailable`), which renders the server message with retry — honest, but indistinguishable from a transient outage. Server side, domain reads emit `PROJECT_NOT_FOUND` for a missing/invisible project, but `BusinessError(FailureKind::NotFound, "NOT_FOUND", "Not found.")` is still emitted by `platform/composition/src/projects.rs` `not_found()` (line 133), `platform/composition/src/project_read.rs` (line 63), and `missing()` in `project_read_http.rs` (line 69) / `project_wbs_http.rs` (line 62) for an unregistered `(host, holding_slug)` target, missing `Host` header, or invalid routing. Consequence: a scope/target failure on `get_wbs`/`get_project`/`list_milestones` shows an `Unavailable` error block instead of the not-found block. Cleaner server-side contract (not made here, docs-only): reserve `PROJECT_NOT_FOUND` for missing/invisible project (all detail/milestones/WBS parent reads) and keep generic `NOT_FOUND` only for unregistered host/slug targets, so the client's code-aware mapping can distinguish them deliberately rather than by fallback.
- **Read-router doc still claims a merged detail shape the backend does not send.** `project_read_http.rs` (module doc, lines 5–6) states `GET .../projects/{project_id}` is a "visible point read; composition merges the member roster and Operations task list". The composition backend actually wired (`ProjectReadBackend::read_project` in `platform/composition/src/project_read.rs`) returns the bare owner `ProjectRow` via `read_visible_project`, wrapped as `{"data": <row>}` — no member roster, no Operations task list is merged. The port parses a bare project row (and the roster now has its own `/{project_id}/members` route the client reads separately), but no Operations task list is available to J11 from any route this crate calls; either the backend must merge or the doc must be corrected (not fixed here).
- **Shell reachability gap.** `ProjectsPanel` renders only `ProjectsHome` + `ProjectList`. `ProjectRecord`, `MilestoneList`, `ProjectMembers`, `WbsRecord` and `ProjectActuals` (with every actuals panel) are standalone-only behind typed-ID lookups; a Shell user cannot open a project record full page, milestones, members, WBS or actuals from the panel, and there is no `@record` drawer or `[recordSection]` deep-link resolution in either host.
- **Deprecated editor-panel keys.** The compile warns that `key:` is not on the first node in the block at the four editor-panel call sites in `screens.rs` (lines 3315, 3639, 3705, 3837 — `ProjectsHome`, `ProjectList` x2, `ProjectRecord`). Whether Dioxus still applies those identity keys (intended to reset editor state per project/version/roster) is unproven without rendered evidence; stale editor state across projects is the risk if they are ignored.
- **Server messages reach the user verbatim.** `Forbidden`/`Conflict`/`Unavailable`/`Invalid` messages render through `error_line` unfiltered (`error_lines_and_retry_flags`, `forbidden_line_uses_server_reason_and_never_retries`), so internal error text reaches the user as-is. Recorded, not fixed here.
- **One lenient parse remains.** Milestone `owner_name: null` becomes an empty owner (`http_milestone_owner_name_null_is_empty_owner`) while a missing `owner_name` key is malformed — deliberate-null tolerance, noted so the reviewer does not mistake it for strictness elsewhere.

Superseded since the previous §7 text: the slice is write-capable (16-method port, panels in five screens, cost/work-log actuals) instead of read-only GET-only with four methods; 401/403 are distinct (`Forbidden` with server message, non-retryable) instead of one sign-in screen; the `ProjectsHome` derived milestone tile no longer shows `0` while loading (`tile(..., pending)` → "… Loading", lib test `tile_stays_loading_while_derived_source_pending`); `ProjectRecord`/`MilestoneList`/`WbsRecord` are wired in the standalone host (with `ProjectMembers`/`ProjectActuals` added) instead of unwired everywhere — the Shell still renders only Home + List; and member roster reads exist (`list_members`, duplicate-row rejection) instead of being absent. The generic-`NOT_FOUND` server contract, the merged-detail doc claim, verbatim server messages and the `owner_name: null` leniency are unchanged. The §5 entry-criteria blockers (P04-READY gate, launcher-segment ownership, J15 settings-collapse decision, duplicate trace rows, live-mount verification, derived write-permission matrix) are unchanged by this slice and remain prerequisites; nothing in this submission closes them. No code was changed for this refresh.

### Verification refresh — executed evidence only (2026-12-18)

This subsection supersedes the §7 introduction and closing container-verification claims where they conflict. It cites only executed fleet evidence (`.scratch/dev/managed-fleet/logs/` and `receipts/`), Shell wiring read in `platform/ui/src/foundation.rs` at HEAD, and `git log` against `origin/codex/erpx-dioxus-foundation` (HEAD `2f8ab91f96` equals origin at refresh). This lane ran no cargo, docker, or build. Every executed test run cited below predates the latest pushed projects commit (2026-12-18 15:45 +07:00); no executed projects test run against that commit or HEAD was found in the logs, so a rerun at HEAD remains pending on every test leg. Counts are quoted per lane, never combined across lanes.

| Leg | Verdict | Executed evidence or exact pending command |
| --- | --- | --- |
| `screen_tests` (integration) | PENDING — last green 116 passed / 0 failed; latest executed 114 passed / 2 failed | Last green: `IMPL-PROJECTS-JOURNEY5-39` full-crate run, 116 screen tests passed (also `IMPL-PROJECTS-JOURNEY7-47` background run reported `test result: ok. 116 passed; 0 failed` for `screen_tests`). Latest executed: `IMPL-PROJECTS-JOURNEY-55` (receipt exit 0) reported screen_tests 114 passed / 2 failed, exit 101 overall — `mock_handoff_list_pick_actions_and_prepare_decide` and `handoff_drafts_build_and_reject_locally` fail because HEAD tests still expect the old combined handoff actions while `handoff_actions` in `screens.rs` splits owner-cancel from recipient-decide; `IMPL-PROJECTS-JOURNEY-53` reported the same 114/2 split. `IMPL-PROJECTS-JOURNEY-58` has a header-only log and no receipt. Pending: reconcile those two handoff fixtures in `products/projects/ui/tests/screen_tests.rs`, then rerun `cargo test --locked -p erpx-projects-product-ui --test screen_tests` in the Foundation container |
| `rendered_tests` (rendered DOM) | GREEN — latest executed 16 passed / 0 failed | `IMPL-PROJECTS-JOURNEY-55`: rendered 16/0. `IMPL-PROJECTS-JOURNEY-53`: rendered 16/0. `FIX-PROJECTS-RENDER-31`: `test result: ok. 16 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.02s`. `REV2-PROJECTS-25` earlier recorded 15 passed / 1 failed (`wbs_record_renders_project_and_milestones`), superseded by the `FIX-PROJECTS-RENDER-31` fix. No rendered run against HEAD `2f8ab91f96` is recorded (see rerun note below) |
| Lib tests (`erpx-projects-product-ui`) | GREEN — latest executed 105 passed / 0 failed | `IMPL-PROJECTS-JOURNEY-55`: lib 105 passed / 0 failed including 4 new attachment-status tests. `IMPL-PROJECTS-JOURNEY-53`: lib 101/0. Last full-crate green run: `IMPL-PROJECTS-JOURNEY5-39`, 212 passed / 0 failed (80 lib + 16 rendered + 116 screen, exit 0), before the handoff-actions split broke the two screen fixtures above |
| Live PostgreSQL round-trip (`projects_live_round_trip_postgres`) | PENDING — never executed; 0 run / 0 passed / 0 failed | `RUN-PROJECTS-LIVE-ROUND-TRIP-POSTGRES-42` (receipt exit 0, scope `tests/integration/projects/rust-projects-live-round-trip-postgres.test.rs`): attempts 1–2 failed in compilation only (`sccache: Compiler killed by signal 9` building `erpx-finance-server`, overall exit 101), attempt 3 was still waiting on the Cargo build lock when cut off; final counts 0 run / 0 passed / 0 failed. `IMPL-PROJECTS-LIVE-24`: same sccache kill, retry queued, no verdict. `RUN3-PROJECTS-LIVE-46`: header-only log, no receipt. Pending command is quoted below |
| Shell parity wiring (`platform/ui/src/foundation.rs`) | WIRED (7 of 13 screens at HEAD) — no executed Shell test count | At HEAD and in the working tree, `ProjectsPanel` (foundation.rs:4401) wires seven screens behind typed Project-ID lookups for Record/Milestones/Members/Wbs/Actuals: `ProjectsHome`, `ProjectList`, `ProjectRecord`, `MilestoneList`, `ProjectMembers`, `WbsRecord`, `ProjectActuals`, gated by `projects_active` (area `projects` plus a `projects` section or entitlement tile, foundation.rs:447) over `live_projects_port()` (foundation.rs:4303). This supersedes the §7 introduction claim that the Shell renders only Home + List. Standalone (`apps/launcher/src/projects.rs` at HEAD) wires those seven plus `ProjectGraphRecord`, `ProjectHandoffs`, `ProjectStructure`, `ProjectAttachments` (11 screens). Not wired in either host at HEAD: `ProjectTasks` and `ProjectWorkers`. The crate exports 13 public screens at HEAD (`products/projects/ui/src/lib.rs`), so Shell parity is 7/13 and standalone parity is 11/13 by that count |
| Shell / launcher test execution | PENDING — no executed counts | `IMPL-SHELL-PROJECTS-11`: `erpx-ui` could not compile (PMS `error[E0308]` at `products/pms/ui/src/booking/mod.rs:587`), so no `erpx-ui` test count exists for the `ProjectsPanel` change. `REV2-PROJECTS-12`: combined `cargo test -p erpx-launcher projects` + `cargo test -p erpx-ui projects_active` had not finished after 600s, no pass/fail claim. `VERIFY-SHELL-01`/`VERIFY-SHELL-02`: `projects_active` tests not run (check queued / incomplete). `IMPL-PROJECTS-LINK-43`: `cargo check --locked -p erpx-launcher` did not finish (build lock), crate screen tests not run (0 executed). Pending: after `erpx-ui` checks pass, run `cargo test --locked -p erpx-ui projects_active` and `cargo check --locked -p erpx-launcher` then `cargo test --locked -p erpx-launcher` in the Foundation container |
| Projects server lib tests (`erpx-projects-server`) | PENDING — latest executed run did not compile | `VFYS-PROJECTS-SRV-54`: could not compile `erpx-projects-server` (lib test), 1 error (`Vec<JsonValue> == JsonValue` has no implementation), 0 passed / 0 failed — not run, no DB-gated failures reached. `VFYS-PROJECTS-26` and `INT-PROJECTS-16`: no test binary executed (build-directory lock), no counts. Pending: rerun `cargo test --locked -p erpx-projects-server --lib` in the Foundation container once the lib test compiles |
| Full-crate rerun at HEAD | PENDING — no executed run against `0f02aa8c00` or HEAD `2f8ab91f96` | Last full-crate green: `IMPL-PROJECTS-JOURNEY5-39` (212 passed / 0 failed, exit 0). Latest full-crate executed run: `IMPL-PROJECTS-JOURNEY-55` (exit 101: lib 105/0, rendered 16/0, screen 114/2). Both predate `0f02aa8c00` (2026-12-18 15:45 +07:00). Pending: `cargo test --locked -p erpx-projects-product-ui` in the Foundation container at HEAD, after the two handoff screen fixtures are reconciled |
| Latest pushed commit (projects family) | `0f02aa8c00` — `projects ui: journey implementation [skip ci]` (2026-12-18) | `git log --oneline -- products/projects modules/projects apps/launcher/src/projects.rs` on `origin/codex/erpx-dioxus-foundation`: `0f02aa8c00664f064fe06524dfaa45d18846e545` (2026-12-18T15:45:38+07:00, touching `products/projects/ui/src/{lib,port,screens}.rs`), preceded by `5c5ce092b2` (projects server review fixes) and `967e70ef5f` (worker startup journeys). HEAD `2f8ab91f96` equals `origin/codex/erpx-dioxus-foundation` at refresh. Uncommitted working-tree changes remain in `platform/ui/src/foundation.rs` and `products/projects/ui/src/screens.rs` (other lanes), so executed counts above cover those trees, not a clean candidate |

Exact pending live PostgreSQL round-trip command (from `RUN-PROJECTS-LIVE-ROUND-TRIP-POSTGRES-42`, attempts 4–5 remain):

```bash
DOCKER_CONTEXT=colima-erpx-foundation ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1 docker-compose -f .devcontainer/foundation/compose.yaml exec -T workspace env ERPX_BUN_BIN=/usr/local/bin/bun CARGO_BUILD_JOBS=1 ERPX_TEST_ADMIN_URL=postgresql://erpx_test_admin@127.0.0.1:5432/postgres cargo test --locked -p erpx-platform-composition --test projects_live_round_trip_postgres -- --nocapture
```

Pending legs summary: `screen_tests` green rerun at HEAD (last green 116/0 pre-commit, latest executed 114 passed / 2 failed), full-crate rerun at HEAD, live PostgreSQL round-trip (never executed), `erpx-ui` `projects_active` and `erpx-launcher` check/tests (no executed counts), and `erpx-projects-server` lib tests (latest run did not compile). Lib (105/0) and rendered (16/0) are green in their latest executed runs, and both runs also predate `0f02aa8c00`.

### Recommendation: go / no-go for release review

**GO for release review of the pattern slice as a pattern; NO-GO for certification of the PROJECTS family, for release, or for retirement of any TypeScript consumer in §4.**

The suite is green and the slice proves a repeatable, write-capable pattern at recording-transport level — holding-scoped project list → detail, project create/update, milestone create/transition/revise with parent-id binding, members roster, WBS read, and work-log/cost-allocation actuals with finance-gated cost sources, each with found/not-found/malformed/denied/conflict/validation/transport and result-unknown-retry states, distinct 401/403 handling, code-aware `PROJECT_NOT_FOUND` discrimination, second-window context isolation, and `expectedVersion`/idempotency-key discipline. That is the whole of the GO, and it is submitted as pattern evidence only. Submission is not certification: by §3 `-05`, every journey without allowed+denied evidence and every write without a live round-trip witness stays open here, not waived.

Blockers to family certification (all currently open):

1. J01–J08 and J12/J14–J17 are absent remainders (sign-in, entry/launch/work-role/account-continue, shells, requested-section record, new-task form, project settings, workers settings/detail); J09/J10/J11/J13 are partial — read cores plus lifecycle writes, with search filter, purchase-gated editor visibility, worker-preparation prompt, `@record` drawer/deep links, section routing and hierarchical WBS absent, and Dependencies read-only. The launcher boundary segment is correctly excluded (P05-APPS).
2. Writes still absent for whole capabilities: WBS structure/packages, handoffs, attachments, member writes and project graph have no method or screen, and no mutation anywhere in the slice has a live round-trip witness (screen → owner port → PostgreSQL → independent re-read, with server-side idempotent replay and denial-atomicity proof). The derived write-permission matrix (§5) is still owed.
3. No live proof: no read or write has been exercised against the real gateway/PostgreSQL from this crate, no live allowed/denied role (member, signed-out, wrong-holding, non-member, non-admin, unpurchased-purpose) has been tested, and the Dioxus components have no rendering/renderer-matrix evidence — recording-transport, mock and draft-helper tests only, in standalone and Shell alike.
4. Server-contract gaps: generic `NOT_FOUND` for scope/target failures forces honest-but-undifferentiated `Unavailable` (cleaner: `PROJECT_NOT_FOUND` for missing project, server-side); the read-router doc's merged detail shape (member roster + Operations tasks) is claimed but not sent by the backend, so J11 cannot show Operations tasks from this route whatever the doc claims.
5. Wiring/rendering gaps and unlanded evidence: the Shell renders only `ProjectsHome` + `ProjectList` (Record/Milestones/Members/WBS/Actuals standalone-only); no `@record`/`[recordSection]` deep links exist in either host; editor-panel `key:` placements are deprecated warnings with unproven effect; and the `screen_tests.rs`/launcher/foundation changes this evidence ran against are still uncommitted in the working tree. The §5 prerequisites (P04-READY, boundary/settings-collapse/trace-duplicate decisions, live-mount verification) and the §4 TypeScript consumers must keep working until a journey meets all five retirement criteria.

Reviewer next action: land (or discard) the uncommitted test/host wiring changes so the evidence matches a committed candidate, then run one allowed and one denied live case per family per the `-05` rule in §3 against a restored candidate holding — including at least one live write with independent re-read (project save → detail re-read, milestone transition, work-log decide, cost create/decide) and one rendered standalone + Shell pass — before any readiness status changes. Until blockers 1–5 close, no Projects journey may be retired per §4.

Container verification (superseded by the Verification refresh above): the earlier claim of 125 passed, 0 failed (60 lib + 65 integration `screen_tests`; doc-tests 0) predates the executed-evidence refresh. Latest executed counts by lane are screen last green 116/0 (`IMPL-PROJECTS-JOURNEY5-39`, latest executed 114 passed / 2 failed in `IMPL-PROJECTS-JOURNEY-55`), rendered 16/0 (`IMPL-PROJECTS-JOURNEY-55`), and lib 105/0 (`IMPL-PROJECTS-JOURNEY-55`); the live PostgreSQL round-trip leg has never executed (0 run in `RUN-PROJECTS-LIVE-ROUND-TRIP-POSTGRES-42`). See the refresh table for per-leg verdicts, the latest pushed projects commit (`0f02aa8c00`), and every pending command.

### -04 resume attempt (lane 265, 2026-12-19): incomplete, re-drive owed

Lane 265 staged correctly (binary receipt `d507488e…` usage-verified, first-admin succeeded after quoting the harness env file, seeds applied in one transaction) but terminated before the supervised legs ran: the report's per-leg verdicts are TBD and the supervisor log ends at forwarder spawn. No Projects verdict in either direction. Staged scratch (`supervise265.py`, seeds, drive assets) is retained for a resume-2 lane, queued after the HEAD `production-api` rebuild that follows the finance duplicate-fix landing so the drive runs against current mounts. Evidence: `.scratch/dev/ember-native/lane265/REPORT.md`.

## Release review submission pack (P05-PROJECTS-05, lane 358, 2026-12-19)

Submission pack assembled docs-only (lane 358; no code, no new test claims) for `P05-PROJECTS-05` ("Submit for release review") on `codex/erpx-dioxus-foundation`, checkout HEAD `37eec5a9f2` (equals `origin/codex/erpx-dioxus-foundation` at assembly) at assembly. It appends after the lane 265 `-04` resume appendix above and supersedes §7 only where §7 and its 2026-12-18 verification refresh predate the lane 265 receipt and the lane 292 standalone gate; §7's journey-to-evidence table, allowed/denied roles, data round-trip statement, and earlier counts keep their recorded scope and lanes, and no locked number in §7 may be quoted without its lane and SHA. Submission for review is not certification and not release authorization (§3 `-05`): anything marked incomplete, TBD, unproven or pending below is incomplete/TBD/unproven/pending for the reviewer. Queue at assembly (read, not edited): `P05-PROJECTS-01` done, `-02` review (integrated), `-03` review (integrated), `-04` review, `-05` review (integrated).

### `-02`/`-03`/`-04` verdicts packed (recorded evidence only)

| Task | Recorded verdict | Lane / commit pointers |
| --- | --- | --- |
| `-02` Standalone use | Review, integrated (queue). Standalone fail-closed gate + context stamps committed; lane 292 executed the launcher `projects` tests → 6 passed, 0 failed, including `gate_requires_a_live_context_and_open_carries_the_four_stamps` and `standalone_mount_bootstraps_and_gates_before_any_projects_fetch`. Standalone wiring mounts 11 of 13 screens per §7 refresh. No live standalone drive PASS is recorded: lane 265 browser legs are TBD (below). | `13fff9cc9f`; `.scratch/dev/ember-native/lane292/REPORT.md`; §7 refresh |
| `-03` Open in ERPX (Shell integration) | Review, integrated (queue). Shell wiring (`ProjectsPanel`, seven screens behind typed Project-ID lookups) recorded WIRED 7/13 at HEAD per §7 refresh, superseding §7's earlier Home+List claim. No live Shell drive PASS is recorded for Projects, and `erpx-ui` `projects_active` test execution stays PENDING per §7 refresh; neither is upgraded by this pack. | §7 refresh (2026-12-18); `platform/ui/src/foundation.rs` |
| `-04` Verify correctness | **INCOMPLETE — no verdict in either direction (lane 265).** Staged correctly (binary receipt `d507488e…` usage-verified, first-admin succeeded after quoting the harness env file, seeds applied in one transaction) but terminated before the supervised legs ran: per-leg verdicts TBD (compose up server+jobs, health verify, stamped probe, browser drive, denied leg, teardown), supervisor log ends at forwarder spawn. **Re-drive still owed** (resume-2 lane, queued after the HEAD `production-api` rebuild following the finance duplicate-fix landing). | `.scratch/dev/ember-native/lane265/REPORT.md`; lane 265 appendix above |

Supporting crate evidence already recorded in §7 refresh (not re-run in this lane, counts bound to their lane/SHA): lib tests 105 passed / 0 failed and `rendered_tests` 16 passed / 0 failed in latest executed runs (`IMPL-PROJECTS-JOURNEY-55`), both predating latest pushed projects commit `0f02aa8c00`; `screen_tests` last green 116 passed / 0 failed (`IMPL-PROJECTS-JOURNEY5-39`), latest executed 114 passed / 2 failed (`IMPL-PROJECTS-JOURNEY-55`) — PENDING green rerun at HEAD per §7 refresh. No Projects count at HEAD is claimed here.

### Known residuals (not closed by this pack)

1. **Re-drive still owed — `-04` has no verdict.** Lane 265 legs are TBD and the resume-2 re-drive remains queued after the HEAD `production-api` rebuild (lane 265 appendix above). Until it runs, no live standalone/Shell, stamped-probe or denied-leg verdict exists for Projects in either direction, and this pack claims none.
2. **Tier-2 acceptance stays at the P08 gate per the two-tier policy.** This pack does not claim tier-2 done. Per §3 `-05`, readiness and approval status are recorded separately and release authorization is never inferred from submission.
3. **Still pending from the §7 refresh, not superseded:** `screen_tests` green rerun at HEAD, full-crate rerun at HEAD, live PostgreSQL round-trip (`projects_live_round_trip_postgres`, never executed, 0 run), `erpx-projects-server` lib tests (latest executed run did not compile), and `erpx-ui` `projects_active` execution. Carve-out: launcher `projects` execution is no longer pending — lane 292 ran it green (6 passed, above).
4. **Candidate-binary rerun owed.** Lane 265 reused the volume binary receipt `d507488e…` with no lane-265 rebuild; the §3 `-05` rerun of the `-04` round-trip suite on the release candidate binary against a restored backup has not been run.
5. **Journey gaps from §7 stay open:** J01–J08 and J12/J14–J17 absent remainders; J09/J10/J11/J13 partial (slice) at recording-transport level; launcher boundary segment correctly excluded (P05-APPS). No journey without allowed+denied evidence is waived (§3 `-05`).

### Recommendation: go / no-go for release review

**GO to release review of this submission pack. NO-GO for release of the Projects product, for route retirement, and for any certification claim.**

Grounds, strictly from the records above: `-02` gate execution is green and committed (`13fff9cc9f`, lane 292) and `-03` wiring is recorded integrated — enough to submit the pack for release review. `-04` is incomplete with every live leg TBD (lane 265), tier-2 acceptance is held at the P08 gate, the §7 refresh pendings in residual 3 and the owed candidate-binary rerun in residual 4 keep Projects itself out of release and keep every legacy Projects route retained (§4). Reviewer next action: run the owed lane 265 resume-2 re-drive first, then the pending executions in residual 3 and the §3 `-05` rerun on the candidate binary against a restored backup, before any readiness status changes.

#### Rebuilt-bundle browser drive (lane 537, 2026-12-21)

Lane 537 drove Projects on the lane 524 bundles: Shell + standalone home/list/detail PASS (`GET /projects` + detail `200`, 6 rows), handoffs PASS via gateway (lane 512 registration live in-browser), signed-out denied, 0 pageerrors. One defect D1: `GET /projects/{id}/members` `404` (absent gateway entry; PDA owner + port caller exist) — lane 552 registering. `-04` witnessed: live allowed reads (home/list/detail/handoffs) + signed-out denied. Writes/replay, J12–J17, denied matrix, Blitz/widths remain owed. Evidence: `.scratch/dev/ember-native/lane537/REPORT.md`.

#### Write round-trips (lane 584, 2026-12-21)

Lane 584 proved first live Projects writes: browser work-log create + same-key replay PASS (no duplicate), milestone transition PASS, members roster PASS; PDA-direct project create/edit/replay/stale and milestone create PASS on identical bodies. Browser project create/save and milestone create FAIL typed `404` — gateway lacks `POST projects`, `POST projects/{id}`, `POST projects/{id}/milestones` (and cost GETs; lane 587 registering). Handoff prepare blocked-by-data (owner-only roster). Evidence: `.scratch/dev/ember-native/lane584/REPORT.md`.

#### Task-creation evidence (`bce6776cbd`, tested as WIP before commit)

`bce6776cbd` tested as WIP before commit: Projects UI 392/392 (198 lib, 59 rendered, 135 screen); server `project_task_creation` 7; `operations::staff_work_tests` 13 and `project_task_creation::tests` 3; real leased `projects_live_task_creation_workspace_authorized_and_denied_gates` 1 passed; `private-development-api` check passed with warnings. List/command purchase enforcement, live edit-detail options, and browser verification remain pending. This append adds scoped evidence only; it changes no status and replaces no historical record.

## Evidence refresh (2026-12-28, docs-only delta, no acceptance claim)

This append records the Projects slices of
`aaec9c18066c66bc2458687518186a476052c8e4` "Connect scoped Dioxus
workforce and field-service routes [skip ci]" (parent
`c834e8d6fb8731ee5a8f82f76aeadb787c7990e3`; foundation projects
entry/panel routing),
`a8c28f2b7184b484dab5797ab4d354156b20542f` "Guard project assignments
and refresh stale support ticket actions [skip ci]" (2 files, +186/-5;
here `products/projects/ui/src/screens.rs` assign gate), and
`4f1cf9ac4bbb494a8461eb26387a900bf5546f32` "Guard task unassignment
and discard stale ticket assignees on reload [skip ci]" (3 files,
+99/-5; parent `c08596728b9090038d4f1beb07ef725e8209862d`; here
projects screens/tests). It changes no earlier verdict or residual
above, ticks no gate, and claims no end-to-end migration. This lane
ran no build/test; counts below are as recorded for those commits.

- Routing + fixture fix: the consolidated `erpx-ui` run was
  91 passed / 1 failed; the sole failure,
  `projects_entry_milestones_members_graph_open_typed_screens_in_the_matching_workspace`,
  expected the encoded segment `%6demebers` (= `memebers`, misspelled)
  to open `Members("p1")`. The fixture was corrected test-only
  (`%6dembers` positive; the misspelling moved to the `Unavailable`
  loop, production bytes unchanged) and the single exact test passed
  (1/1). The consolidated 92-test set was NOT rerun after that fix,
  so no 92/92 claim is made; that one rerun remains owed here.
- Assign gate (`a8c28f2b71`, STATIC + executed): `assignable_package`
  accepts only `planned`/`in_progress`; `assign_task_draft` rejects
  completed/cancelled ("Reopen the milestone before assigning tasks to
  it.") and any other state ("Reload the work breakdown and try
  again.") before task/reason/key checks and before any request;
  `TaskAssign` disables fields and shows the package-state status
  line. Recorded slices: projects lib 4/4, screen 3/3, rendered 1/1.
- Unassign gate (landed in `4f1cf9ac4b`, STATIC + executed): at the
  `a8c28f2b71` pin no client package-state gate for Unassign existed
  and a terminal-package draft was sent to the server
  `PROJECT_PACKAGE_TERMINAL` denial; that historic limitation is now
  superseded. `unassign_task_draft` gates on `assignable_package`
  (`planned`/`in_progress` only) and rejects terminal packages
  ("Reopen the milestone before removing tasks from it.") before any
  request, and the unassign panel blocks on the same gate. The
  screens and screen-tests sections landed together as the
  `4f1cf9ac4b` tree. Recorded slices on that merged pair: lib 5/5,
  screen 8/8 (the first screen run failed to compile before the
  tests-only section landed; the rerun on the merged pair passed, and
  the same 8 screen selectors passed again in a later focused
  re-verification), rendered 1/1, plus
  `cargo check -p erpx-projects-product-ui` rc0.
- Counts reconciliation (attempts, not unique tests): 192 UI passes
  across the focused attempts behind `aaec9c1806`/`a8c28f2b71`
  (25 launcher-bin + 35 launcher-service-bin + 91 ui-lib + 40 recruit
  + 1 projects exact rerun), plus 14 additional passes recorded for
  `a8c28f2b71`, plus 20 focused passes recorded for the
  `4f1cf9ac4b` pair (selector sets overlap; attempts are not summed
  into a unique-test total).

Remaining work (all gates above stay as written): disposable-DB
assign/unassign round trips were not run (planned persist + reload,
terminal package sends no POST while direct HTTP still server-denies).
Beyond the named selectors above, no broader product-target pass is
claimed here. Deferred to stable architecture at late P08 (explicit
deferred register): exhaustive browser/platform-parity proof and the
candidate-binary rerun. Recommendation unchanged: GO to release
review of these slices only; NO-GO for release of Projects, route
retirement, or any certification claim.
