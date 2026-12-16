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
