# Queue review audit — evidence on disk vs `review` tasks

Worker evidence lane. No queue, code, or manifest was edited by this lane.
This file is the only file written.

## Scope and method

Source of truth read first: `GOAL.md`, `AGENTS.md`, and
`docs/status/foundation/queue.json` (version 1.5, baseline
`d1f9fee6ee1be2b888a6421271c0c0aa555f23da`, 141 tasks).

Queue counts at audit time: 60 `done`, 66 `review`, 7 `in_progress`,
6 `planned`, 1 `blocked` (`P03-QUALITY`), 1 `waived`. This audit covers
exactly the 66 tasks whose status is `review`: 10 non-P05 tasks,
18 × `P05-<family>-02`, 18 × `P05-<family>-03`, 2 × `P05-<family>-04`
(APPS and POS; the other 16 `-04` tasks are already `done`), and
18 × `P05-<family>-05`.

For each review task the audit checked, in order:

1. The `evidence` pointer in `queue.json`, resolved under
   `docs/status/foundation/`. All 66 pointers are non-null and every
   pointed file exists on disk (27 distinct files).
2. The pointed file's own content: does it prove the task gate in its
   title and in the `GOAL.md` delivery-sequence row, or does it record
   the gate as open, blocked, red, or NO-GO?
3. Companion files in `docs/status/foundation/delivery/` that the queue
   does not point to (mostly `*-evidence.md`), where they confirm or
   contradict the pointed file.

Verdict vocabulary:

- `PROVES` — the file proves every gate for the task at its bound SHA.
- `INSUFFICIENT` — the file proves a partial slice (usually code-read or
  recording-transport/fixture tests) but a named gate remains unproven,
  and the file does not claim otherwise.
- `FAILS` — the file itself records the gate as unmet: blocked, absent,
  a red suite, a fail-closed mount, or an explicit NO-GO recommendation.

No cargo command was run by this lane. Repository reads ran in the
Foundation container
(`DOCKER_CONTEXT=colima-erpx-foundation`,
`ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1`,
`docker-compose -f .devcontainer/foundation/compose.yaml exec -T workspace`
in `/workspace/erpx`, `ERPX_BUN_BIN=/usr/local/bin/bun`,
`CARGO_BUILD_JOBS=1`); remaining reads used the workspace file tools.
Audit HEAD is `0307efa8e75db2595bd1061f847e0360ff0873e2` on
`codex/erpx-dioxus-foundation` with a dirty tree (57 `git status`
entries). Almost every evidence file binds to an older dirty-tree
snapshot (`6777bc0fd5…`, or `4832027a36` for CRM/IT submissions), so
even a green result inside a file is not a clean-candidate receipt at
the audit HEAD. That binding gap is cross-cutting and is not repeated
in every row.

## Cross-cutting findings

1. **Queue pointers lag the evidence.** Three review areas point at a
   planning/discovery document while the actual verification sits in an
   unpointed companion: `P03-RENDER` points at `delivery/p03.md`
   (verification in `delivery/p03-render-evidence.md`);
   `P04-SHELL` and `P04-READY` both point at
   `delivery/p04-shell-convergence.md`, a discovery/decision document
   that states it "decides nothing" (`p04-shell-convergence.md:3`),
   while verification sits in `delivery/p04-shell-evidence.md` and
   `delivery/p04-ready-evidence.md`. The same pattern holds for
   `P07-MENU`, `P07-BILL`, `P07-ENT`, `P08-MATRIX`, and `P08-NOTES`:
   the pointed main document is accompanied by a `*-evidence.md`
   companion the queue never references.
2. **Discovery documents are not proof.** `p04-shell-convergence.md`
   §2 counts 3 covered / 4 partial / 7 absent journeys at an audited
   HEAD of `0b404a4957` (`p04-shell-convergence.md:64`) and its §5 is a
   lead decision (Option C), not a test receipt. Citing it for both
   `P04-SHELL` and `P04-READY` proves neither.
3. **Stale snapshots inside evidence files.** `p08-matrix.md` §3
   queue totals (`p08-matrix.md:108`) and `p08-notes.md` inventory
   (`p08-notes.md:3`, `:5`, still calling `P08-NOTES` itself `planned`)
   predate the current queue and are superseded by their companions.
   `p03-render-evidence.md` ends with two pending appendices
   (`dx` re-run and wasm32 check, `p03-render-evidence.md:138`).
4. **P05 shares one file per family.** Each `delivery/p05-<family>.md`
   carries `-01` scope (done), `-02`/`-03` scope text in §3, and the
   refreshed §7 release-review submission that doubles as the evidence
   for `-02`, `-03`, and `-05`. §§1–6 still describe the world as
   "all planned" (for example `p05-finance.md:127`); only §7 describes
   the current slice. The §3 `-05` rule quoted throughout §7 is the
   operative gate: a journey without live allowed+denied evidence, or
   a write without a live round trip, stays open.
5. **The 16 `done` `-04` tasks are slice-scoped.** Their lead
   acceptance updates (for example `p05-people.md:987`,
   `p05-finance.md:291`, `p05-it.md:168`) mark correctness done "for
   the implemented slice" at port/screen level and explicitly carry
   the live round trip into `-05`. They are context for the `-05`
   rows below, not re-audited here.

## Non-P05 review tasks (10)

| Task | Queue evidence file | Verdict | First missing proof |
| --- | --- | --- | --- |
| `P03-RENDER` | `delivery/p03.md` §P03-RENDER (`p03.md:41`) | `INSUFFICIENT` | Executed screen-reader, native macOS keyboard-focus, and long-session run. The pointed file leaves exactly this bullet unchecked (`p03.md:54`: GUI not launched, headless keyboard beyond the DOM click not performed). Companion `p03-render-evidence.md` marks criteria 2, 3, 4, 10, 11 `UNVERIFIED (re-run)` and criterion 11 open (`p03-render-evidence.md:132`); its `dx`/wasm32 re-run appendices are still pending (`p03-render-evidence.md:138`). Code, unit tests, and the recorded 2026-12-16 browser matrix are the proven part. |
| `P04-SHELL` | `delivery/p04-shell-convergence.md` | `INSUFFICIENT` | Real-build receipts: gateway-mounted bundle load and the role/width/surface matrix (`p04-shell-realbuild.md` rows 7, 8, 19, 22), plus an `erpx-ui` suite run on a committed tree. The pointed file is a decision record (`p04-shell-convergence.md:3`, `:101`), dated at `0b404a4957`. Companion `p04-shell-evidence.md:5` proves code and `erpx-client` pins, records the `erpx-ui` suite blocked before any test ran (`p04-shell-evidence.md:64`), the unused `?tiles=1` parse (`p04-shell-evidence.md:47`), and the open real-build cells (`p04-shell-evidence.md:70`). |
| `P04-LOCAL` | `delivery/p04-local.md` | `FAILS` (full title) | A live clean-Mac installer run with `--load`, a signed-in save/quit/relaunch/reopen round trip, a loopback web bundle served from Local, physical second-device LAN sign-in, and schema-mismatch/upgrade recovery — the file's own still-open list (`p04-local.md:125`). Proven part is a disposable loopback C9 run (`p04-local.md:112`); criteria C9, C10, C11 remain partial (`p04-local.md:127`) and the audit body claims no mode exercised (`p04-local.md:3`). Companion `p04-local-g2.md` is a spec, not an exercised-mode receipt. |
| `P04-READY` | `delivery/p04-shell-convergence.md` | `FAILS` | A compiling `erpx-platform-composition` on the candidate tree, then the C4–C11 receipts. Companion `p04-ready-evidence.md:5` verdict at its bound SHA: 2 PASS, 1 FAIL (C10 web-from-Local leg code-absent, `p04-ready-evidence.md:44`), 8 UNVERIFIED; first unmet gate is the composition compile failure (`p04-ready-evidence.md:71`). That receipt is bound to `6777bc0fd5` on a dirty tree; no clean-candidate re-run exists in either file, and this audit ran no cargo to replace it. |
| `P06-RETRY` | `delivery/p06-retry.md` | `FAILS` (cross-server leg) | The `P06-LINK` G6 wire (pair-scoped TLS transport, command ID + payload hash before send, destination receipt, source lookup after restart) and a cross-server rollback/retry test over it (`p06-retry.md:37`). Proven part is the single-database leg only (`p06-retry.md:5`, test ok at `p06-retry.md:23`), executed in a dest lane's older tree copy (`p06-retry.md:3`). Retry timing and stop conditions are also still undecided (`p06-retry.md:45`), and the suite-manifest entry is still the lead's to add (`p06-retry.md:7`). |
| `P07-MENU` | `delivery/p07-menu.md` | `FAILS` (mounted path) | Composition deriving `field_access` and `money_read` from server-side grants instead of the empty map / `false` constants, plus one mounted BYOK, one Local, and one ERPX AI draft end to end (`p07-menu-evidence.md:337`). Companion verdict is PARTIAL overall (`p07-menu-evidence.md:20`) with M7 mounted generation `FAIL (fail-closed)` (`p07-menu-evidence.md:43`, `:270`): every mounted request stops at `MENU_GENERATION_NO_PERMITTED_FIELDS`. Only the `menu_generation` filter (11 tests) was executed in that lane; M2/M3/M6 test verdicts cite read source (`p07-menu-evidence.md:333`). |
| `P07-BILL` | `delivery/p07-bill.md` | `INSUFFICIENT` | An approved production service-fee value. Mock mechanism is proven at the rating boundary in both owners (`p07-bill.md:3`, `p07-bill-evidence.md:20`), but the fee is contract-undefined with a live 20% sandbox vs 10% fixture divergence (`p07-bill-evidence.md:97`), Local metering cannot persist (DB CHECK constraints exclude `local`, `p07-bill-evidence.md:127`), menu-generation emission to the meter was not verified (`p07-bill-evidence.md:110`), no PostgreSQL billing suite ran (`p07-bill-evidence.md:187`), and the creator/admin license entitlement is not enforced at rating (`p07-bill-evidence.md:166`). |
| `P07-ENT` | `delivery/p07-ent.md` | `FAILS` (separation as runtime) | A runtime edition gate with tests, or a lead decision recorded against a gate test. The pointed file proves the module/permission/scope/role/beta dimensions by execution (20 tests, `p07-ent.md:177`) and states in its own verdict: "any Enterprise/Community edition gate (no edition runtime)" is explicitly unproven (`p07-ent.md:181`, `p07-ent.md:93`). The PostgreSQL owner-fence test could not run (missing `ERPX_TEST_ADMIN_URL`, `p07-ent.md:152`), the field dimension rests on the `SelectedAssignment` caller obligation (`p07-ent.md:112`), and the companion caps the boundary at "holds by absence" (`p07-ent-evidence.md:7`) with its retained per-company harness not executed (`p07-ent-evidence.md:102`). |
| `P08-MATRIX` | `delivery/p08-matrix.md` | `FAILS` (as readiness proof) | One rehearsed cell on a clean candidate SHA. The schema and CSV spec are proven (`p08-matrix.md:9`, `:68`) and the companion fills the skeleton from the live queue, but records "0 of 216 cells pass; 0 fail; 216 blocked/unrun" (`p08-matrix-evidence.md:22`), no CSV register file exists (`p08-matrix-evidence.md:44`, B5), and its own §3 counts are stale superseded text (`p08-matrix.md:108`). First blocker in dependency order is `P03-QUALITY` (`p08-matrix-evidence.md:40`, B1), then the dirty-tree candidate binding (B2). |
| `P08-NOTES` | `delivery/p08-notes.md` | `INSUFFICIENT` | A draft refreshed to the candidate SHA with companion errata applied. The draft exists (install guide, known issues, issue template, release-notes draft) at base `70f30863dc` (`p08-notes.md:90`) and promotes only after `P08-UPGRADE` rehearsals (`p08-notes.md:109`). Companion verdict: safety posture correct, inventory stale and materially incomplete, two statements contradicted (N3, N8), per-family remainders omitted (`p08-notes-evidence.md:12`); its composition check failed on the dirty tree (`p08-notes-evidence.md:544`). |

## P05 `-02` Standalone use (18)

Shared shape: every family proves its crate at recording-transport or
mock level in the Foundation container, and wires a standalone launcher
host that §7 inspects as-built. No family records an executed
standalone launch against a live gateway/PostgreSQL session with a
rendered DOM, which is the `GOAL.md` P05 gate ("a scaffold or
screenshot alone cannot close a product"). Family-specific first
missing proofs:

| Task | Evidence file (§7) | Verdict | First missing proof |
| --- | --- | --- | --- |
| `P05-APPS-02` | `delivery/p05-apps.md:188` | `INSUFFICIENT` | Live standalone round trip (posts, notices, notifications, menus, milestones) with rendered DOM/Blitz in both renderers. 14-tab `AppsStandalone` wiring is inspected, its 2 launcher tests were not run (`p05-apps.md:192`), and §7.6 states live round-trip and rendered proof are owed for every read and write (`p05-apps.md:227`). |
| `P05-POS-02` | `delivery/p05-pos.md:318` | `INSUFFICIENT` | A green, committed crate suite first: 73/74 tests pass with 1 receipt-message failure on an uncommitted tree (`p05-pos.md:354`). Standalone/Shell wiring is "inspected live, not executed" (`p05-pos.md:318`), zero live gateway/PostgreSQL tests, zero rendered-DOM tests (`p05-pos.md:355`). |
| `P05-PMS-02` | `delivery/p05-pms.md:163` | `INSUFFICIENT` | Live PostgreSQL/gateway round trip and rendered-DOM evidence for standalone opening. 97 tests pass against mock/recording transports only; the file contains no `VirtualDom` test (`p05-pms.md:174`, `:237`). |
| `P05-FINANCE-02` | `delivery/p05-finance.md:209` | `INSUFFICIENT` | A committed, green standalone: at HEAD the launcher mounted `FinanceHome` only and the 12-screen standalone is uncommitted (`p05-finance.md:211`), and the refreshed §7 suite is red (`merge_pages_dedupe_by_id`, 68 passed / 1 failed, `p05-finance.md:280`). No live round trip or rendered run exists (`p05-finance.md:281`). |
| `P05-PEOPLE-02` | `delivery/p05-people.md:717` | `INSUFFICIENT` | Live native-server round trip and rendered standalone opening, plus the absent journey surface: J03–J10, J12–J13 and payroll/benefits writes have no port methods or screens (`p05-people.md:960`). 88 recording-transport tests pass (`p05-people.md:951`); §7.4 records live and rendered proof as owed (`p05-people.md:963`). |
| `P05-SALES-02` | `delivery/p05-sales.md:192` | `INSUFFICIENT` | Commit/pin the uncommitted test file (72 tests in tree vs 56 at HEAD) and launcher host so a clean HEAD reproduces the claim (`p05-sales.md:167`, `:314`), then a live round trip and rendered run. All proof is recording-transport level (`p05-sales.md:314`). |
| `P05-SUPPLY-02` | `delivery/p05-supply.md:171` | `INSUFFICIENT` | Executed standalone surfaces: wiring is "inspected as-built, not exercised" (`p05-supply.md:328`). No live server/database round trip for any journey and no rendered-DOM/browser pass over the 21 standalone screens (`p05-supply.md:328`). |
| `P05-ASSETS-02` | `delivery/p05-assets.md:234` | `INSUFFICIENT` | Live gateway/PostgreSQL proof from the crate and rendered evidence. Standalone 9-tab wiring exists as inspected (`p05-assets.md:240`); blockers 1–2 record no live read/write, no live allowed/denied role, and no rendered-DOM/Blitz proof (`p05-assets.md:410`). Evidence describes an uncommitted working tree (`p05-assets.md:236`). |
| `P05-PROJECTS-02` | `delivery/p05-projects.md:170` | `INSUFFICIENT` | Landed test/host wiring matching a committed candidate, then live proof. Suite is green (125 passed, `p05-projects.md:315`) at recording-transport level; no mutation has a live round-trip witness (`p05-projects.md:308`) and standalone wiring files are uncommitted (`p05-projects.md:311`). |
| `P05-RECRUIT-02` | `delivery/p05-recruit.md:171` | `INSUFFICIENT` | Live allowed-role reachability: no business role lists the `talent` module today (`preview.talent` roles are `[]`), so ordinary roles cannot reach the destination (`p05-recruit.md:251`). Seven-tab standalone wiring is inspected (`p05-recruit.md:171`); no live round trip and no rendered proof exist (`p05-recruit.md:249`). |
| `P05-LEARN-02` | `delivery/p05-learn.md:179` | `INSUFFICIENT` | Live gateway/PostgreSQL round trip for J4–J11 (persisted readback, replay/CAS, denial-leaves-nothing-changed unproven live) and any rendered proof for the 8 screens (`p05-learn.md:351`). Standalone wiring is working-tree state at test time (`p05-learn.md:181`). |
| `P05-SUPPORT-02` | `delivery/p05-support.md:184` | `INSUFFICIENT` | Live composition round trips (read + write, allowed/denied matrix, replay/exactly-once) and rendered-DOM/browser verification in the standalone host (`p05-support.md:253`). 111 recording-transport tests pass on a dirty tree (`p05-support.md:186`). |
| `P05-SERVICE-02` | `delivery/p05-service.md:166` | `INSUFFICIENT` | A live PostgreSQL round-trip witness on a candidate (one allowed and one denied live case, one write re-read independently) and rendered-DOM evidence for the 7 screens (`p05-service.md:324`). 99/99 simulated screen tests only. |
| `P05-LEGAL-02` | `delivery/p05-legal.md:81` | `INSUFFICIENT` | Executed standalone: wiring is "inspected, not executed in this run" (`p05-legal.md:89`). Live server/PostgreSQL round trip (allowed, denied, other-holding; replay and stale-version refusals) and rendered Blitz/Web proof are owed (`p05-legal.md:262`). |
| `P05-MANUFACTURING-02` | `delivery/p05-manufacturing.md:188` | `INSUFFICIENT` | Integration of the three uncommitted wiring/test files, then a rerun on the integrated tree (`p05-manufacturing.md:192`, `:341`). Fake-transport proof only: zero tests against real gateway/PostgreSQL (`p05-manufacturing.md:335`). |
| `P05-IT-02` | `delivery/p05-it.md:53` | `FAILS` | Any standalone host evidence at all: §3 contains no standalone wiring section (the file's only "standalone" mention is the quoted `GOAL.md` P05 row at `p05-it.md:5`). The slice is read-only, 4 GET methods, recording-transport only, no write of any kind (`p05-it.md:57`, `:91`), and gateway header stamping for its subpaths is unverified (`p05-it.md:93`). |
| `P05-CRM-02` | `delivery/p05-crm.md:180` | `INSUFFICIENT` | Standalone host wiring evidence and a live session: §7 proves crate screens at recording-transport level (read-only, 4 GET methods, `p05-crm.md:184`) but names no launcher host, and records zero gateway/PostgreSQL tests with no write path to round-trip (`p05-crm.md:289`). Submission bound to older HEAD `4832027a36` (`p05-crm.md:182`). |
| `P05-CUSTOMER-02` | `delivery/p05-customer.md:186` | `INSUFFICIENT` | Live gateway/PostgreSQL round trip and rendered proof for the 12-screen standalone nav (`p05-customer.md:192`); blockers record no live read/write, no live allowed/denied role, and no rendered-DOM evidence (`p05-customer.md:343`), on a dirty working tree (`p05-customer.md:188`). |

## P05 `-03` Open in ERPX / Shell integration (18)

Shared shape: a Shell panel exists in `platform/ui` for most families
but mounts only a subset of the standalone screens, and every family
records the wiring as inspected/code-read rather than an executed
Shell opening through the gateway with per-window context. No family
records Shell deep-link (`@record`, `[recordSection]`, canonical
record URLs) proof end to end; finance is the partial exception
(invoice/journal deep-link parse, `p05-finance.md:215`).

| Task | Evidence file (§7) | Verdict | First missing proof |
| --- | --- | --- | --- |
| `P05-APPS-03` | `delivery/p05-apps.md:194` | `INSUFFICIENT` | Executed Shell opening with the remaining 11 screens mounted: `AppsPanel` mounts only `AppsHome`/`PostList`/`NoticeList` (`p05-apps.md:196`), its 2 gate tests were not run, and Shell context/deep links "was not exercised here" (`p05-apps.md:196`). |
| `P05-POS-03` | `delivery/p05-pos.md:322` | `INSUFFICIENT` | Executed Shell panel: wiring inspected, not executed, Shell tests read not run (`p05-pos.md:318`). POS is the exception on mount breadth (8-tile Shell superset of standalone, `p05-pos.md:322`) but no POS-specific routing, window-context isolation, or deep-link handling exists in either host (`p05-pos.md:322`). |
| `P05-PMS-03` | `delivery/p05-pms.md:184` | `INSUFFICIENT` | Shell parity: Shell mounts 3 of 13 screens, so parity for the remaining screens is "unwired, not merely untested" (`p05-pms.md:237`), and no live wrong-holding denial is proven (`p05-pms.md:238`). |
| `P05-FINANCE-03` | `delivery/p05-finance.md:213` | `INSUFFICIENT` | Shell reachability for payments, refunds, and `FinanceApp` (unreachable in Shell today, `p05-finance.md:217`) and a rendered Shell run; neither host wiring has rendered evidence in the lane (`p05-finance.md:217`). |
| `P05-PEOPLE-03` | `delivery/p05-people.md:717` | `INSUFFICIENT` | Remaining Shell mounts: only `PeopleHome`/`PersonList`/`RunList` are mounted, so `LeaveList`, `PersonRecord`, and `RunRecord` are unproven in Shell even by wiring inspection (`p05-people.md:965`). The Shell `tasks/people_payroll` deep link has no port method or screen (`p05-people.md:960`). |
| `P05-SALES-03` | `delivery/p05-sales.md:192` | `INSUFFICIENT` | Shell beyond `SalesHome`/`QuoteList`/`OrderList` (`p05-sales.md:314`) and a rendered Shell run; the expanded standalone host is uncommitted, so a clean HEAD reproduces neither host (`p05-sales.md:314`). |
| `P05-SUPPLY-03` | `delivery/p05-supply.md:171` | `INSUFFICIENT` | Shell journeys beyond the embedded 3 of 21 screens (`p05-supply.md:328`) and any executed Shell/denied-role evidence; the transfer-options mount is specifically unresolved (`p05-supply.md:328`). |
| `P05-ASSETS-03` | `delivery/p05-assets.md:234` | `INSUFFICIENT` | Shell records/plans/financial screens and `@record` drawer: the Shell panel reaches lists only, and entry/shell journeys have no crate surface (`p05-assets.md:412`). |
| `P05-PROJECTS-03` | `delivery/p05-projects.md:170` | `INSUFFICIENT` | Shell Record/Milestones/Members/WBS/Actuals screens (Shell renders only `ProjectsHome` + `ProjectList`) and `@record`/`[recordSection]` deep links in either host (`p05-projects.md:311`). |
| `P05-RECRUIT-03` | `delivery/p05-recruit.md:173` | `INSUFFICIENT` | Shell beyond home/requisitions/pipeline (`RecruitPanel` renders 3 screens, `p05-recruit.md:173`), the unwired J8/J12 record-pane slots, and live allowed-role reachability (`p05-recruit.md:248`, `:251`). |
| `P05-LEARN-03` | `delivery/p05-learn.md:179` | `INSUFFICIENT` | Shell parity: "Open in ERPX" mounts 3 of 8 screens; record journeys, My learning, and learner settings are standalone-only with no `@record`/section parity (`p05-learn.md:353`), and Shell gating is code-read only (`p05-learn.md:355`). |
| `P05-SUPPORT-03` | `delivery/p05-support.md:190` | `INSUFFICIENT` | Shell parity for sessions/SLA/portal/service-teams/records (Shell renders `SupportHome` + `TicketList` + `IncidentList` only, `p05-support.md:193`) with both-slots evidence (`p05-support.md:253`). |
| `P05-SERVICE-03` | `delivery/p05-service.md:166` | `INSUFFICIENT` | Shell wiring for `JobRecord`/`ExceptionRecord`/`SupportRecord`/`CollaborationList` or an explicit reviewed standalone-only decision; Shell panel is 3 screens (`p05-service.md:324`). |
| `P05-LEGAL-03` | `delivery/p05-legal.md:132` | `INSUFFICIENT` | Shell parity: `LegalPanel` mounts only `LegalHome`/`RequestList`/`ContractList`, remaining surfaces reachable only inline through `LegalHome`; Shell navigation, deep links, and drawer presentation unproven (`p05-legal.md:148`). |
| `P05-MANUFACTURING-03` | `delivery/p05-manufacturing.md:198` | `INSUFFICIENT` | Shell record screens: Shell mounts home/spec-list/scenario-list only and no record screens (`p05-manufacturing.md:323`, `:338`), with launches inspected as wiring, not executed (`p05-manufacturing.md:336`). |
| `P05-IT-03` | `delivery/p05-it.md:53` | `FAILS` | Any Shell evidence at all: §3 has no Shell wiring section and no Shell mount claim (only the quoted `GOAL.md` row at `p05-it.md:5` mentions Shell integration). Allowed-role evidence is synthetic 200 payloads only; the `identity_access` grant gap makes the destination unreachable for ordinary roles (`p05-it.md:87`). |
| `P05-CRM-03` | `delivery/p05-crm.md:293` | `FAILS` | The file states it directly: "No Shell-integration, drawer/section/deep-link, window-context … evidence exists in this crate" (`p05-crm.md:293`). §7 names no Shell host and no mount. |
| `P05-CUSTOMER-03` | `delivery/p05-customer.md:194` | `INSUFFICIENT` | Shell parity: `CustomerPanel` directly renders only `CustomerHome`/`CustomerList`/`DocList`; record/legal/ticket/booking/form sections appear only inside home when subports resolve (`p05-customer.md:345`). |

## P05 `-04` Verify correctness still in review (2)

The other 16 `-04` tasks are `done` in the queue under slice-scoped
lead acceptances (see Cross-cutting finding 5) and are out of this
audit's scope. The two remaining `-04` tasks have no such acceptance.

| Task | Evidence file | Verdict | First missing proof |
| --- | --- | --- | --- |
| `P05-APPS-04` | `delivery/p05-apps.md:219` | `FAILS` | The live witnesses §7.6 lists as "owed before any `-04` correctness claim" (`p05-apps.md:227`): live Holding-scoped posts/notices/notifications/menu/milestone round trips with allowed-vs-denied sessions in both hosts, and rendered DOM/Blitz proof (`p05-apps.md:228`). Fixture suite is green (130 tests, `p05-apps.md:234`) but allowed/denied is fabricated 401/403 mapping only (`p05-apps.md:223`). |
| `P05-POS-04` | `delivery/p05-pos.md:324` | `FAILS` | A green suite on a committed tree: `http_create_sale_validation_and_receipt_fail_closed` fails and "there is currently no green, reviewable SHA for this crate" (`p05-pos.md:340`). Correctness beyond that is fixture-only: no live signed-in/out, wrong-holding, expired, or revoked actor case has run (`p05-pos.md:330`), and denial assertions inside the failing test did not execute (`p05-pos.md:330`). |

## P05 `-05` Submit for release review (18)

Every family's §7 is a submission-for-review of a pattern slice and
simultaneously a NO-GO for family certification/release. The queue
title is "Submit for release review", so the submission itself is
proven; the certification gate the submission asks the reviewer to
pass is failed by the file's own recommendation in all 18 cases.
Verdicts below judge the gate (`FAILS` = recommendation is NO-GO for
certification/release; submission-for-review is the proven part).

| Task | Evidence file (§7 recommendation) | Verdict | First missing proof |
| --- | --- | --- | --- |
| `P05-APPS-05` | `delivery/p05-apps.md:232` — "NO-GO for release/certification; expanded slice submitted for review only" | `FAILS` | Live round trip, rendered DOM/Blitz, and role authorization for every journey (`p05-apps.md:236`); server-shape risks (a)–(c) open (`p05-apps.md:240`). No §4 retirement criterion met (`p05-apps.md:242`). |
| `P05-POS-05` | `delivery/p05-pos.md:348` — "NO-GO for release-review approval … and NO-GO for release" | `FAILS` | Fix the one failing assertion and commit, rerun to green, then one allowed + one denied live case per the `-05` rule (`p05-pos.md:361`). Also: no live round trip, no rendered DOM, journeys 1, 9–17, 19 absent (`p05-pos.md:355`). |
| `P05-PMS-05` | `delivery/p05-pms.md:230` — "GO for release review of the … slice only; NO-GO for PMS family certification" | `FAILS` | Absent/partial journeys (J-01, J-09, J-11… absent; `p05-pms.md:236`), no live round trip or rendered DOM, Shell 3/13 (`p05-pms.md:237`). |
| `P05-FINANCE-05` | `delivery/p05-finance.md:272` — "NO-GO for release-review sign-off of the current working tree; NO-GO for release" | `FAILS` | Adjudicate the `merge_pages_dedupe_by_id` contract and rerun green, then live allowed/denied cases with a live write + re-read (`p05-finance.md:287`). Note the conflict inside the file: the appended 2026-12-17 lead acceptance (`p05-finance.md:291`) records an earlier slice passing 88+28; the refreshed §7 above it records the current tree red and not signable. |
| `P05-PEOPLE-05` | `delivery/p05-people.md:949` — "NO-GO for release" | `FAILS` | Live round trip and rendered DOM (§7.4 owed, `p05-people.md:963`), absent J03–J10/J12–J13 journeys and payroll/benefits writes (`p05-people.md:960`), and the three unmounted Shell screens (`p05-people.md:965`). |
| `P05-SALES-05` | `delivery/p05-sales.md:312` — "GO to submit … for review; NO-GO to certify or release" | `FAILS` | Pin/commit `screen_tests.rs` and `apps/launcher/src/sales.rs`, rerun, then live allowed+denied per covered journey (J03, J04, J06, J07, J10) on a live holding (`p05-sales.md:314`). |
| `P05-SUPPLY-05` | `delivery/p05-supply.md:326` — "No-go for release or certification; go only as a pattern-slice submission" | `FAILS` | Live round trip (RFQ, bill, count, promise, transfer; allowed and denied; read back in standalone and Shell) plus rendered pass (`p05-supply.md:328`). |
| `P05-ASSETS-05` | `delivery/p05-assets.md:402` — "GO for release review …; NO-GO for certification … or retirement" | `FAILS` | Any live proof: no gateway/PostgreSQL read or write, no live allowed/denied role, no rendered evidence (`p05-assets.md:410`). |
| `P05-PROJECTS-05` | `delivery/p05-projects.md:299` — "GO for release review of the pattern slice as a pattern; NO-GO for certification" | `FAILS` | Land the uncommitted test/host wiring, then one allowed + one denied live case with a live write re-read (`p05-projects.md:313`). |
| `P05-RECRUIT-05` | `delivery/p05-recruit.md:240` — "GO to submit this evidence pack for release review; NO-GO for certification" | `FAILS` | Live allowed-role reachability (no business role lists `talent`, `p05-recruit.md:251`) and a live round trip; offer creation blocked on the uncomposed Money snapshot (`p05-recruit.md:249`). |
| `P05-LEARN-05` | `delivery/p05-learn.md:343` — "NO-GO for certification … GO only for submitting this refreshed pack" | `FAILS` | Live round trip for J4–J11 and rendered-DOM/renderer-matrix proof for all 8 screens (`p05-learn.md:351`). |
| `P05-SUPPORT-05` | `delivery/p05-support.md:251` — "GO to submit … as a pattern slice only. NO-GO for certifying or releasing" | `FAILS` | Live composition round trips (allowed/denied matrix, replay/exactly-once), rendered verification in both hosts, Shell parity, G7 desk-vs-cases proof (`p05-support.md:253`). |
| `P05-SERVICE-05` | `delivery/p05-service.md:322` — "GO to submit … as a pattern slice only. NO-GO for certifying or releasing" | `FAILS` | Live PostgreSQL round-trip witness (blocker 1) and rendered-DOM/browser witness for the 7 screens (blocker 2) (`p05-service.md:324`). |
| `P05-LEGAL-05` | `delivery/p05-legal.md:260` — "GO for release review of the pattern slice; NO-GO for Legal family release or certification" | `FAILS` | Live PostgreSQL round trip (allowed/denied/other-holding, replay, stale-version) and rendered Blitz/Web proof; portal scope for J28–J30 undecided (`p05-legal.md:262`). |
| `P05-MANUFACTURING-05` | `delivery/p05-manufacturing.md:327` — "NO-GO for release … GO only to continue this slice into live verification" | `FAILS` | Integration of the three uncommitted files and a rerun on the integrated tree, then live allowed+denied with rendered standalone and Shell launches (`p05-manufacturing.md:341`). No live round trip at any level (`p05-manufacturing.md:335`). |
| `P05-IT-05` | `delivery/p05-it.md:160` — "Go for release review of the pattern slice; no-go for IT family release or certification" | `FAILS` | Everything beyond two read surfaces: J03 kinds/workspace, J05 sections, J06 directory lists, J07 resources, J08 settings, J09 group records unbuilt; `identity_access` grant gap unresolved; live round trip unproven; no write-path claim anywhere (`p05-it.md:162`). |
| `P05-CRM-05` | `delivery/p05-crm.md:281` — "GO for release review of the pattern slice as a pattern; NO-GO for release of the CRM product" | `FAILS` | A write path to round-trip (capture, qualify-once, win-against-confirmed-order, activity lifecycle unproven; `p05-crm.md:289`), live allowed/denied cases, and any Shell evidence (`p05-crm.md:293`). |
| `P05-CUSTOMER-05` | `delivery/p05-customer.md:333` — "GO for release review of the expanded crate as recording-transport evidence; NO-GO for certification" | `FAILS` | Live gateway/PostgreSQL round trip (read and write) and rendered proof; no journey J1–J9 or B2 complete as inventoried (`p05-customer.md:341`, `:346`). |

## Summary

- 66 `review` tasks audited; 0 `PROVES` outright at the task gate.
- `INSUFFICIENT` (partial slice proven, named gate unproven):
  `P03-RENDER`, `P04-SHELL`, `P07-BILL`, `P08-NOTES`, 17 of 18 `-02`,
  16 of 18 `-03`.
- `FAILS` (file itself records gate unmet): `P04-LOCAL`, `P04-READY`,
  `P06-RETRY`, `P07-MENU`, `P07-ENT`, `P08-MATRIX`, `P05-IT-02`,
  `P05-IT-03`, `P05-CRM-03`, `P05-APPS-04`, `P05-POS-04`, and all
  18 `-05` certification gates.
- Every queue evidence pointer resolves to an existing file; existence
  is therefore not the failure mode anywhere. The failure mode is
  uniform: fixture/recording-transport proof at a dirty-tree SHA, with
  the live gateway/PostgreSQL round trip, the rendered
  Blitz/DOM run, and (for `-03`) Shell parity or any executed Shell
  opening still owed — each file says so in its own §7.
- Queue-pointer repairs for the lead (not made by this lane): point
  `P03-RENDER` at `delivery/p03-render-evidence.md`, `P04-SHELL` at
  `delivery/p04-shell-evidence.md`, `P04-READY` at
  `delivery/p04-ready-evidence.md` (keeping the convergence document
  as the decision record), and add the `*-evidence.md` companions to
  the `P07-*` and `P08-*` rows.

## Reproduction (read-only)

```sh
export DOCKER_CONTEXT=colima-erpx-foundation
export ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1
export ERPX_BUN_BIN=/usr/local/bin/bun CARGO_BUILD_JOBS=1
docker-compose -f .devcontainer/foundation/compose.yaml exec -T workspace \
  python3 -c "import json,collections; q=json.load(open('docs/status/foundation/queue.json')); print(collections.Counter(t['status'] for t in q['tasks'])); print([t['id'] for t in q['tasks'] if t['status']=='review'])"
git rev-parse HEAD
```

Not run by this lane: any cargo build or test, any queue promotion,
any Git write. Claims above about test outcomes are the evidence
files' own recorded receipts at their bound SHAs, not re-runs.



