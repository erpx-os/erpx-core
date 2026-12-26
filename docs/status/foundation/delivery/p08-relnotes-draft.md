# P08-NOTES draft · Per-product release notes and known issues (unreleased)

Status: **draft only — no release exists and no product is approved.** This file is a worker draft for the lead. It edits no code, queue state, or release material. Development readiness never implies release approval ([p08-notes-evidence.md](p08-notes-evidence.md) §Overall result; [p08-notes.md](p08-notes.md) header).

## How to read this draft

- Every per-product claim cites the family doc section it came from, in the form `p05-<family>.md §<section>` as a link to that family doc. Cross-cutting claims cite [p08-notes-evidence.md](p08-notes-evidence.md) sections A–E. Where a claim has both, both citations are given.
- `[SLICE-PROVEN]` means the cited family §7 section states recording-transport, fixture, mock, or pure-helper tests prove the behaviour at port/helper level only.
- `[UNVERIFIED]` means the cited section states no live proof exists (no live Dioxus→Rust→PostgreSQL round trip, no rendered DOM/Blitz proof, or no live allowed/denied role proof). Unverified items must not be quoted as shipped behaviour.
- `[DOCS-LAG]` means the family §7 text and the evidence lane's HEAD read describe different surfaces. Neither text may be quoted as current shipped behaviour until the lead re-issues one of them ([p08-notes-evidence.md](p08-notes-evidence.md) §A N6).
- `[CONFLICT]` means two cited sources disagree. The lead must adjudicate before promotion.

## Bases and stale counts (global)

- The prior draft [p08-notes.md](p08-notes.md) was written at `70f30863dc4801a700a0d11fe44b29b7dacb2876`; the evidence lane verified it at HEAD `6777bc0fd500ca4a67e1f903b378ca71992503be` ([p08-notes-evidence.md](p08-notes-evidence.md) §Overall result, §Evidence header). `[UNVERIFIED]` Queue counts and task states in [p08-notes.md](p08-notes.md) header and §4 are stale against that HEAD: live queue was 60 done / 66 review / 7 in_progress / 6 planned, 1 blocked (`P03-QUALITY`), 1 waived ([p08-notes-evidence.md](p08-notes-evidence.md) §A N1).
- `[UNVERIFIED]` No clean candidate SHA binds this draft. The evidence lane found a dirty tree at its HEAD, and this lane observed HEAD `0307efa8e75db2595bd1061f847e0360ff0873e2` with a dirty working tree at drafting time. No section of this draft may be quoted against a candidate until the tree is clean at one SHA ([p08-notes-evidence.md](p08-notes-evidence.md) §A N7).
- Approval state for all 18 products is `not-submitted`, and 0 of 216 matrix cells pass ([p08-notes-evidence.md](p08-notes-evidence.md) §Overall result). The 216-cell grid is 18 products × N/N−1 × macOS/Linux/WSL2 × standalone/Shell ([p08-notes.md](p08-notes.md) header).
- `[UNVERIFIED]` The `erpx-platform-composition` build behind the install guide failed in the evidence lane's container run at its HEAD plus dirty tree (12 lib errors), so executable install commands are carried evidence, not current-HEAD proof ([p08-notes-evidence.md](p08-notes-evidence.md) §A N2, §Container run record). This lane ran no cargo command.
- Signed-package install/verification has no anonymous operator path in the evidence lane's read: the catalog crate is library-only, the default HTTP verify routers deny anonymous calls with `503 CATALOG_VERIFY_LEGACY_UNAVAILABLE`, and catalog `enable` does not run product data migrations ([p08-notes-evidence.md](p08-notes-evidence.md) §A N3). `[UNVERIFIED]`
- Standalone and Shell reachability is limited and undescribed in the prior draft: most write/record screens committed inside product crates are unreachable standalone, and only Finance accepts a deep-link record parameter ([p08-notes-evidence.md](p08-notes-evidence.md) §A N4). `[UNVERIFIED]` Several family §7 refreshes (2026-12-18) describe wider standalone mounts than the evidence lane's shared "*Home only" preamble; per-family mount claims below therefore cite both sources and mark conflicts.
- Shell entitlement keys on registry section ids that differ from family codes for 8 of 18 families (`customer_360`, `identity_access`, `people_payroll`, `procurement`, `learning`, `talent`, `field_service`, `collaboration`), so a "destination never appears" report cannot be routed by family code alone ([p08-notes-evidence.md](p08-notes-evidence.md) §A N5). `[UNVERIFIED]`
- Extra Dioxus product crates outside the 18 families (`account`, `admin`, `booking`, `forms`, `legal-portal`, `portal`) have no matrix rows and no draft coverage ([p08-notes-evidence.md](p08-notes-evidence.md) §A N9). `[UNVERIFIED]`
- `P03-CAT` queue/doc divergence must be named, not settled by either source: the queue says `done`, while [p03.md](p03.md) still carries the unchecked trusted-keys/Shell-launch item ([p08-notes-evidence.md](p08-notes-evidence.md) §A N8). `[CONFLICT]`

## Global known issues carried into every product section

- K1 restated with strictness correction: `[UNVERIFIED]` the later same-HEAD lane verdict is 2 PASS / 1 FAIL (C10 web-from-Local leg code-absent) / 8 UNVERIFIED for `P04-READY`, still `review`; "0 open" overstates C10 ([p08-notes-evidence.md](p08-notes-evidence.md) §B2 K1).
- `[UNVERIFIED]` No live installer `--load` receipt on a clean Mac exists; round trip and launchd supervision are unproven, with the composition build (N2) as a predecessor blocker ([p08-notes-evidence.md](p08-notes-evidence.md) §B2 K2).
- `[UNVERIFIED]` Every IPv6 address is refused by LAN validation code; second-device join and expiry/revoke/close denials remain unproven ([p08-notes-evidence.md](p08-notes-evidence.md) §B2 K4).
- `[UNVERIFIED]` No N/N−1 install, upgrade, restore, or data-comparison rehearsal exists; the verify plane is contradicted as anonymous and the data plane is blocked-not-run ([p08-notes-evidence.md](p08-notes-evidence.md) §B2 K7).
- Next.js retirement is understated in the prior draft: 0 of 1681 cases proven (verified + signed off), 121 with a recorded owner, 1560 without ([p08-notes-evidence.md](p08-notes-evidence.md) §B2 K8). `[UNVERIFIED]`
- Missing known issues with no K-number in the prior draft: build state (N2), verify-plane authentication and no executed migrations on catalog enable (N3), standalone/Shell reachability (N4), section-id entitlement (N5), per-family NO-GO remainders (§C below), P06 cross-server leg, and P07 provider setup beyond mock billing ([p08-notes-evidence.md](p08-notes-evidence.md) §B2 "Missing known issues").

## CORE (Account / Holding / Shell) — prerequisite gate, not a 19th product

Release-notes draft:

- `[UNVERIFIED]` Foundation base items named in the evidence lane: `P03-CUT` done with a holding-host sign-out residual, `P04-LOGIN` done, `P04-SHELL`/`P04-LOCAL`/`P04-READY` in `review`, `P03-DEV` in progress, `P03-RENDER` in `review`, `P03-QUALITY` blocked ([p08-notes-evidence.md](p08-notes-evidence.md) §C CORE).

Known issues (explicitly not included):

- `[UNVERIFIED]` Shell opening of a catalog-installed independent product from the running host is unproven ([p08-notes-evidence.md](p08-notes-evidence.md) §C CORE).
- `[CONFLICT]` `P03-CAT` is `done` in the queue and unchecked in its doc item (N8 above) ([p08-notes-evidence.md](p08-notes-evidence.md) §C CORE).
- `[UNVERIFIED]` Per-mode (Local/Server/LAN) install instructions beyond Local preview are missing from the prior draft ([p08-notes-evidence.md](p08-notes-evidence.md) §C CORE).

## APPS

Release-notes draft (pattern slice submitted for review only):

- `[SLICE-PROVEN]` 130 fixture tests over reads and writes for Posts, comments, reactions/follows, Notices, Notifications, supplementary menus, and milestones, against recording transport/mock ([p05-apps.md §7.7 Recommendation](p05-apps.md)).
- `[SLICE-PROVEN]` J5, J6, J8, J12 are partially covered at client level ([p05-apps.md §7.7 Recommendation](p05-apps.md); journey table [p05-apps.md §7.4 Journey-to-evidence](p05-apps.md)).

Known issues (explicitly not included):

- `[UNVERIFIED]` NO-GO for release/certification: J1–J4, J7, J9, J10, J11 absent at client level; J1 sign-in handoff, J3 role choice, and J4 holding-shell isolation are absent remainders ([p05-apps.md §7.7 Recommendation](p05-apps.md); [p05-apps.md §7.4 Journey-to-evidence](p05-apps.md)).
- `[UNVERIFIED]` Live round trip unproven for every read and write; rendered DOM/Blitz unproven in either renderer or wiring; role authorization is fabricated 401/403 mapping only ([p05-apps.md §7.6 What remains unproven](p05-apps.md); [p05-apps.md §7.7 Recommendation](p05-apps.md)).
- `[UNVERIFIED]` Server-shape risks remain open: split/department-blind audience vocabulary, 50-row notice truncation, implicit native-only feed envelope ([p05-apps.md §7.6 What remains unproven](p05-apps.md); [p05-apps.md §7.7 Recommendation](p05-apps.md)).
- `[CONFLICT]` Standalone reachability: the refreshed family text describes a standalone launcher path and states Shell mounts only 3 of 14 standalone screens ([p05-apps.md §7.2 Standalone wiring](p05-apps.md); [p05-apps.md §7.7 Recommendation](p05-apps.md)), while the evidence lane's HEAD read describes standalone `AppsHome` tiles only and Shell section-only reachability via `collaboration` ([p08-notes-evidence.md](p08-notes-evidence.md) §C APPS). `[DOCS-LAG]`

## POS

Release-notes draft (pattern slice only; family recommends NO-GO even for review sign-off):

- `[SLICE-PROVEN]` Selling, cashier, kitchen, shift, and refund writes exist behind strict receipts, role gating, and fail-closed defaults at recording-transport level ([p05-pos.md §Recommendation: go / no-go for release review](p05-pos.md)).
- `[UNVERIFIED]` The prior draft's signed-stamp blocker is superseded: the server derives module/destination from the matched route and device proof from the session cookie, beta admission for `pos` has landed, and the remaining condition is a valid product session ([p08-notes-evidence.md](p08-notes-evidence.md) §B2 K6 errata, POS item; §C POS). `[CONFLICT]` with [p08-notes.md](p08-notes.md) §2 K6.

Known issues (explicitly not included):

- `[UNVERIFIED]` NO-GO for release-review approval and for release: 73/74 tests pass with 1 receipt-message failure and the expansion is uncommitted working-tree state in the family text ([p05-pos.md §Recommendation: go / no-go for release review](p05-pos.md)).
- `[UNVERIFIED]` No live data round trip, no rendered-DOM evidence, and denied-role evidence is simulated (fabricated 401/403/404) ([p05-pos.md §Recommendation: go / no-go for release review](p05-pos.md); data statement [p05-pos.md §Data round-trip statement](p05-pos.md); roles [p05-pos.md §Allowed and denied roles](p05-pos.md)).
- `[UNVERIFIED]` Journeys 1, 9–17, and 19 absent in crate; 2, 3, 7, 8, and 18 only partial ([p05-pos.md §Recommendation: go / no-go for release review](p05-pos.md); journey table [p05-pos.md §Journey-to-evidence table](p05-pos.md)).
- `[UNVERIFIED]` External gates stand: Stripe realm/OAuth composition, Files-owned images, Inventory-owned initial-stock writes, PMS room-charge decision path ([p05-pos.md §Recommendation: go / no-go for release review](p05-pos.md); server gaps [p05-pos.md §Known server gaps affecting journeys](p05-pos.md)).

## PMS

Release-notes draft (expanded pattern slice submitted for review only):

- `[SLICE-PROVEN]` 13 screens with reads, gate predicates, and write envelopes proved at the transport boundary ([p05-pms.md §Recommendation: go / no-go](p05-pms.md); journey-to-evidence [p05-pms.md §Journey-to-evidence](p05-pms.md)).

Known issues (explicitly not included):

- `[UNVERIFIED]` NO-GO for PMS family certification and for retiring any legacy route, screen, or TS export ([p05-pms.md §Recommendation: go / no-go](p05-pms.md)).
- `[UNVERIFIED]` J-01, J-09, J-11, J-12, J-13, J-15, J-17, J-18, J-19, J-20 absent outright; J-04–J-08, J-10, J-14, J-16 partial, including `block.*`, `stay.replace/change_dates`, room writes, payment/refund/credit/OTA, `night.step`, and Today post/handover ([p05-pms.md §Recommendation: go / no-go](p05-pms.md)).
- `[UNVERIFIED]` No live PostgreSQL/gateway round trip and no rendered-DOM evidence; Shell mounts 3 of 13 screens ([p05-pms.md §Recommendation: go / no-go](p05-pms.md); round trips [p05-pms.md §Data round trips](p05-pms.md)).
- `[UNVERIFIED]` Gaps G1–G5 stand, including J-19 booking ownership, and all 232 trace cases remain `not_verified`/`pending_owner_review` ([p05-pms.md §Recommendation: go / no-go](p05-pms.md); server notes [p05-pms.md §Known server notes](p05-pms.md)).
- `[DOCS-LAG]` The evidence lane's HEAD read finds 17 overridden HTTP port methods but screens calling no writes — port capability without UI reachability ([p08-notes-evidence.md](p08-notes-evidence.md) §C PMS). `[UNVERIFIED]`

## FINANCE

Release-notes draft (expanded pattern slice; family recommends NO-GO for review sign-off of the working tree):

- `[SLICE-PROVEN]` Holding-scoped list + record for invoices, journals, payments, and refunds, bank match/reconcile, and journal create/correct/post/reverse, invoice void, refund approval, and payment approve/release, at port/helper level ([p05-finance.md §Recommendation: go / no-go for release review](p05-finance.md)); live surface is 25 port methods (16 reads/access, 9 writes) ([p05-finance.md §Live surface in the finance crate](p05-finance.md)).

Known issues (explicitly not included):

- `[CONFLICT]` Suite state: the family recommendation states `merge_pages_dedupe_by_id` fails (68 passed, 1 failed) and recommends NO-GO for release-review sign-off ([p05-finance.md §Recommendation: go / no-go for release review](p05-finance.md); verbatim failure [p05-finance.md §Test evidence executed in this lane](p05-finance.md)), while the same file's lead acceptance update states an independent pass (88 unit + 28 integration) for a later revision ([p05-finance.md §2026-12-17 lead acceptance update](p05-finance.md)). Do not quote either suite state as current until the lead adjudicates. `[UNVERIFIED]`
- `[UNVERIFIED]` No live data round trip for reads or writes; no re-read-after-write, replay, or denial-atomicity proof ([p05-finance.md §Recommendation: go / no-go for release review](p05-finance.md); data statement [p05-finance.md §Data round-trip statement](p05-finance.md)).
- `[UNVERIFIED]` No rendered-DOM evidence for any screen ([p05-finance.md §Recommendation: go / no-go for release review](p05-finance.md)).
- `[UNVERIFIED]` J09–J11, J16, J17 slice-covered only; J06/J07/J22 partial; J01–J05, J08, J12–J15, J18–J21 absent remainders ([p05-finance.md §Recommendation: go / no-go for release review](p05-finance.md); journey table [p05-finance.md §Journey-to-evidence table](p05-finance.md)). The evidence lane counts 18 of 27 journeys absent at `-05` time ([p08-notes-evidence.md](p08-notes-evidence.md) §C FINANCE). `[DOCS-LAG]`
- `[UNVERIFIED]` Shell reachability incomplete (payments/refunds/`FinanceApp` unreachable in Shell), secondary-book list/detail denial mismatch live, and no `@record`/`recordSection` deep links ([p05-finance.md §Recommendation: go / no-go for release review](p05-finance.md); known gaps [p05-finance.md §Known gaps affecting journeys](p05-finance.md)). Evidence lane adds: Finance is the only Shell panel with a deep-link record parameter, and standalone mounts `FinanceHome` tiles + embedded `BankReconcileView` only ([p08-notes-evidence.md](p08-notes-evidence.md) §C FINANCE). `[DOCS-LAG]`
- `[UNVERIFIED]` Draft release notes must not imply finance writes are proven live ([p08-notes-evidence.md](p08-notes-evidence.md) §C FINANCE).

## PEOPLE

Release-notes draft (pattern slice submitted, not certified):

- `[SLICE-PROVEN]` People list/detail/profile, payroll runs list/detail, leave and overtime read/preview/create/cancel/decide shapes, payslip list/detail/export reads, and benefits workspace/detail reads, with code-aware not-found, denied, malformed, transport, and local validation handling (88 passed in container) ([p05-people.md §7.7 Recommendation: NO-GO for release](p05-people.md); verbatim evidence [p05-people.md §7.6 Verbatim crate evidence](p05-people.md)).
- `[SLICE-PROVEN]` Both hosts wire the slice: 13 screens standalone, 3 screens in Shell ([p05-people.md §7.7 Recommendation: NO-GO for release](p05-people.md); wiring [p05-people.md §7.2 Standalone and Shell wiring](p05-people.md)).

Known issues (explicitly not included):

- `[UNVERIFIED]` NO-GO for release of the People family ([p05-people.md §7.7 Recommendation: NO-GO for release](p05-people.md)).
- `[UNVERIFIED]` J03–J10 plus J12–J13, the J01 entry flow in-crate, and the Shell `tasks/people_payroll` deep link have no port methods or screens ([p05-people.md §7.7 Recommendation: NO-GO for release](p05-people.md); journey table [p05-people.md §7.1 Journey-to-evidence table](p05-people.md)).
- `[UNVERIFIED]` No live round trip and no rendered DOM; Shell mounts only `PeopleHome`/`PersonList`/`RunList`, so `LeaveList`, `PersonRecord`, and `RunRecord` are unproven in Shell even by wiring inspection ([p05-people.md §7.7 Recommendation: NO-GO for release](p05-people.md); round-trip statement [p05-people.md §7.4 Round-trip statement](p05-people.md)).
- `[UNVERIFIED]` Client/server gaps remain open: detail `branch_name` absent (UI shows branch id), payment-only run net in sibling field, and >2000-runs error with no client cursor ([p05-people.md §7.7 Recommendation: NO-GO for release](p05-people.md); gaps [p05-people.md §7.5 Server/client gaps](p05-people.md); evidence lane [p08-notes-evidence.md](p08-notes-evidence.md) §C PEOPLE).
- `[UNVERIFIED]` No payroll-run or benefits write journey is implemented or proven ([p05-people.md §7.7 Recommendation: NO-GO for release](p05-people.md)).
- `[UNVERIFIED]` Shell entitlement is `people_payroll` section-only in the evidence lane's HEAD read ([p08-notes-evidence.md](p08-notes-evidence.md) §C PEOPLE; §A N5).

## SALES

Release-notes draft (refreshed evidence package submitted for review only):

- `[SLICE-PROVEN]` At recording-transport level: J03/J04 lists (filtered, paginated), details, and record commands, J06 follow-ups, J07 pricing, and J10 service catalogue, across 22 port methods and 10 screens ([p05-sales.md §7.7 Recommendation](p05-sales.md); journey-to-evidence [p05-sales.md §7.1 Journey-to-evidence](p05-sales.md)).

Known issues (explicitly not included):

- `[UNVERIFIED]` NO-GO to certify or release the slice as the Sales product ([p05-sales.md §7.7 Recommendation](p05-sales.md)).
- `[UNVERIFIED]` J01, J02, J05, J08, J09, J11, and B01–B05 have no port, screen, or write in the slice; J03/J04 have no create/edit draft, record section, or drawer variant ([p05-sales.md §7.7 Recommendation](p05-sales.md)).
- `[UNVERIFIED]` No live round trip against PostgreSQL or the running gateway and no rendered-DOM/Blitz/Web verification; all proof is recording-transport and pure-helper level ([p05-sales.md §7.7 Recommendation](p05-sales.md); data round trips [p05-sales.md §7.4 Data round trips](p05-sales.md)).
- `[UNVERIFIED]` Shell reaches only `SalesHome`/`QuoteList`/`OrderList`, and the standalone 10-tab host plus expanded test file are uncommitted in the family text, so a clean HEAD checkout reproduces neither ([p05-sales.md §7.7 Recommendation](p05-sales.md); wiring [p05-sales.md §7.2 Standalone and Shell wiring](p05-sales.md)). `[DOCS-LAG]` vs evidence lane standalone `SalesHome` only ([p08-notes-evidence.md](p08-notes-evidence.md) §C SALES).
- `[UNVERIFIED]` Detail Counterparty is blank until the Commerce wire carries `party_name` ([p08-notes-evidence.md](p08-notes-evidence.md) §C SALES; server gaps [p05-sales.md §7.5 Known server gaps](p05-sales.md)).

## SUPPLY

Release-notes draft (pattern slice submitted for review only):

- `[SLICE-PROVEN]` At recording-transport level: RFQ list/detail/create/act, supplier-bill list/detail/decide, stock availability/movements, stock-count list/detail/create/revise/transition, supplier-promise recording, and transfer list/detail/create/transition, with code-aware not-found per record kind ([p05-supply.md §Recommendation](p05-supply.md); journey table [p05-supply.md §Journey-to-evidence table](p05-supply.md)).

Known issues (explicitly not included):

- `[UNVERIFIED]` No-go for release or certification ([p05-supply.md §Recommendation](p05-supply.md)).
- `[UNVERIFIED]` Absent remainder includes purchase orders (Commerce-owned), suppliers list, landed costs, posting setup, products/warehouses and their records, stock-position/lot/reorder records, quality records, stock register, supplier-bill capture, and every requested-section and `@record` pane variant ([p05-supply.md §Recommendation](p05-supply.md); server gaps [p05-supply.md §Server gaps and code issues](p05-supply.md)). Evidence lane counts this as the largest `-05` absent count (23 rows; covered slice 3) ([p08-notes-evidence.md](p08-notes-evidence.md) §C SUPPLY). `[DOCS-LAG]`
- `[UNVERIFIED]` No live server/database round trip for any journey, with the transfer-options mount specifically unresolved ([p05-supply.md §Recommendation](p05-supply.md); round-trip statement [p05-supply.md §Round-trip statement](p05-supply.md)).
- `[UNVERIFIED]` No rendered-DOM, browser, Shell-journey, or denied-role-matrix evidence; the Shell panel embeds only 3 of 21 screens, and standalone/Shell wiring was inspected as-built, not exercised ([p05-supply.md §Recommendation](p05-supply.md); roles [p05-supply.md §Allowed and denied roles](p05-supply.md)).
- `[UNVERIFIED]` Commerce–Inventory–Finance transaction order is frozen on paper only in the evidence lane's read ([p08-notes-evidence.md](p08-notes-evidence.md) §C SUPPLY).
- `[UNVERIFIED]` Shell entitlement is `procurement` section-only ([p08-notes-evidence.md](p08-notes-evidence.md) §C SUPPLY; §A N5).

## ASSETS

Release-notes draft (refreshed evidence submitted for review only):

- `[SLICE-PROVEN]` One shared Dioxus surface covering all four views at recording-transport/helper level: register custody lifecycle, maintenance work lifecycle with spare-part issue, preventive plans, and Assets financial-assets prerequisites/recognition/disposal, with found/not-found/malformed/denied/transport states (102 tests passed) ([p05-assets.md §Recommendation: go / no-go for release review](p05-assets.md); journey table [p05-assets.md §Journey-to-evidence table](p05-assets.md)).
- `[SLICE-PROVEN]` `AssetsPort` has 42 methods (4 required, 38 defaulted, all 42 implemented by the HTTP port in the refreshed text) ([p05-assets.md §7. Release review submission](p05-assets.md)). `[DOCS-LAG]` Evidence lane counts 28 default→HTTP overrides at its HEAD ([p08-notes-evidence.md](p08-notes-evidence.md) §C ASSETS).

Known issues (explicitly not included):

- `[UNVERIFIED]` GO for release review of the refreshed evidence; NO-GO for certification of the ASSETS family, for release, or for retirement of any TypeScript consumer ([p05-assets.md §Recommendation: go / no-go for release review](p05-assets.md)).
- `[UNVERIFIED]` No live proof against the real gateway/PostgreSQL and no live allowed/denied role tested over HTTP ([p05-assets.md §Recommendation: go / no-go for release review](p05-assets.md); data round-trip statement [p05-assets.md §Data round-trip statement](p05-assets.md); roles [p05-assets.md §Allowed and denied roles](p05-assets.md)).
- `[UNVERIFIED]` No rendered-DOM, Blitz/Web renderer-matrix, or responsive/keyboard/reduced-motion browser proof ([p05-assets.md §Recommendation: go / no-go for release review](p05-assets.md)).
- `[UNVERIFIED]` Shell panel reaches lists only (no records, plans, or financial screens, no `@record` drawer in the family text) ([p05-assets.md §Recommendation: go / no-go for release review](p05-assets.md); server gaps [p05-assets.md §Server and port gaps affecting journeys](p05-assets.md)). Evidence lane states standalone is the fullest mount (`AssetsStandalone` stacks Home + Asset/Work/Plan/Financial lists) ([p08-notes-evidence.md](p08-notes-evidence.md) §C ASSETS).
- `[UNVERIFIED]` List completeness: bare first-page GETs with no server search/org-unit/category/status filters and no pagination; asset detail has no history; work list rows show no amount or scheduled time ([p05-assets.md §Recommendation: go / no-go for release review](p05-assets.md)).
- `[UNVERIFIED]` Not-found UX is transport-fragile through the public-transport error remap; a live public-path witness is owed ([p05-assets.md §Recommendation: go / no-go for release review](p05-assets.md); server gaps [p05-assets.md §Server and port gaps affecting journeys](p05-assets.md)).
- `[UNVERIFIED]` No preventive-scheduler claim may be made; generation is a port call and the scheduler is unproven ([p08-notes-evidence.md](p08-notes-evidence.md) §C ASSETS).

## PROJECTS

Release-notes draft (pattern slice submitted for review only):

- `[SLICE-PROVEN]` Repeatable, write-capable pattern at recording-transport level: holding-scoped project list → detail, project create/update, milestone create/transition/revise with parent-id binding, members roster, WBS read, and work-log/cost-allocation actuals with finance-gated cost sources ([p05-projects.md §Recommendation: go / no-go for release review](p05-projects.md); journey table [p05-projects.md §Journey-to-evidence table](p05-projects.md)).

Known issues (explicitly not included):

- `[UNVERIFIED]` GO for release review of the pattern slice; NO-GO for certification of the PROJECTS family, for release, or for retirement of any TypeScript consumer ([p05-projects.md §Recommendation: go / no-go for release review](p05-projects.md)).
- `[UNVERIFIED]` J01–J08 and J12/J14–J17 are absent remainders; J09/J10/J11/J13 are partial, with search filter, `@record` drawer/deep links, section routing, and hierarchical WBS absent, and Dependencies read-only ([p05-projects.md §Recommendation: go / no-go for release review](p05-projects.md)).
- `[UNVERIFIED]` No mutation anywhere in the slice has a live round-trip witness, and no live allowed/denied role has been tested; no rendering/renderer-matrix evidence exists ([p05-projects.md §Recommendation: go / no-go for release review](p05-projects.md); data round-trip statement [p05-projects.md §Data round-trip statement](p05-projects.md)).
- `[UNVERIFIED]` Shell renders only `ProjectsHome` + `ProjectList` in the family text; Record/Milestones/Members/WBS/Actuals are standalone-only there ([p05-projects.md §Recommendation: go / no-go for release review](p05-projects.md); wiring gaps in server/port gaps [p05-projects.md §Server and port gaps affecting journeys](p05-projects.md)). Evidence lane adds: `MilestoneList`/`WbsRecord` need a parent project id and remain standalone-only surfaces with no fabricated id in Shell ([p08-notes-evidence.md](p08-notes-evidence.md) §C PROJECTS). `[DOCS-LAG]`
- `[UNVERIFIED]` Generic `NOT_FOUND` for scope/target failures forces undifferentiated `Unavailable`; the read-router doc's merged detail shape is claimed but not sent by the backend ([p05-projects.md §Recommendation: go / no-go for release review](p05-projects.md); server gaps [p05-projects.md §Server and port gaps affecting journeys](p05-projects.md)).

## RECRUIT

Release-notes draft (evidence pack submitted for review only):

- `[SLICE-PROVEN]` Holding-scoped requisition, application, workspace, and privacy reads; requisition/candidate/application/proposal/offer/privacy writes with idempotency-key request shape, receipt binding, and held-draft locking; code-aware not-found and strict malformed-payload rejection (114 tests passed) ([p05-recruit.md §Recommendation: go / no-go for release review](p05-recruit.md); journey table [p05-recruit.md §Journey-to-evidence table](p05-recruit.md)).

Known issues (explicitly not included):

- `[UNVERIFIED]` GO to submit for release review; NO-GO for certification of the RECRUIT family, for release, or for retirement of any TypeScript consumer ([p05-recruit.md §Recommendation: go / no-go for release review](p05-recruit.md)).
- `[UNVERIFIED]` J1–J5, J9, J10 absent remainders; J8/J12 record-pane slots unwired; no screen handles `[recordSection]`; J6/J7/J11/J13 partial, with by-id surfaces standalone-only ([p05-recruit.md §Recommendation: go / no-go for release review](p05-recruit.md)).
- `[UNVERIFIED]` No live round trip for any read or write; offer creation remains blocked on the uncomposed Money snapshot ([p05-recruit.md §Recommendation: go / no-go for release review](p05-recruit.md); data round-trip statement [p05-recruit.md §Data round-trip statement](p05-recruit.md)).
- `[UNVERIFIED]` No rendered proof: zero rendered-DOM tests and no Blitz/DOM renderer matrix ([p05-recruit.md §Recommendation: go / no-go for release review](p05-recruit.md)).
- `[CONFLICT]` Reachability: the family text states no business role lists the `talent` module today, so ordinary roles cannot reach the destination ([p05-recruit.md §Recommendation: go / no-go for release review](p05-recruit.md)), while the evidence lane states the tile is reachable via `talent.documents.read` and only the section is ungranted ([p08-notes-evidence.md](p08-notes-evidence.md) §B2 K6 errata; §C RECRUIT). `[UNVERIFIED]`
- `[UNVERIFIED]` Browser detail headers are translated server-side in the evidence lane's read, but the DB-backed happy-path + foreign-company-denial proof is still owed ([p08-notes-evidence.md](p08-notes-evidence.md) §C RECRUIT).

## LEARN

Release-notes draft (refreshed pack submitted for review only):

- `[SLICE-PROVEN]` At recording-transport level: 22/22 port methods implemented, 8/8 screens present, direct course read, full-fidelity assignment detail, personal list, post-then-reread writes with idempotency-key validation and unknown-result draft locks, benefit check/consume, executive metric, and full worker-startup flow (93 passed in `screen_tests`) ([p05-learn.md §Recommendation: go / no-go for release review](p05-learn.md); journey table [p05-learn.md §Journey-to-evidence table](p05-learn.md)).

Known issues (explicitly not included):

- `[UNVERIFIED]` NO-GO for certification of the LEARN family, for release, and for retirement of any TypeScript consumer; GO only for submitting the pack to release review ([p05-learn.md §Recommendation: go / no-go for release review](p05-learn.md)).
- `[UNVERIFIED]` No live round trip against the real gateway/PostgreSQL for J4–J11 ([p05-learn.md §Recommendation: go / no-go for release review](p05-learn.md); data round-trip statement [p05-learn.md §Data round-trip statement](p05-learn.md)).
- `[UNVERIFIED]` No rendered-DOM test and no Blitz/DOM renderer matrix for any of the 8 screens ([p05-learn.md §Recommendation: go / no-go for release review](p05-learn.md)).
- `[UNVERIFIED]` Shell mounts 3 of 8 screens; record journeys, My learning, and learner settings/worker-startup are standalone-only; J1–J3 host journeys have no LEARN evidence in either host ([p05-learn.md §Recommendation: go / no-go for release review](p05-learn.md)).
- `[UNVERIFIED]` Documents/evidence binding absent: course-material/completion-certificate panels and `learning.documents.*` gating do not exist in the crate; J10 is partial ([p05-learn.md §Recommendation: go / no-go for release review](p05-learn.md); server gaps [p05-learn.md §Server and port gaps affecting journeys](p05-learn.md)).
- `[CONFLICT]` The prior draft's blanket "learning granted to no role" is corrected in the evidence lane: tile routes are reachable via `learning.documents.read/manage`, while the `learning` section is first-admin only ([p08-notes-evidence.md](p08-notes-evidence.md) §B2 K6 errata; §C LEARN). `[UNVERIFIED]` vs [p05-learn.md §Recommendation: go / no-go for release review](p05-learn.md) ("no ordinary business role has been shown allowed/denied live").
- `[DOCS-LAG]` Evidence lane: at `-05` time the personal list was never sent, with the HEAD override postdating it ([p08-notes-evidence.md](p08-notes-evidence.md) §C LEARN).

## SUPPORT

Release-notes draft (refreshed slice submitted for review only):

- `[SLICE-PROVEN]` 38-method port (reads + writes), 11 standalone screens, Shell Home/ticket/incident panel, 111 recording-transport tests passing ([p05-support.md §(e) Recommendation](p05-support.md); journey-to-evidence [p05-support.md §(a) Journey-to-evidence](p05-support.md)).

Known issues (explicitly not included):

- `[UNVERIFIED]` GO to submit for release review as a pattern slice only; NO-GO for certifying or releasing the SUPPORT family ([p05-support.md §(e) Recommendation](p05-support.md)).
- `[UNVERIFIED]` Live composition round trips (read + write, escaped-ID selectors, allowed/denied matrix including independence and file audiences, replay/exactly-once) are still missing ([p05-support.md §(e) Recommendation](p05-support.md); data round trips [p05-support.md §(c) Data round trips](p05-support.md); roles [p05-support.md §(b) Allowed / denied roles](p05-support.md)).
- `[UNVERIFIED]` Rendered-DOM/browser verification in both hosts, Shell parity for sessions/SLA/portal/service-teams/records, and G7 desk-vs-cases identity proof are still missing ([p05-support.md §(e) Recommendation](p05-support.md); server/port gaps [p05-support.md §(d) Known server/port gaps](p05-support.md)).
- `[UNVERIFIED]` The field-service readback stays read-only and the customer-portal surface stays portal-owned; the submission claims neither ([p05-support.md §(e) Recommendation](p05-support.md)).
- `[DOCS-LAG]` Evidence lane: at `-05` time 5 rows were absent (sessions/SLA/evidence kinds + writes), and the HEAD surface far exceeds the `-05` table with no updated journey evidence ([p08-notes-evidence.md](p08-notes-evidence.md) §C SUPPORT).

## SERVICE

Release-notes draft (expanded slice submitted for review only):

- `[SLICE-PROVEN]` J07 jobs, J08 job detail + visit/parts-reserve/billing-release writes, J09 exceptions + actions/open, J10 collaboration, J11 support readback, with 99/99 simulated screen tests, full standalone wiring (7 screens), and a 3-screen Shell panel ([p05-service.md §(e) Recommendation](p05-service.md); journey-to-evidence [p05-service.md §(a) Journey-to-evidence](p05-service.md)).

Known issues (explicitly not included):

- `[UNVERIFIED]` GO to submit for release review as a pattern slice only; NO-GO for certifying or releasing the SERVICE family, for retiring any legacy route, or for any certification claim ([p05-service.md §(e) Recommendation](p05-service.md)).
- `[UNVERIFIED]` J01–J06 shared entry, J08 `[recordSection]`/`@record`/visit-file/Finance-link rendering, J12 parts settings, J13 initial stock, agreement/order creation, and customer preparation remain absent ([p05-service.md §(e) Recommendation](p05-service.md)).
- `[UNVERIFIED]` No allowed+denied live case and no rendered-DOM evidence exists ([p05-service.md §(e) Recommendation](p05-service.md); data round trips [p05-service.md §(c) Data round trips](p05-service.md); server gaps [p05-service.md §(d) Server gaps and code issues](p05-service.md)).
- `[UNVERIFIED]` Shell wiring for `JobRecord`/`ExceptionRecord`/`SupportRecord`/`CollaborationList` is owed, or an explicit reviewed standalone-only decision ([p05-service.md §(e) Recommendation](p05-service.md)).
- `[UNVERIFIED]` Entitlement surprise is sharpest here in the evidence lane's read: Shell is `field_service` section-only, the IAM catalog has no field-service entry, and a correctly granted field-service user may still see no destination ([p08-notes-evidence.md](p08-notes-evidence.md) §C SERVICE; §A N5).

## LEGAL

Release-notes draft (pattern slice submitted for review only):

- `[SLICE-PROVEN]` Complete generic record pattern at the port layer: all 12 kinds, filtered contract lists, paging, distinct 401/403 handling, and six facts-gated write commands with fail-closed defaults ([p05-legal.md §7.7 Recommendation](p05-legal.md); pattern slice [p05-legal.md §7.1 Pattern slice](p05-legal.md); journey table [p05-legal.md §7.2 Journey-to-evidence table](p05-legal.md)).

Known issues (explicitly not included):

- `[UNVERIFIED]` GO for release review of the pattern slice; NO-GO for Legal family release or certification ([p05-legal.md §7.7 Recommendation](p05-legal.md)).
- `[UNVERIFIED]` Live server/PostgreSQL round trip for reads and writes (allowed, denied, other-holding, replay, stale-version) still owed ([p05-legal.md §7.7 Recommendation](p05-legal.md); data round trips [p05-legal.md §7.4 Data round trips](p05-legal.md); roles [p05-legal.md §7.3 Allowed and denied roles](p05-legal.md)).
- `[UNVERIFIED]` Rendered-DOM evidence (Blitz and Web, narrow/medium/wide, keyboard, reduced motion) still owed ([p05-legal.md §7.7 Recommendation](p05-legal.md)).
- `[UNVERIFIED]` Portal scope for J28–J30 must be decided explicitly; citations, the five tools, mine, entry/shell screens, pane/section variants, and create-record commands remain to add; Shell panel parity with standalone tabs is owed ([p05-legal.md §7.7 Recommendation](p05-legal.md); known gaps [p05-legal.md §7.5 Known server/client gaps](p05-legal.md)).
- `[DOCS-LAG]` Evidence lane: screens fetch page 1 only (records beyond first 30 unreachable in its read), HTTP 403 shows sign-in copy, screens call only `transition_exact` as a write, and portal billing gates postdate the notes with no coverage ([p08-notes-evidence.md](p08-notes-evidence.md) §C LEGAL). `[UNVERIFIED]`
- `[UNVERIFIED]` The separate `legal-portal` crate has no P05 family row ([p08-notes-evidence.md](p08-notes-evidence.md) §C LEGAL; §A N9).

## MANUFACTURING

Release-notes draft (slice continued to live verification only):

- `[SLICE-PROVEN]` At fake-transport level: spec and scenario lists/records with create/review/calculate/cancel, recommendation review, and a full order-event record with nine gated writes, distinct 401/403 handling, strict parsing, and local draft validation (69 passed) ([p05-manufacturing.md §Recommendation: go / no-go for release review](p05-manufacturing.md); journey table [p05-manufacturing.md §Journey-to-evidence table](p05-manufacturing.md)).

Known issues (explicitly not included):

- `[UNVERIFIED]` NO-GO for release of the Manufacturing product, for route retirement, and for any certification claim; GO only to continue the slice into live verification ([p05-manufacturing.md §Recommendation: go / no-go for release review](p05-manufacturing.md)).
- `[UNVERIFIED]` The prior draft's K6 stub claim is contradicted: `get_spec`/`get_scenario` now derive records from filtered list calls, with residual derivation + pagination gaps, not zero-row error blocks ([p08-notes-evidence.md](p08-notes-evidence.md) §B2 K6 errata, Manufacturing item; §C MANUFACTURING). `[CONFLICT]` with [p08-notes.md](p08-notes.md) §2 K6.
- `[UNVERIFIED]` No live data round trip (zero tests against the real gateway/PostgreSQL) and no rendered-DOM proof ([p05-manufacturing.md §Recommendation: go / no-go for release review](p05-manufacturing.md); data round-trip statement [p05-manufacturing.md §Data round-trip statement](p05-manufacturing.md)).
- `[UNVERIFIED]` Evidence base uncommitted in the family text: standalone wiring, Shell wiring, and expanded `screen_tests.rs` are working-tree changes, not committed evidence until the lead integrates them ([p05-manufacturing.md §Recommendation: go / no-go for release review](p05-manufacturing.md)).
- `[UNVERIFIED]` J09 orders list, J14 settings, J15 posting settings, J16 initial-stock settings, and J01–J07 entry/launch semantics are absent or wiring-only; J17 `@record` resolution absent; Shell mounts no record screens ([p05-manufacturing.md §Recommendation: go / no-go for release review](p05-manufacturing.md)). Evidence lane counts `-05` absent 14 / covered 4 at slice time ([p08-notes-evidence.md](p08-notes-evidence.md) §C MANUFACTURING). `[DOCS-LAG]`
- `[UNVERIFIED]` Planning-owner pairing (manufacturing + planning) must be confirmed before any release claim ([p08-notes-evidence.md](p08-notes-evidence.md) §C MANUFACTURING).

## IT

Release-notes draft (pattern slice submitted for review only):

- `[SLICE-PROVEN]` Entries and assignments read pattern proven at the port layer (found, absent, malformed, denied, transport, local-validation states) against recording transport/mock ([p05-it.md §3.6 Recommendation](p05-it.md); journey table [p05-it.md §3.1 Journey-to-evidence table](p05-it.md)).
- `[UNVERIFIED]` No journey is fully covered: the slice proves two read surfaces (access entries, assignments), and every §2 journey is Partial or Absent against its inventoried form ([p05-it.md §3.1 Journey-to-evidence table](p05-it.md)).

Known issues (explicitly not included):

- `[UNVERIFIED]` Go for release review of the pattern slice; no-go for IT family release or certification ([p05-it.md §3.6 Recommendation](p05-it.md)).
- `[UNVERIFIED]` J03 organization kinds/workspace, J05 sections, J06 directory lists, J07 resources, J08 settings surfaces, and J09 group records with section mounts remain to build ([p05-it.md §3.6 Recommendation](p05-it.md); journey remainders [p05-it.md §3.1 Journey-to-evidence table](p05-it.md)).
- `[UNVERIFIED]` The family slice is read-only with no write of any kind, so no mutation round trip exists to prove ([p05-it.md §3.3 Data round trips](p05-it.md)). `[DOCS-LAG]` Evidence lane's HEAD read counts 37 default→HTTP overrides and screens calling 7 writes including `revoke_assignment`, `apply_access_change` ([p08-notes-evidence.md](p08-notes-evidence.md) §C IT). `[UNVERIFIED]`
- `[UNVERIFIED]` `get_assignment` derives from the unfiltered assignments list with duplicate check; there is no server by-id route, and records beyond the returned list read as absent ([p08-notes-evidence.md](p08-notes-evidence.md) §B2 K6 errata, IT item; family gaps [p05-it.md §3.4 Server gaps and template residuals](p05-it.md)).
- `[UNVERIFIED]` Neither Shell route is reachable by business roles today: `identity_access` section is granted to no ordinary business role and `iam.*` grants never yield the tile term ([p05-it.md §3.2 Allowed and denied roles](p05-it.md); [p08-notes-evidence.md](p08-notes-evidence.md) §C IT). Sharpest section-id case (N5).
- `[UNVERIFIED]` Live round trip still owed, including gateway header stamping for `/people/access/*` and `/iam/assignments`, which is unverified ([p05-it.md §3.6 Recommendation](p05-it.md); [p05-it.md §3.3 Data round trips](p05-it.md)).
- `[UNVERIFIED]` `ItSuite` (tabbed full app including `AiAdminSection`) has no consumer outside its crate in the evidence lane's read; draft notes must not imply IT AI admin is a supported feature while P07 is unproven ([p08-notes-evidence.md](p08-notes-evidence.md) §C IT).

## CRM

Release-notes draft (pattern slice submitted for review only):

- `[SLICE-PROVEN]` One repeatable read pattern: holding-scoped lead list + inline lead detail, and per-lead activity list + inline activity detail with two-hop single-activity derivation, with found/not-found/malformed/denied/transport states ([p05-crm.md §Recommendation: go / no-go for release review](p05-crm.md); journey table [p05-crm.md §Journey-to-evidence table](p05-crm.md)).

Known issues (explicitly not included):

- `[UNVERIFIED]` GO for release review of the pattern slice as a pattern; NO-GO for release of the CRM product, for route retirement, or for any certification claim ([p05-crm.md §Recommendation: go / no-go for release review](p05-crm.md)).
- `[UNVERIFIED]` No live data round trip: zero tests against the real gateway/PostgreSQL, and no write path exists in the family slice to round-trip (capture, qualify-once, win-against-confirmed-order, activity lifecycle unproven) ([p05-crm.md §Recommendation: go / no-go for release review](p05-crm.md); data round-trip statement [p05-crm.md §Data round-trip statement](p05-crm.md)). `[DOCS-LAG]` Evidence lane's HEAD read counts 9 default→HTTP overrides and screens calling lead/activity writes ([p08-notes-evidence.md](p08-notes-evidence.md) §C CRM). `[UNVERIFIED]`
- `[UNVERIFIED]` Coverage is J1/J2/J3 lead reads plus J6 activities read out of J1–J9; J4 prospects/identities, J5 capture, J6 commands, J7 identities, J8 reports, and J9 Today rows are absent remainders ([p05-crm.md §Recommendation: go / no-go for release review](p05-crm.md)).
- `[UNVERIFIED]` Missing single-activity GET forces the two-hop collaboration-lead derivation ([p05-crm.md §Recommendation: go / no-go for release review](p05-crm.md); server gaps [p05-crm.md §Known server gaps affecting journeys](p05-crm.md)). The prior draft's K6 stub claim for CRM activity is contradicted ([p08-notes-evidence.md](p08-notes-evidence.md) §B2 K6 errata, CRM item). `[CONFLICT]` with [p08-notes.md](p08-notes.md) §2 K6.
- `[UNVERIFIED]` Denied-role evidence is simulated (recorded 401/403), 403 renders misleading sign-in text, and no Shell-integration, drawer/deep-link, window-context, or accessibility evidence exists in the crate ([p05-crm.md §Recommendation: go / no-go for release review](p05-crm.md); roles [p05-crm.md §Allowed and denied roles](p05-crm.md)).
- `[UNVERIFIED]` CRM/CUSTOMER/SALES hub ownership (prospects/pipeline/follow-ups) is undecided at `-01`; draft release notes assign it nowhere ([p08-notes-evidence.md](p08-notes-evidence.md) §C CRM).
- `[UNVERIFIED]` Activities render inline under the picked lead in Shell and are unreachable standalone (`CrmHome` tiles only in the evidence read) ([p08-notes-evidence.md](p08-notes-evidence.md) §C CRM). `[DOCS-LAG]`

## CUSTOMER

Release-notes draft (expanded crate submitted for review only):

- `[SLICE-PROVEN]` Repeatable pattern across five ports at recording-transport level: holding-scoped directory/timeline/notes, bound-customer documents with acknowledgement/support/quick-access, ticket acknowledgement, PMS catalog/search/quote/reserve/manage/recover, fixed-shape public-form submit, and legal snapshot/enroll ([p05-customer.md §Recommendation: go / no-go for release review](p05-customer.md); journey table [p05-customer.md §Journey-to-evidence table](p05-customer.md)).

Known issues (explicitly not included):

- `[UNVERIFIED]` GO for release review of the expanded crate as recording-transport evidence; NO-GO for certification of the CUSTOMER family, for release, or for retirement of any TypeScript consumer ([p05-customer.md §Recommendation: go / no-go for release review](p05-customer.md)).
- `[UNVERIFIED]` No journey J1–J9 or B2 is complete as inventoried: J2 sign-in absent, J3 customer-portal enrollment absent (legal enroll only), J4 lacks upload/preview/download, J5 lacks ticket creation/reply, J6 lacks payment return, J7 lacks change/cancel, J9 lacks signing ([p05-customer.md §Recommendation: go / no-go for release review](p05-customer.md)).
- `[UNVERIFIED]` No live proof against the real gateway/PostgreSQL and no live allowed/denied role tested; no rendered-DOM or renderer-matrix evidence ([p05-customer.md §Recommendation: go / no-go for release review](p05-customer.md); data round-trip statement [p05-customer.md §Data round-trip statement](p05-customer.md); roles [p05-customer.md §Allowed and denied roles](p05-customer.md)).
- `[UNVERIFIED]` `get_doc` scans the full projection list (double-fetching from `DocList` by reading) and its 404 conflates unknown holding/host with absent document ([p05-customer.md §Recommendation: go / no-go for release review](p05-customer.md); server gaps [p05-customer.md §Server and port gaps affecting journeys](p05-customer.md)). The prior draft's K6 stub claim for customer doc is contradicted: `get_doc` derives from the `/customer-portal` projection list ([p08-notes-evidence.md](p08-notes-evidence.md) §B2 K6 errata, Customer item). `[CONFLICT]` with [p08-notes.md](p08-notes.md) §2 K6.
- `[UNVERIFIED]` Shell `CustomerPanel` directly renders only `CustomerHome`/`CustomerList`/`DocList` in the family text, while standalone wires all 12 screens plus public-link entry by reading ([p05-customer.md §Recommendation: go / no-go for release review](p05-customer.md)). Evidence lane: Shell is `customer_360` section-only, standalone is the richest public routing, and staff-vs-portal audience handling (auth stripped for public ports) is implemented behaviour the prior draft never describes ([p08-notes-evidence.md](p08-notes-evidence.md) §C CUSTOMER). `[DOCS-LAG]`
- `[UNVERIFIED]` Public-anonymous journeys must be proven without a holding session; the matrix/`-01` G6 single-writer pin is open ([p08-notes-evidence.md](p08-notes-evidence.md) §C CUSTOMER).

## Explicitly not included in any product above

- No general-availability, Community, or Enterprise release; no package publication, deployment, or approval decision ([p08-notes-evidence.md](p08-notes-evidence.md) §Overall result; [p08-notes.md](p08-notes.md) §4 Explicitly not included).
- `[UNVERIFIED]` No N/N−1 upgrade or restore support claim, no LAN second-device support claim, and no screen-reader/native-keyboard claim ([p08-notes-evidence.md](p08-notes-evidence.md) §E Coverage the draft gets right).
- `[UNVERIFIED]` No final CI result: CI stays deferred to the final gate, and a skipped or missing check is pending, never green ([p08-notes-evidence.md](p08-notes-evidence.md) §E Coverage the draft gets right).
- `[UNVERIFIED]` No P06 cross-server pairing claim and no P07 provider-setup claim (BYOK/local/metered configuration, approval workflow) beyond mock billing mechanism ([p08-notes-evidence.md](p08-notes-evidence.md) §B2 Missing known issues).

## Promotion checklist (lead-owned; all must hold before editing the banner)

1. Clean tree at one candidate SHA; no section of this draft may be quoted against HEAD until then ([p08-notes-evidence.md](p08-notes-evidence.md) §A N7, §D.4).
2. Composition build green `--locked` at that SHA in the Foundation container ([p08-notes-evidence.md](p08-notes-evidence.md) §A N2, §Blockers and executable next step).
3. `[UNVERIFIED]` Per-product `P08-UPGRADE` rehearsals with evidence-complete matrix rows, authenticated verify-plane probes and denial matrix, and executed-migration evidence separate from catalog enable ([p08-notes-evidence.md](p08-notes-evidence.md) §D.4; §B1.5).
4. `[CONFLICT]` Adjudicate every `[CONFLICT]`/`[DOCS-LAG]` mark above against a clean candidate before quoting either source.
5. Final CI gate pass on the candidate; one approval decision per product recorded outside this file; readiness alone never sets `approved` ([p08-notes-evidence.md](p08-notes-evidence.md) §D.4; [p08-notes.md](p08-notes.md) §4 Promotion checklist).




