# Projects product

Foundation product doc for P05-PROJECTS on `codex/erpx-dioxus-foundation`. This file was created in this lane (no prior `docs/products/projects.md` existed in this checkout); §§1–6 are a compact summary of the authoritative scope record in [p05-projects.md](../status/foundation/delivery/p05-projects.md), refreshed against live code. §7 is the acceptance-evidence refresh and may only claim legs that were actually executed — see its snapshot stamp.

Queue state read from [queue.json](../status/foundation/queue.json) at writing: `P05-PROJECTS-01` done, `P05-PROJECTS-02` review, `P05-PROJECTS-03` review, `P05-PROJECTS-04` done, `P05-PROJECTS-05` review. Nothing in this doc changes queue state; the lead owns the queue.

## 1. Family-to-owner mapping (live)

| Layer | Live path | Role |
| --- | --- | --- |
| Dioxus crate | `products/projects/ui/` (`erpx-projects-product-ui`) | `port.rs` (`ProjectsPort`, `HttpProjectsPort`), `screens.rs` (12 public screens), `tests/screen_tests.rs`, `tests/rendered_tests.rs` |
| Standalone host | `apps/launcher/src/projects.rs` (`ProjectsStandalone`), dispatched in `apps/launcher/src/main.rs` on `ERPX_STANDALONE_PRODUCT=projects` | 11-tab host over `HttpProjectsPort` + `erpx_ui::live_transport()` |
| Shell host | `platform/ui/src/foundation.rs` (`ProjectsPanel`, `live_projects_port()`, `projects_active()`) | Shared-workplace panel, 7 screens |
| Server owner | `modules/projects/server/` (`erpx-projects-server`) | Application + HTTP adapters the port posts/gets to |
| Composition | `platform/composition/src/projects.rs`, `project_read.rs` | Native read/write assembly behind `/api/v1/holdings/{holding_slug}/projects/...` |
| Legacy UI (retained) | `apps/projects/`, `modules/projects/ui/`, workplace presenters | Must keep working until a journey's replacement is proven (delivery doc §4) |

## 2. Journeys J01–J17 (summary)

Full inventory with intent case IDs is in the delivery doc §2. In short: J01 sign-in, J02–J06 entry/launch/work-role/account-continue, J07–J08 layout shells, J09 workspace home, J10 projects list, J11 project detail (full page + `@record` drawer), J12 record at requested `[recordSection]`, J13 WBS detail, J14 blank new-task form, J15 project settings, J16–J17 workers settings (+ detail). The launcher `projects-routines/{routines,operations,tasks}` segment is P05-APPS boundary, not PROJECTS. Known source gaps from discovery stand: intents cover reads only (writes derive from the catalogue + owner code), J15 settings re-exports the workers page in legacy, and four duplicate `lane_projects` trace rows remain unreconciled.

## 3. Standalone use (P05-PROJECTS-02)

One Dioxus business UI must serve standalone and Shell. Standalone entry is `ProjectsStandalone`: `HttpProjectsPort` from `select::stand("PROJECTS")`/`select::context("PROJECTS")`, 11 tabs (Home, Projects, Project record, Milestones, Members, Work breakdown, Actuals, Graph, Handoffs, Structure, Attachments). Record-like tabs open by typed Project ID lookup (Open button or Enter, trimmed, ≤100 chars, no spaces/slashes/control chars). Deep links resolve at startup from the current route or `ERPX_PROJECTS_*_ID` settings: `/projects/{slug}/{record|milestones|members|wbs|actuals|graph|handoffs|structure|attachments}/{id}` and legacy `/holdings/{slug}/projects-routines/projects/{id}` (+ `/wbs`, `/overview` → record, `/structure`, `/handoff` → handoffs, `/documents` → attachments); unscoped or malformed record links fail closed to a “Record link unavailable” card (`Entry::Unavailable`).

## 4. Open in ERPX / Shell (P05-PROJECTS-03)

`ProjectsPanel` is offered only when `projects_active` sees area `projects` plus a `projects` section or entitlement tile. It renders 7 screens (Home, Projects, Record, Milestones, Members, Work breakdown, Actuals): Home/Projects directly, the other five behind the same typed-ID lookup. There is no Graph, Handoffs, Structure, Attachments, or Workers screen in the Shell, and no deep-link/section entry — the panel state is local signals only.

## 5. Verify correctness (P05-PROJECTS-04)

Queue status `done` (lead-owned; not re-judged here). The crate-level correctness evidence it rests on is the screen/rendered/lib suites (§7): recording-transport HTTP tests per command family (validate-before-request, forbidden/conflict-never-succeeds, result-unknown retry with the same idempotency key), mock-port journey flows, draft builders, and VDOM-rendered tests for 7 screens. Live correctness (real gateway + PostgreSQL round trips per capability) is tracked in §7 and is not closed by recording-level suites.

## 6. Submit for release review (P05-PROJECTS-05)

Submission packages `-02`–`-04` evidence per product; it is not certification and not release authorization. No TypeScript consumer in delivery-doc §4 may retire until its journey has a proven Dioxus replacement with allowed+denied and independent re-read evidence. The recommendation below (§7.4) is **NO-GO for certification, release, and TS retirement**; the slice is suitable only as a reviewed pattern.

## 7. Acceptance evidence (refreshed 2026-12-18)

### 7.0 Snapshot and executed counts

Snapshot: branch `codex/erpx-dioxus-foundation`, HEAD `684edb2193de870fc5778726900de2f34a56d518` at writing (2026-12-18 12:29 +07:00). The checkout is shared with the active fleet: HEAD and the projects paths (`products/projects/ui/src/port.rs` 7100 lines, `screens.rs` 9841 lines, `apps/launcher/src/projects.rs` 743 lines, `platform/ui/src/foundation.rs` 12456 lines) are uncommitted working-tree modifications that moved during this lane (the port grew 30 → 37 methods and a `ProjectWorkers` screen landed mid-lane). Counts below name the run that actually executed; file-shape claims are as read in this snapshot. Evidence therefore covers the working tree, not a committed candidate, until the lead lands these paths.

All cargo ran in the Foundation container only (context `colima-erpx-foundation`, `ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1`, `docker-compose -f .devcontainer/foundation/compose.yaml exec -T workspace`, `/workspace/erpx`, `ERPX_BUN_BIN=/usr/local/bin/bun`, `CARGO_BUILD_JOBS=1`, cargo/rustc 1.99.1). No cargo ran on the host.

| Leg | Executed in this lane | Result |
| --- | --- | --- |
| `screen_tests` (`cargo test --locked -p erpx-projects-product-ui`, first container run) | Yes | **116 passed; 0 failed; 0 ignored** (verbatim suite line: `test result: ok. 116 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out`) |
| Lib tests (`port.rs` + `screens.rs` `#[cfg(test)]`) and `rendered_tests` (16 tests) | First run: executed but suite lines cut by `tail -n 60`. Filtered re-run then reached a terminal state in this lane | **Compile-failed, not passed**: re-run terminal line `error[E0382]: use of moved value: draft_view` in the worker-create panel (`products/projects/ui/src/screens.rs`, `WorkerCreate`, `draft_view` cloned at line 5796, used at line 6004) — the tree moved mid-lane (worker-startup landing) and the snapshot at re-run time does not compile. No lib/rendered pass count is claimed. File annotation counts at snapshot (not execution): lib 88 `#[test]` (59 port + 29 screens), rendered 16 `#[test]` |
| Launcher host tests (`cargo test --locked -p erpx-launcher projects::tests`) | Queued in the same container batch at writing (4 tests in `apps/launcher/src/projects.rs`: screen keys/labels, lookup ID rules, entry-link opens, entry fail-closed) | **Not executed yet — not claimed** |
| Shell host tests (`cargo test --locked -p erpx-ui projects`) | Queued in the same batch at writing (targets `projects_active_requires_the_projects_area_and_an_entitlement`, `projects_active_holds_for_a_permission_tile_without_a_server_section`, `projects_id_trims_and_rejects_empty_and_long`) | **Not executed yet — not claimed** |
| Live DB round-trip (`projects_live_round_trip_postgres`) | Queued in the same batch with `ERPX_TEST_ADMIN_URL=postgresql://erpx_test_admin@127.0.0.1:5432/postgres` (the fleet's container form) | **Not executed yet — not claimed** (see §7.1) |

Live-code inventory at snapshot:

- `ProjectsPort` has **37 methods**. `HttpProjectsPort` implements **36**; only `search_projects` rides the trait default (trim/control/length validation, then `list_projects` + `filter_projects`). The 16-method slice in the previous §7 is superseded: reads now include graph and worker-startup (`get_worker_startup`, `list_worker_accounts`, `list_worker_people`); writes now include handoffs (`prepare_handoff`, `decide_handoff`), structure (`assign_task`, `unassign_task`, `link_actual`), attachments (`list_attachment_sets`, `bind_attachment`, `create_attachment_set`, `reserve_attachment_file`, `complete_attachment_upload`, `get_attachment_upload_status`), and worker placements (`prepare_worker`, `preview_worker_placement`, `submit_worker_placement`, `cancel_worker_placement`).
- **12 public screens** in `screens.rs`: `ProjectsHome`, `ProjectList`, `ProjectRecord`, `MilestoneList`, `ProjectMembers`, `WbsRecord`, `ProjectGraphRecord`, `ProjectActuals`, `ProjectHandoffs`, `ProjectStructure`, `ProjectAttachments`, `ProjectWorkers`. `ProjectList` now has a real search box (submit/clear, “No projects match your search”).
- Test doubles: `screen_tests` `Mock` implements 21 methods (all except `search_projects` default, `list_members`, `save_project`, `transition_milestone`, `create_milestone`, `revise_milestone`, `save_work_log`, `decide_work_log`, `decide_cost`, and the 7 worker methods — those writes are covered at HTTP recording level, worker methods nowhere in screen/rendered tests). `rendered_tests` `Fake` implements 8 reads only. Rendered (VDOM) tests cover 7 screens — Home, List, Record, Milestones, Members, Wbs, Actuals — in found/empty/denied/unauthorized/not-found states; there are no rendered tests for Graph, Handoffs, Structure, Attachments, or Workers, and no rendered click/submit interaction tests (the harness rebuilds and settles the VDOM, then asserts texts/tags).
- Status mapping is unchanged and code-aware: 401 → `Unauthorized`; 403 → `Forbidden(server message)`; 404 + `PROJECT_NOT_FOUND`/`PROJECT_MILESTONE_NOT_FOUND` → `NotFound` (detail reads → `Ok(None)`); other 404 → `Unavailable`; 409 → `Conflict`; 400/422 → `Invalid`. Local validation fails before any transport call.

### 7.1 P05-PROJECTS-02 — Standalone use

- **Screen/rendered tests actually executed:** `screen_tests` **116 passed / 0 failed** (first container run, verbatim line in §7.0). That run also compiled the lib and rendered targets, but their suite lines were cut by `tail`; the follow-up re-run captured no counts because the then-current tree failed to compile (`E0382 draft_view`, §7.0). Rendered evidence in files: 16 `#[test]` covering 7 of 12 screens (found/empty/denied/unauthorized/not-found; 8-read `Fake`). Neither the 116 nor the 16 may be read as covering `ProjectWorkers` (zero worker references in either test file) or rendered Graph/Handoffs/Structure/Attachments.
- **Live DB round-trip status:** **Not executed in this lane.** The registered live test `projects_live_round_trip_postgres` (`platform/composition/Cargo.toml`, `existing-business`, file `tests/integration/projects/rust-projects-live-round-trip-postgres.test.rs`) covers, by reading it: HTTP create with idempotency replay → edit with `expectedVersion` → GET re-read → list → direct SQL re-read of `staff_projects`/`staff_project_members`/`command_receipts` → denied-role create/edit (403, no partial write, no receipts) → read still allowed. It exercises only project save/read; milestone, WBS, actuals, handoff, attachment, structure, graph, and worker legs have no live witness in that file. The test was queued in this lane's container batch with the fleet's `ERPX_TEST_ADMIN_URL=postgresql://erpx_test_admin@127.0.0.1:5432/postgres` form; until its terminal result lands it must be treated as unproven (the harness silently skips when the URL is absent, so a future claim must quote the non-skip run). Note the queued batch also depends on the projects-ui crate compiling for its launcher/Shell legs, which the `E0382` currently blocks; the composition live test does not depend on that crate.
- **Shell parity status (for `-02` standalone):** standalone wires 11 of 12 screens (all but `ProjectWorkers`) plus startup deep links (route/`ERPX_PROJECTS_*_ID`, legacy `/holdings/{slug}/projects-routines/projects/...` with `wbs`/`overview`/`structure`/`handoff`/`documents` sections, fail-closed `Entry::Unavailable`). Parity with Shell is therefore partial by host, detailed in §7.2.
- **Exact remaining gap for `-02`:** (1) current tree does not compile (`E0382 draft_view` in `WorkerCreate`) — owning lane must fix before any count beyond the first run's 116 is claimable, then re-run lib + rendered + screen on one snapshot; (2) `ProjectWorkers` is unwired in the standalone host (no tab, no deep link) and has no screen/rendered tests (`Mock` lacks all 7 worker methods); (3) no live DB round-trip executed for any write (milestone create/transition/revise, work-log save/decide, cost create/decide, handoff prepare/decide, structure assign/unassign/link, attachment stage/bind/upload, worker placement); (4) J01–J08 entry/sign-in/layout, J12 `[recordSection]` routing beyond the launcher's fixed section map, J14 blank new-task form (no task screen; `assign_task` is structure assignment, not the Work Projection task editor), and J15 settings remain absent; (5) editor panels render for any viewer and fail closed server-side — client-side role/purpose hiding is unproven as rendered.

### 7.2 P05-PROJECTS-03 — Open in ERPX (Shell)

- **Screen/rendered tests actually executed:** none in this lane yet. The crate suites above exercise the shared screens, not the Shell host. Shell-host tests (`projects_active_*`, `projects_id_*` in `platform/ui/src/foundation.rs`) and launcher host tests (`projects::tests::*` in `apps/launcher/src/projects.rs`) were queued in this lane's container batch; both crates depend on `erpx-projects-product-ui`, so the `E0382` compile failure blocks them until the owning lane fixes the worker panel. They are recorded here as **not executed**, not passed.
- **Live DB round-trip status:** **Not executed in this lane** (same queued `projects_live_round_trip_postgres`; §7.1). No Shell-launched, window-context, or detached-window round trip has been executed by this lane at any level.
- **Shell parity status:** `ProjectsPanel` (`platform/ui/src/foundation.rs`, `projects_active` gate at line 447, panel at line ~4350) renders **7 of 12** screens — Home, Projects, Record, Milestones, Members, Wbs, Actuals — with typed-ID lookup (`projects_id`: trimmed, non-empty, ≤100 chars). Missing in Shell: `ProjectGraphRecord`, `ProjectHandoffs`, `ProjectStructure`, `ProjectAttachments`, `ProjectWorkers`. No deep-link entry exists in the Shell (no route/`project_link_of` consumption in `foundation.rs` Projects code; panel state is local signals), so legacy `/holdings/{slug}/projects-routines/projects/{id}` links, `@record` drawer, and `[recordSection]` forms do not resolve inside the Shell. Standalone has the deep-link resolver; Shell does not — parity is exactly those four (five with Workers) screens plus link entry.
- **Exact remaining gap for `-03`:** (1) wire Graph/Handoffs/Structure/Attachments/Workers into `ProjectsPanel` (or record a lead decision excluding them); (2) add Shell deep-link/section entry consuming the same link map as the standalone host, fail-closed on unscoped links; (3) execute the queued `erpx-ui` projects tests and launcher tests on a compiling snapshot and record their counts here; (4) execute one live allowed + one denied Shell-path round trip (launch context → open record → mutate → reopen shows persisted state; second-window context never leaks first — proven only at recording level by `http_second_window_context_never_leaks_first_window`); (5) Tiles/Inbox start-page and role-denied deep-link behavior remain unproven (no live signed-in/denied/wrong-holding run in this lane).

### 7.3 P05-PROJECTS-05 — Release review submission

**Journey verdicts at snapshot** (port/screen existence from live code; “executed” only where §7.0 says so):

| Journey | Verdict | Note |
| --- | --- | --- |
| J01 sign-in; J02–J06 entry/launch/work-role/continue; J07–J08 shells | Absent remainder | No sign-in/entry/layout screen in the crate; 401 shows sign-in-required text only |
| J09 home | Partial (slice) | `ProjectsHome` + writes; rendered found-state exists in files (execution unclaimed, §7.0) |
| J10 list | Partial (slice) | Search box + `search_projects` now exist (supersedes old §7 “no query input”); purchase-gated editor visibility and `people.manage`+`organization.manage` worker-prep prompt still absent as client gating |
| J11 detail | Partial (slice) | `ProjectRecord` + members read; standalone-only via lookup/deep link, Shell via typed ID (7-screen panel) |
| J12 requested section | Partial (slice, standalone only) | Launcher maps fixed legacy sections (`wbs`/`overview`/`structure`/`handoff`/`documents`); no general `[recordSection]`/`@record` routing in Shell |
| J13 WBS detail | Partial (slice) | `WbsRecord`/`MilestoneList`; hierarchical structure/packages live in `ProjectStructure` (standalone tab only, no rendered test) |
| J14 blank new-task form | Absent remainder | No task-creation screen; Work Projection editor not consumed (`assign_task` ≠ J14) |
| J15 project settings | Absent remainder | No settings screen; collapse decision still open |
| J16–J17 workers settings | Partial (crate only) | `ProjectWorkers` + 7 worker port methods + HTTP impl exist; unwired in both hosts, zero screen/rendered tests, tree currently fails to compile in this panel (`E0382`) |
| Catalogue: handoffs / attachments / graph | Partial (crate + standalone) | Port, HTTP, screens, and standalone tabs exist; no Shell wiring, no rendered tests, no live witness |

**Data round-trip statement:** proven at recording/mock level only (116 executed screen tests): request shapes, context/idempotency headers, strict parse/receipt rejection, validate-before-request, same-key retry, denied/conflict-never-succeeds per family. Not proven by any executed leg in this lane: any read or write against the real gateway/PostgreSQL, re-read-after-write, denial-leaves-no-partial-write live, idempotent replay against the server, exact money/minute equality on real rows, or rendered interaction (focus/keyboard/motion/control state). The queued live test would cover only project save/read (§7.1).

**Server/port gaps (unchanged, verified at snapshot):** generic `NOT_FOUND` still emitted for scope/target failures at `platform/composition/src/projects.rs:132-133`, `platform/composition/src/project_read.rs:61-62`, and `modules/projects/server/src/adapters/project_read_http.rs:69` (client surfaces it honestly as `Unavailable`, indistinguishable from outage); `project_read_http.rs` module doc (lines 5–6) still claims the point read merges member roster + Operations task list while the wired backend returns the bare row. Server messages render verbatim via `error_line`. Milestone `owner_name: null` → empty owner remains the one lenient parse.

### 7.4 Recommendation

**NO-GO for certification of the PROJECTS family, for release, and for retirement of any TypeScript consumer. GO only for release review of the pattern slice as a pattern.**

What the executed evidence supports: on one earlier snapshot the crate's `screen_tests` passed **116/116** (recording-transport + mock level), and live code now shows a 37-method port with 36 HTTP implementations, 12 screens, standalone deep links, and a 7-screen Shell panel. What blocks anything stronger, exactly: the current tree does not compile (`E0382 draft_view` — re-run lib/rendered/launcher/Shell counts therefore unexecuted/unclaimed); no live DB round trip has been executed in this lane; Shell parity lacks Graph/Handoffs/Structure/Attachments/Workers and all deep-link entry; J01–J08, J14, and J15 remain absent; worker-startup is crate-only with no host wiring or screen tests. Queue tasks `-02`, `-03`, and `-05` stay in `review`; this refresh changes no queue state and waives nothing.

Evidence commands (container form; replace the queued legs' filters as needed):

```bash
DOCKER_CONTEXT=colima-erpx-foundation ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1 \
docker-compose -f .devcontainer/foundation/compose.yaml exec -T workspace \
bash -c 'export ERPX_BUN_BIN=/usr/local/bin/bun CARGO_BUILD_JOBS=1 ERPX_TEST_ADMIN_URL=postgresql://erpx_test_admin@127.0.0.1:5432/postgres; \
cargo test --locked -p erpx-projects-product-ui; \
cargo test --locked -p erpx-launcher projects::tests; \
cargo test --locked -p erpx-ui projects; \
cargo test --locked -p erpx-platform-composition --test projects_live_round_trip_postgres -- --nocapture'
```

Re-run discipline: capture full suite lines (no `tail` truncation), confirm the live harness did not take its silent-skip path, and update §7.0–§7.2 counts from that single compiling snapshot.
