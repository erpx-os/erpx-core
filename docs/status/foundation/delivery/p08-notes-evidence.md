# P08-NOTES evidence · Release notes, install guide, and known issues vs implemented behaviour

Lane: `P08-NOTES` (evidence only). Document under test: [p08-notes.md](p08-notes.md)
(draft Community beta notes, unreleased). This file verifies that draft against
implemented behaviour and lists coverage gaps per product. It edits no code,
no queue state, and no release material. Development readiness never implies
release approval (see [GOAL.md](../../../../GOAL.md) P08 row and
[p08-matrix.md](p08-matrix.md) section 1.3).

## Overall result

- **The draft's safety posture is correct; its inventory is stale and
  materially incomplete.** "Draft only, no release, no product approved,
  approvals `not-submitted`, 0 of 216 matrix cells pass" all still hold at HEAD
  (see [p08-upgrade-evidence.md](p08-upgrade-evidence.md)). Nothing in the draft
  over-claims a release. The gaps below are therefore omissions and stale
  counts, not false release claims — except two places where the draft states
  browser/platform behaviour that live code has since contradicted or removed
  (gaps N3 and N8).
- **Base drift:** the draft was written at
  `70f30863dc4801a700a0d11fe44b29b7dacb2876` (2026-12-17). HEAD is
  `6777bc0fd500ca4a67e1f903b378ca71992503be`. Queue counts, task states, port
  surfaces, and milestone batches have all moved (section A).
- **Dirty tree:** 175 `git status --short` entries at writing time, including
  53 files under `products/` (+18,046 lines). No run in this lane binds to a
  clean candidate SHA. Implemented-behaviour claims below are read from
  committed HEAD (`git show HEAD:<path>`) unless marked dirty-tree; dirty-tree
  expansions earn no credit and must not be described as shipped behaviour.
- **Per-product coverage is the largest omission.** The draft carries one
  shared product bullet (its section 4) plus one generic stub sentence (K6).
  Every family's `-05` submission records absent journeys, unmounted screens,
  derivation caveats, and a NO-GO for family certification (section C). None
  of that per-family remainder reaches the draft's install guide, known
  issues, or issue template.

Verdict vocabulary: `CONFIRMED` (holds live) · `PARTIAL` (holds with material
caveat) · `STALE` (was true at draft base, drifted) · `CONTRADICTED` (wrong
today at HEAD) · `OMITTED` (implemented behaviour or open remainder with no
coverage in the draft).

## Evidence header

```text
candidate_sha (HEAD): 6777bc0fd500ca4a67e1f903b378ca71992503be
draft_base_sha: 70f30863dc4801a700a0d11fe44b29b7dacb2876
branch: codex/erpx-dioxus-foundation
git_status_short: 175 entries (dirty; products/ expansions uncommitted)
queue_live: 141 tasks — 60 done / 66 review / 7 in_progress / 6 planned /
  1 blocked (P03-QUALITY) / 1 waived
queue_rehearsal_paths: platform/catalog, ops/macos/install-local-api.sh,
  docs/status/foundation/queue.json clean vs HEAD
tester: P08-NOTES evidence worker lane   reviewer: foundation lead (pending)
```

Execution environment for the one cargo command issued by this lane: Docker
context `colima-erpx-foundation`, `ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1`,
`docker-compose -f .devcontainer/foundation/compose.yaml exec -T workspace`
in `/workspace/erpx`, with `ERPX_BUN_BIN=/usr/local/bin/bun` and
`CARGO_BUILD_JOBS=1`. No cargo ran on the host. All other checks were static
reads (`git show HEAD:`, file reads) on the host, which run no build.
Container result: `rustc 1.99.1` / `cargo 1.99.1` / HEAD confirmed in-container;
`cargo check --locked -p erpx-platform-composition` failed on the live tree
(12 lib errors; see N2 and Container run record).

## A. Cross-cutting gaps

| ID | Gap | Verdict |
| --- | --- | --- |
| N1 | Draft SHA, queue counts, and task states are stale. Draft banner: 43 done / 82 review / 4 in progress / 10 planned. Live queue: 60 / 66 / 7 / 6 planned, still 1 blocked + 1 waived. `P08-NOTES` itself is `review`, `P08-UPGRADE` is `in_progress` (draft header says both `planned`-era state), `P03-CUT` and `P03-CAT` are `done` (draft says `P03-CAT` in review), `P04-LOGIN` is `done`, `P04-SHELL`/`P04-LOCAL`/`P04-READY` are `review` (draft section 4 implies earlier states). | STALE |
| N2 | The draft never states whether the `erpx-server` binary behind its install guide (section 1.2/1.3) builds at HEAD. The sibling lane at this same HEAD records `erpx-platform-composition` failing to compile (`E0106` present at committed HEAD in `pair_field_masking.rs`, plus follow-on dirty-tree errors) in [p04-ready-evidence.md](p04-ready-evidence.md) commands 5–7, which blocks re-confirming first-admin (C1), Local (C9), and LAN (C11) composition tests. This lane's own container check confirms the failure on the live tree (HEAD plus 175 dirty entries): `cargo check --locked -p erpx-platform-composition` failed with 12 errors in the lib (e.g. `E0271` at `project_read.rs:323`, missing-argument error at `:294`; full record in Container run record), so the binary cannot be built from the tree as found. Attribution between committed HEAD and concurrent WIP in those wave files is not separable here. Until a clean-tree `--locked` build is receipted, every executable command in draft sections 1.2–1.3 is carried evidence, not current-HEAD proof. | OMITTED (blocker) |
| N3 | Signed-package install/verification is absent from the install guide. There is no operator CLI for catalog install/enable (library-only crate, [platform/catalog/Cargo.toml](../../../../platform/catalog/Cargo.toml)); the HTTP verify plane's default routers now deny anonymous calls with `503 CATALOG_VERIFY_LEGACY_UNAVAILABLE` ([catalog_verify.rs](../../../../platform/composition/src/catalog_verify.rs) `router()`/`denied_router()` at HEAD), and verdicts require the authenticated Holding-bound router mounted in the private-development composition. The draft's section 1.4 warns only that a `dx build` artifact is not a supported install; it gives evaluators no path — because none is executable anonymously today — and never names the verify route, trust config env `ERPX_CATALOG_TRUST_CONFIG`, snapshot freshness, or the fact that catalog `enable` does not run product data migrations ([p08-upgrade.md](p08-upgrade.md) sections 1, 6.1; [p08-upgrade-evidence.md](p08-upgrade-evidence.md) sections 1, 6). | OMITTED |
| N4 | Standalone vs Shell reachability is undescribed. At HEAD every standalone launcher wrapper mounts only the family `*Home` screen (`apps/launcher/src/<family>.rs`), with four exceptions: ASSETS mounts a stacked `AssetsStandalone` (Home + Asset/Work/Plan/Financial lists), CUSTOMER mounts `CustomerHomeWithPorts` plus public-route handling, MANUFACTURING also mounts `SpecList`/`ScenarioList`, RECRUIT also mounts `RequisitionList`, SERVICE also mounts `JobList`/`ExceptionList`. Shell panels (`platform/ui/src/foundation.rs` at HEAD: `FinancePanel` :2861 through `AppsPanel` :3902) stack Home + two lists on one page; only Finance accepts a deep-link record parameter. Consequences the draft never states: most write/record screens committed inside product crates are unreachable standalone; Finance's tabbed `FinanceApp` and IT's `ItSuite` root components have no consumer outside their crates; PMS port write methods have no screen caller at all. | OMITTED |
| N5 | Shell entitlement by server section id is undescribed. Activation predicates key on registry section ids that differ from family codes for 8 of 18 families (`customer_active`→`customer_360`, `it_active`→`identity_access`, `people_active`→`people_payroll`, `supply_active`→`procurement`, `learn_active`→`learning`, `recruit_active`→`talent`, `service_active`→`field_service`, `apps_active`→`collaboration`; `foundation.rs` HEAD :415–581). Most destinations are reachable by section only (the tile term never equals the section id); the draft's issue template (its section 3) asks only for the 18-family code, so a "destination never appears" report cannot be routed. See also K6 errata (section B). | OMITTED |
| N6 | Post-submission port expansion is unrecorded. Each `-05` submission describes a 4-method read-only slice. At HEAD every family port declares those required reads plus 0–37 default methods that the HTTP port now overrides with real calls (audit method in section C header; e.g. FINANCE 17 overrides incl. `create_journal`/`post_journal`, SUPPORT 32, IT 37), and screens call writes in 17 of 18 families (PMS excepted). The draft neither claims nor bounds this surface, and the `-05` docs have not been re-issued for it, so neither document tells an evaluator which writes are actually reachable (see N4) or proven. Dirty-tree expansions beyond HEAD (53 files) must not be read as behaviour either. | OMITTED / STALE docs |
| N7 | No clean candidate exists to bind notes to. The draft banner SHA predates 263+ commits already counted by [p08-upgrade-evidence.md](p08-upgrade-evidence.md), and the working tree is dirty. Draft section 4 already requires promotion against a reviewed candidate; add: no section of the draft may be quoted against HEAD until the tree is clean at one SHA and the container build (N2) is green there. | PARTIAL (rule present, state missing) |
| N8 | `P03-CAT` queue/doc divergence is invisible in the draft. Queue says `done`; [p03.md](p03.md) P03-CAT still carries the unchecked item "Provide trusted keys and current revocation data, and open an independently built product from the running Shell" and states the fixture "proves the registry contract only." K3 in the draft ("signed independent-product Shell launch with real publisher keys … open") matches the doc, not the queue. The draft should name the divergence instead of letting either source read as settled. | CONTRADICTED (sources disagree) |
| N9 | Extra Dioxus product crates outside the 18 families — `account`, `admin`, `booking`, `forms`, `legal-portal`, `portal` (each with `src/port.rs` at HEAD) — have no matrix rows, no draft coverage, and no issue-template routing ("18-family code, or CORE" does not obviously cover them). [p08-matrix.md](p08-matrix.md) section 1.1 deliberately excludes Booking/Forms/Portal as ownerless gaps; the draft should say the same so beta reports against them are triaged, not lost. | OMITTED |
| N10 | Support instructions required by the GOAL P08 row ("release notes, known issues and support instructions") reduce in the draft to one routing paragraph. There is no per-product owner/publisher channel (matrix gap G12 in [p08-matrix.md](p08-matrix.md)), no statement of what evidence the lead needs beyond the template, and no handling rule for reports against dirty-tree-only behaviour (N6/N7). | OMITTED |

## B. Section errata for the draft

### B1. Install guide (draft section 1)

Confirmed as written: Dev Container first; ports `3000`/`3001`/`8080` untouched;
owned apps `3200`–`3299`; synthetic-only evaluation; installer `--dry-run` /
`--verify` read-only and mutually exclusive with `--load`
([install-local-api.sh](../../../../ops/macos/install-local-api.sh) usage and
refusals :227, :230 at HEAD); foreign-cluster marker refusal; live `--load`
blocker (K2). Gaps, in draft order:

1. **Section 1.1 command form.** The draft prescribes
   `docker compose … exec -T workspace`. On the operator Mac the Compose plugin
   is absent (`docker: unknown command: docker compose`, recorded in
   [p08-upgrade-evidence.md](p08-upgrade-evidence.md)); the working form is
   standalone `docker-compose`. The draft also derives
   `ERPX_FOUNDATION_KEY` by `cksum`, which selects different named volumes
   than the operator key `checkout-arch-rust1.99.1` required by
   [compose.yaml](../../../../.devcontainer/foundation/compose.yaml). Either
   is valid Compose usage; the guide must say the key selects the project and
   must offer the fallback, or evaluators will silently build in a second
   workspace. Draft omits `CARGO_BUILD_JOBS=1` / `--locked` discipline for
   shared-tree runs.
2. **Section 1.2 prerequisites.** Draft lists toolchain + PostgreSQL tools +
   `openssl` + free `127.0.0.1:5432`. Live installer additionally requires:
   macOS host (real install aborts off macOS / inside a dev workspace), a
   built `erpx-server` binary (`/usr/local/bin/erpx-server` default or
   `--binary`), PostgreSQL **18** specifically (aborts otherwise), and it
   offers `--database-port` 5432-or-ephemeral (49152–65535), `--listen`
   (default `127.0.0.1:3320` — outside the draft's `3200`–`3299` owned-app
   range, worth one clarifying sentence), `--data-home`, and
   `--read-databases` (4-DB setup). None appears in the draft; a reader
   following only the draft cannot complete a preview on a machine without a
   prebuilt server binary. Distinct `erpx_local_control` /
   `erpx_local_holding` databases and the exact-match `LocalApiConfiguration::parse`
   refusal (development/staging/test-shaped homes refused) are confirmed.
3. **Section 1.3 first-admin invocation.** Draft names the env password and
   three typed codes (`FIRST_ADMIN_PASSWORD_REQUIRED`,
   `PRIVATE_ABSOLUTE_API_CONFIGURATION_REQUIRED`, `FIRST_ADMIN_EXISTS` — all
   present at HEAD) but never writes the command. Live parser requires exactly
   `erpx-server first-admin (--development-config|--local-config) <absolute-path> --email <addr> --name <name>`
   ([main.rs](../../../../platform/composition/src/main.rs) `parse_first_admin`
   at HEAD :630). Also unmentioned: `FIRST_ADMIN_EMAIL_EXISTS` and
   `FIRST_ADMIN_VALIDITY_UNAVAILABLE`. The C1/C2/C3 proof status in the draft
   (item 1.3 + K1) matches the 2026-12-17 integration re-score but not the
   later same-HEAD lane verdict (2 PASS / 1 FAIL / 8 UNVERIFIED in
   [p04-ready-evidence.md](p04-ready-evidence.md), C10 FAIL); the draft should
   cite the stricter lane or hold both with dates.
4. **Section 1.4 web builds.** Confirmed: no bundle mount in `local-api`, no
   loopback holding slug (`slug_for_host` returns `None` for loopback at HEAD),
   fingerprint pinning implemented client-side. Omitted: the development
   gateway serving contract (`/blitz/` + `/dom/` fallback,
   [FALLBACK.md](../../../../apps/launcher/FALLBACK.md)) is a *development*
   path only and must not be presented as a Local install path; exhaustive
   renderer/architecture evidence rules live in
   [p08-matrix.md](p08-matrix.md) section 1.1 and are not summarised.
5. **Section 1.5 promotion bar.** Confirmed direction, incomplete list: add
   interrupted-upgrade retention, rollback re-verification, denial probes
   (N−2/N+1/unsigned/digest/dependency) recorded per sub-result, executed
   data-migration evidence separate from catalog enable, and the final-CI
   candidate rule ([GOAL.md](../../../../GOAL.md) final-CI entry;
   [p08-upgrade.md](p08-upgrade.md) sections 1, 4–8). The draft's "all 12
   cells pass" is necessary but not sufficient as stated.

### B2. Known issues K1–K8 (draft section 2)

| ID | Draft claim | Live verdict |
| --- | --- | --- |
| K1 | P04-READY 3 proven / 8 partial / 0 open; real-build rows lack receipts. | PARTIAL. Matches integration re-score (2026-12-17). Superseded in strictness by [p04-ready-evidence.md](p04-ready-evidence.md) at HEAD: 2 PASS (C2, C3) / 1 FAIL (C10 web-from-Local leg code-absent) / 8 UNVERIFIED, `P04-READY` still `review`. "0 open" overstates C10 today. |
| K2 | Installer never run live on clean Mac; round trip + launchd unproven. | CONFIRMED. No `--load` receipt exists; dry-run receipted in-container by sibling lanes. Add N2 (server binary build) as a predecessor blocker. |
| K3 | `P03-QUALITY` blocked, `P03-DEV` in progress, `P03-RENDER`/`P03-CAT` in review. | STALE in part. `P03-QUALITY` blocked ✓, `P03-DEV` in_progress ✓ (native AMD64 + WSL 2 + editor attach still open per [p03.md](p03.md)), `P03-RENDER` review ✓, `P03-CAT` now `done` in queue with doc divergence (N8). |
| K4 | LAN pinning implemented; second-device join + expiry/revoke/close denials unproven; IPv6 unmentioned. | PARTIAL. Confirmed, plus: every IPv6 address is refused by code (`validate_lan_address`), and composition LAN tests currently cannot run (N2). Draft should state the IPv6 refusal as behaviour, not absence of evidence. |
| K5 | Screen reader / native focus / long-session unproven; Blitz no semantics; `focus_id` no-op off wasm. | CONFIRMED. Matches [p03.md](p03.md) P03-RENDER unchecked item. Add: release bundle sizes are recorded but the macOS GUI app was not launched in that environment. |
| K6 | Record stubs (manufacturing spec/scenario, CRM activity, customer doc, IT assignment error with zero rows); POS needs signed stamp; sections `identity_access`/`learning`/`talent` granted to no business role. | CONTRADICTED as written at HEAD; see below. |
| K7 | No N/N−1 rehearsal; 216 cells 0 pass; legacy builder proves only retained runtime. | CONFIRMED. Authority: [p08-upgrade-evidence.md](p08-upgrade-evidence.md) (catalog filters green as diagnostics on dirty tree; verify plane contradicted as anonymous; data plane blocked-not-run). |
| K8 | Next.js retirement incomplete. | CONFIRMED, understated. Counted standing: **0 of 1681 cases proven** (verified + signed off), 121 with a recorded owner, 1560 without ([p05-exit-owners.md](p05-exit-owners.md) headline at HEAD); step-4 live read proofs exist for 18/18 families at adapter level with 5 families compile-proven/live-pending in the counted table ([p05-exit-next.md](p05-exit-next.md) section 27). The draft's one-liner hides that retirement is blocked on proof wiring and 55 `@erpx/platform-workplace` consumers, not only on deleting runtimes. |

K6 errata, item by item (all at committed HEAD):

- Manufacturing `get_spec`/`get_scenario`: **no longer Unavailable stubs.**
  `HttpManufacturingPort` derives records from filtered list calls
  (`/manufacturing/specifications?specification={id}`,
  `/planning/workspace?scenario={id}`) with client-side pick/duplicate checks.
  Residual gap is derivation + pagination, not zero-row error blocks.
- CRM `get_activity`: derives the lead via collaboration lookup, then filters
  `/activities?leadId={}`; duplicate ids fail `Unavailable`. Not a stub.
- Customer `get_doc`: derives from the `/customer-portal` projection list.
  Not a stub. Residual gap: list-derivation without a by-id route.
- IT `get_assignment`: derives from the unfiltered `/iam/assignments` list
  with duplicate check. Not a stub. Residual gap: no server by-id route;
  records beyond the returned list read as absent.
- POS signed stamp: **diagnosis corrected.** The server derives module/
  destination from the matched route and device proof from the
  `__Host-erpx-product` cookie verified against the DB session; it never reads
  a client stamp from the wire. The client stamp now exists anyway
  (`x-erpx-context-module/-destination/-proof`; Batch BB in
  [muse-handoff.md](muse-handoff.md)), and beta admission for `pos` landed
  (Batch BC; `"pos"` in `beta_destination_allowed` api list at HEAD).
  Remaining POS condition is a valid product session, already covered by K1 —
  the draft's "need the stamp before records return" should be deleted.
- Ungranted sections: **overstated for `learning`/`talent`.** Section routes
  (`learning`, `talent`, `identity_access` modules) are carried by no business
  role (first-admin only for `learning`), but tile routes are genuinely
  reachable: LEARN via `learning.documents.read/manage`
  (holding_owner/hr_admin/people_manager), RECRUIT via
  `talent.documents.read`. Only IT's `identity_access` has neither route
  today (`iam.*` grants never yield the tile term). Per-family reachability
  is tabled in section C; the draft's blanket sentence should be replaced.

Missing known issues (no K-number today): N2 build state; N3 verify-plane
authentication + no executed migrations on catalog enable; N4 standalone /
Shell reachability limits; N5 section-id entitlement surprises; per-family
NO-GO remainders (section C); P06 cross-server leg (`P06-LINK` in progress
with no pairing runtime, `P06-OFF` planned — draft section 4 mentions states
but K-list carries no P06 entry); P07 provider setup (BYOK/local/metered
configuration, approval workflow) unproven beyond mock billing mechanism.

## C. Gaps per product

Method for port/surface counts: committed HEAD file
`products/<family>/ui*/src/port.rs` parsed for required trait methods vs
default-bodied methods, cross-checked against `fn` overrides in
`impl <Family>Port for Http<Family>Port`; screens scanned at HEAD for write
method calls; standalone mount read in `apps/launcher/src/<family>.rs`;
Shell panel + predicate read in `platform/ui/src/foundation.rs` at HEAD.
"REQ n" = required methods; "DFT→HTTP n" = default methods the HTTP port
overrides (default body is an error return; override presence proves a call
shape exists, not a live round trip). Every family's `-04` sweep and `-05`
submission ran recording-transport/mock tests only — no live
Dioxus→Rust→PostgreSQL round trip, browser render, or role matrix is claimed
for any family below, and the draft must say so per family instead of once.

Shared to all 18 unless a block says otherwise: `-01` done, `-02`/`-03`/`-05`
in `review`, approval `not-submitted`, 0/12 cells pass; standalone mounts
`*Home` only; Shell stacks Home + two lists; component rendering unproven
(port/helper tests only at `-05` time).

### CORE (Account / Holding / Shell) — prerequisite gate, not a 19th product

- Queue: `P03-CUT` done (residual: holding-host sign-out via gateway returns
  bootstrap-gate `404`; account sign-out revocation proven instead),
  `P03-CAT` done vs unchecked doc item (N8), `P03-DEV` in_progress (native
  Linux AMD64 + WSL 2 + editor attach open; emulation numbers must not be
  reported as native), `P03-RENDER` review (screen-reader/native-focus/
  long-session bullet open), `P03-QUALITY` blocked; `P04-LOGIN` done,
  `P04-SHELL`/`P04-LOCAL`/`P04-READY` review.
- Draft coverage: K1/K3/K5 name the blockers but cite stale counts (B2).
  Missing: C10 FAIL leg, N2 binary build, per-mode (Local/Server/LAN) install
  instructions beyond Local preview, and any statement that Shell opening of
  a catalog-installed independent product from the running host is unproven
  ([app.md](../contracts/app.md) Limitations, via [p08-upgrade.md](p08-upgrade.md)
  section 1).

### APPS (`products/apps/ui-dioxus`, crate `erpx-apps-product-ui`)

- Queue: `-04` **review** (one of only two families not `done`).
- HEAD port: REQ 17 (posts/notices reads + published-menu submit, comment/
  post/notice publishes, reaction/follow/notification writes, milestones
  list) — the widest required surface; screens call 8 writes. `-05` doc still
  describes the earlier 4-read slice; docs lag HEAD.
- Shell: `collaboration` section-only (N5). Standalone: `AppsHome` tiles only.
- Draft gap: `-05` absent remainder covers J1–J4 entry/shell/role flows and
  J7 Work (13 intents), J8 Calendar, J9 Knowledge/handbook, J11 Insights,
  J12 Leave/Overtime remnants. Post-slice screens (`PostActions`,
  `PostComments`, `MenuForm`, `NotificationList`) have no `-04`/`-05`
  journey table. No per-family known issue exists in the draft.

### POS (`products/pos/ui`)

- Queue: `-04` **review**.
- HEAD port: REQ 4; DFT→HTTP 14 (ticket, line/payment commands, returns/
  refunds, kitchen). Screens call `complete_sale`, `set_line_qty`,
  `approve_refund`, `reject_refund`, `transition_kitchen`; `CashTicket` plus
  Sale/Shift/Kitchen/History screens exist.
- Shell: `pos` section/tile both keyed `pos`. Standalone: `PosHome` only
  (tiles), so cashier flows are Shell-list-internal at best.
- Draft gap: K6 POS clause contradicted (B2). Unstated: reads/writes still
  require a valid product session + beta admission (now landed); no live
  till/payment round trip; `-05` absent rows 15 (sale lifecycle, payments,
  kitchen commands beyond slice, Stripe/Files boundaries).

### PMS (`products/pms/ui`)

- HEAD port: REQ 4; DFT→HTTP 17 overridden, but **screens call no writes** —
  port capability without UI reachability. Screens are boards/lists
  (`RoomList`, `StayList`, `Housekeeping`, `NightAudit`, `Cashier`, `Today`,
  `Reservations`).
- Shell: `pms` both routes. Standalone: `PmsHome` only.
- Draft gap: J-04–J-14/J-18 commands, J-16 Today, J-19 public booking absent
  at `-05`; booking ownership (CUSTOMER vs PMS) undecided; 232–233 trace
  cases still not verified ([p05-pms.md](p05-pms.md) recommendation;
  [p05-exit-next.md](p05-exit-next.md) section 27). None reaches the draft.

### FINANCE (`products/finance/ui`)

- Queue: `-04` done. HEAD port: REQ 4; DFT→HTTP 17 (invoice void, chart/
  period/account lists, journal create/edit/reverse/post, bank match/
  reconcile, refunds). Screens call 6 writes; `JournalCreate` reachable via
  `JournalList` (Shell) and the unmounted `FinanceApp` tabs.
- Shell: `finance` both routes; only panel with a deep-link record parameter
  (`FinanceRecord::Invoice/Journal`). Standalone: `FinanceHome` tiles +
  embedded `BankReconcileView` only; `FinanceApp` has no consumer outside the
  crate (N4).
- Draft gap: `-05` absent rows 18 of 27 journeys (cash, reports, setup, tax,
  hotel/restaurant accounting, entry chain). Server notes: journal detail
  denies secondary-book journals the list includes; invoice by-id route added
  after `-05` (commit `879d637a48`) — `-05` text lags. No live money round
  trip exists; draft release notes must not imply finance writes are proven.

### PEOPLE (`products/people/ui-dioxus`)

- Queue: `-04` done (lead acceptance: 44 tests slice-pass). HEAD port: REQ 4;
  DFT→HTTP 18 (leave/overtime commands, payslips, benefits). Screens call
  `create_leave`, `decide_leave`, `create_overtime`.
- Shell: `people_payroll` section-only. Standalone: `PeopleHome` only.
- Draft gap: `-05` NO-GO lists J01/J03–J10/J12–J16 + Shell task surface
  absent; server gaps (detail `branch_name` absent so UI shows branch id,
  payment-only run net in sibling field, branch-header translation presumed,
  >2000-runs error) in [p05-people.md](p05-people.md) section 7.4. Payroll
  lifecycle writes unproven live. Draft has no PEOPLE entry.

### SALES (`products/sales/ui`)

- Queue: `-04` done. HEAD port: REQ 4; DFT→HTTP 18 (transitions, pricing,
  service catalogue, followups). Screens call 8 writes.
- Shell: `sales` both routes (section `sales`; no `sales.read` permission —
  capabilities are `sales.quotes`/`sales.orders`, Batch S in
  [muse-handoff.md](muse-handoff.md)). Standalone: `SalesHome` only.
- Draft gap: J01/J02/J05–J11/B01–B05 absent at `-05`; J03/J04 first-page
  reads only (no filters/pagination/drawer); detail Counterparty blank until
  Commerce wire carries `party_name`. Unstated in draft.

### SUPPLY (`products/supply/ui-dioxus`)

- Queue: `-04` done. HEAD port: REQ 4; DFT→HTTP 19 (availability/movements,
  RFQ create/act, bill decide, stock counts, promises, transfers). Screens
  call 6 writes across many journey components.
- Shell: `procurement` section-only. Standalone: `SupplyHome` only.
- Draft gap: largest `-05` absent count (23 rows; covered slice 3). No live
  procurement round trip; Commerce–Inventory–Finance transaction order
  frozen on paper only. Draft has no SUPPLY entry.

### ASSETS (`products/assets/ui`)

- Queue: `-04` done. HEAD port: REQ 4; DFT→HTTP 28 (register writes,
  retirement pair, work lifecycle, plans, financial list/detail). Screens
  call `create_asset`, `create_work`, `create_plan`, `complete_work`,
  `approve_retirement`.
- Shell: `assets` both routes. Standalone: **exception** — `AssetsStandalone`
  stacks Home + Asset/Work/Plan/Financial lists (fullest standalone mount).
- Draft gap: `-05` absent 11 / partial 6 rows (documents, issue handoff,
  accounting workspace, plan detail at slice time). HEAD financial/plan
  overrides postdate `-05`; docs lag. No preventive-scheduler claim may be
  made (generation is a port call, scheduler unproven).

### PROJECTS (`products/projects/ui`)

- Queue: `-04` done. HEAD port: REQ 4; DFT→HTTP 12 (members, save/transition,
  milestones, work logs, cost allocations/decisions). Screens call 7 writes.
- Shell: `projects` both routes, but `MilestoneList`/`WbsRecord` need a
  parent project id and remain standalone-only surfaces (no fabricated id in
  Shell). Standalone: `ProjectsHome` only, so even standalone cannot reach
  milestones without a picked project path — state this precisely.
- Draft gap: `-05` absent 8 / partial 5 rows. Handoff Batch V records the
  parent-id limit; draft never mentions it.

### RECRUIT (`products/recruit/ui-dioxus`)

- Queue: `-04` done. HEAD port: REQ 5; DFT→HTTP 12 (requisition/candidate/
  application/proposal/offer writes, privacy). Screens call 10 writes.
- Shell: `talent` — tile reachable via `talent.documents.read`, section
  ungranted to business roles today. Standalone: `RecruitHome` +
  `RequisitionList`.
- Draft gap: `-05` absent 11 / partial 4. Browser detail headers are now
  translated server-side (Batch BH middleware), but the DB-backed
  happy-path + foreign-company-denial proof is still owed per handoff —
  draft must not present application detail as live-proven.

### LEARN (`products/learn/ui-dioxus`)

- Queue: `-04` done. HEAD port: REQ 4; DFT→HTTP 18 (personal list, detail,
  assignment/course commands, certificate revoke, eligibility, worker
  startup). Screens call 6 writes.
- Shell: `learning` — tile reachable via `learning.documents.*`, section
  first-admin only (B2/K6). Standalone: `LearnHome` only (`apps/learn` has
  no Dioxus host entry beyond the launcher selection).
- Draft gap: `-05` absent 9 / partial 4 (personal list never sent at slice
  time — HEAD override postdates it, docs lag; settings/worker-startup,
  documents/certificates, `@record` parity open). Draft's blanket
  "learning granted to no role" misdirects LEARN reports (B2).

### SUPPORT (`products/support/ui`)

- Queue: `-04` done. HEAD port: REQ 4; DFT→HTTP 32 — largest override set
  (ticket/incident/session/SLA/evidence/portal/service-team workspaces +
  keyed writes). Screens call 12 writes; Session/SLA screens exist at HEAD.
- Shell: `support` both routes (`support.read` real). Standalone:
  `SupportHome` only.
- Draft gap: `-05` absent 5 rows at slice time (sessions/SLA/evidence kinds
  + writes). HEAD surface far exceeds the `-05` table with no updated
  journey evidence; live desk round trip unproven. Draft silent.

### SERVICE (`products/service/ui-dioxus`)

- Queue: `-04` done. HEAD port: REQ 9 (widest reads: jobs, exceptions,
  details, roster/support/context); DFT→HTTP 8 (reserve, visit/exception
  actions, billing release). Screens call `complete_visit`, `reserve_part`.
- Shell: `field_service` section-only; IAM catalog has no field-service
  entry (seed/test grants only). Standalone: Home + `JobList` +
  `ExceptionList`.
- Draft gap: `-05` absent 7 / covered 3. Entitlement surprise (N5) is
  sharpest here: a correctly granted field-service user may still see no
  destination. Draft never names `field_service`.

### LEGAL (`products/legal/ui`)

- Queue: `-04` done (lead acceptance 35 tests slice-pass). HEAD port: REQ 2
  generic (`list_kind`/`get_kind` over 12 kinds); DFT→HTTP 14 via generic
  exact-kind operations; `list_requests/get_request/list_contracts/
  get_contract` are delegating defaults (not stubs). Screens call only
  `transition_exact` as a write.
- Shell: `legal` both routes genuinely reachable. Standalone: `LegalHome`
  only. Separate `products/legal-portal/ui-dioxus` crate (shares/enroll/
  preferences/commands) has no P05 family row (N9).
- Draft gap: at `-05`, 10 remaining kinds + citations + five tools +
  mine/deadlines + entry/shell + pane variants blocked family release;
  portal scope J28–J30 undecided; screens fetch page 1 only (records beyond
  first 30 unreachable); HTTP 403 shows sign-in copy. HEAD adds portal
  billing gates (HEAD commit) with no notes coverage. Draft silent.

### MANUFACTURING (`products/manufacturing/ui`)

- Queue: `-04` done. HEAD port: REQ 4; DFT→HTTP 19 (spec create/review,
  scenario calculate/cancel, recommendations, full order lifecycle).
  Screens call `create_spec`, `reserve_order`, `complete_order_operation`.
- Shell: `manufacturing` both routes (capabilities `manufacturing.bom` etc.;
  no `manufacturing.read`). Standalone: Home + `SpecList` + `ScenarioList`.
- Draft gap: K6 stub claim contradicted (B2) — records now derive from
  filtered lists. `-05` absent 14 / covered 4 at slice time; order lifecycle
  screens postdate it. Planning-owner pairing (manufacturing + planning)
  must be confirmed before any release claim; draft silent.

### IT (`products/it/ui`)

- Queue: `-04` done. HEAD port: REQ 4; DFT→HTTP 37 (access snapshot/preview/
  apply, agents, approvals, AI admin, notifications, executive reports,
  readiness/usage). Screens call 7 writes incl. `revoke_assignment`,
  `apply_access_change`.
- Shell: `identity_access` — **neither route reachable by business roles
  today** (B2). `ItSuite` (tabbed full app incl. `AiAdminSection`) has no
  consumer outside the crate. Standalone: `ItHome` only.
- Draft gap: `-05` verdict "no journey fully covered" (2 read surfaces,
  Partial/Absent everywhere; J05 explorer sections absent; directory
  Preview→Apply/provisioning/GPO/IAM writes absent at slice time).
  `get_assignment` list-derivation caveat (B2). P07 AI-admin screens exist
  in-crate with P07 still unproven — draft must not imply IT AI admin is a
  supported feature. Sharpest N5 case; draft silent.

### CRM (`products/crm/ui`)

- Queue: `-04` done (35 tests incl. inline activities). HEAD port: REQ 4;
  DFT→HTTP 9 (opportunity, qualify, capture/create lead, activity
  create/change). Screens call `create_lead`, `change_opportunity`,
  `create_activity`, `change_activity`.
- Shell: `crm` section-only via `module.crm.read` (no `crm.*` IAM grant;
  tile branch unreachable). Activities render inline under the picked lead
  in `LeadList` (Batch BF correction) — reachable in Shell, unreachable
  standalone (`CrmHome` tiles only). Standalone: `CrmHome` only.
- Draft gap: `-05` absent 6 / covered 4 (prospects J4 absent, section URLs/
  drawer absent). K6 stub claim contradicted (B2). CRM/CUSTOMER/SALES hub
  ownership (prospects/pipeline/follow-ups) undecided at `-01` — draft
  release notes assign it nowhere.

### CUSTOMER (`products/customer/ui`)

- Queue: `-04` done. HEAD port: REQ 5; DFT→HTTP 15 (acknowledge, support
  request/evidence, organizations, notes, sub-port accessors). Screens call
  only `acknowledge_delivery` as a write; `CustomerHomeWithPorts` +
  `CustomerPublicRoute` add booking/form/legal-enroll public surfaces via
  sibling ports (`booking`, `forms`, `legal-portal` crates, N9).
- Shell: `customer_360` section-only (sole grant `module.customer_360.read`
  yields tile term `module`). Standalone: richest public routing (scoped
  public routes render; unknown/mis-scoped routes render unavailable;
  unknown routes fall back home).
- Draft gap: `-05` absent 10 / partial 3 (enrollment, tickets, PMS booking,
  public forms, legal shares, binding admin all absent in-crate at slice
  time). K6 stub claim contradicted (B2). Staff-vs-portal audience handling
  (cookie/auth headers stripped for public ports in launcher) is implemented
  behaviour the draft never describes; public-anonymous journeys must be
  proven without a holding session (matrix/`-01` G6 single-writer pin open).

## D. Release notes and issue template (draft sections 3–4)

Release notes (draft section 4) errata:

1. Banner SHA `70f30863…` and queue sentence (43/82/4/10) are STALE (N1).
   Live: 60 done total; product `-04` done for 16/18 (APPS/POS review) —
   draft text "every `-04` correctness … remain open" is therefore wrong for
   16 families and must be split per family (section C).
2. "Foundation base: `P03-CUT` done; `P03-RENDER`/`P03-CAT` in review" —
   `P03-CAT` is `done` (N8 divergence caveat required).
3. Single product bullet must be replaced by the per-family included /
   explicitly-not-included split in section C, including: standalone mount
   limits (N4), section-id entitlement (N5), post-`-05` write surfaces with
   no live proof (N6), and each family's NO-GO remainder. "Ships no claim"
   language for P06/P07 is correct but incomplete without the P06/P07 setup
   omissions (B2 missing issues).
4. Promotion checklist (draft section 4, items 1–4) additionally requires:
   clean tree at candidate SHA (N7); composition build green at that SHA
   (N2); verify-plane authenticated probes + denial matrix executed
   ([p08-upgrade.md](p08-upgrade.md) section 6); executed-migration evidence
   per product declaring migrations; loopback slug + bundle mount if any
   web-from-Local claim is ever made (C10 FAIL).

Issue template (draft section 3) gaps — add fields, keep existing ones:

- Server section id + entitlement route tried (section vs tile), not only
  family code (N5); standalone entry used (`--product=` / `ERPX_STANDALONE_PRODUCT`
  / `?product=`, saved-selection state) and Shell vs standalone (N4).
- Hosted surface actually used: Local listen (`127.0.0.1:3320` default) /
  Server base URL / LAN address, database-port choice, binary path — never
  secret values.
- Typed route exercised (method + path template, expected permission) and
  whether failure was Shell-side derivation (list-pick) vs server refusal.
- Working-tree state (`git status --short` count) — dirty-tree expansion
  reports (N6) must be marked non-candidate.
- Renderer + architecture + opening surface as separate fields (draft merges
  into one Environment line); package digest when a catalog package is
  implicated (N3).
- Routing table must add: per-family `-05` docs (section C), P06/P07 docs,
  [p08-upgrade-evidence.md](p08-upgrade-evidence.md) for verify/install
  reports, and N9 crates (booking/forms/portal/account/admin/legal-portal)
  with an explicit "no matrix row — triage only" rule.

## E. Coverage the draft gets right (keep verbatim at promotion)

- Unreleased framing, `not-submitted` approvals, development-readiness vs
  release-approval separation, and "publish nothing until `P08-UPGRADE`
  rehearsals + lead promotion" (header + section 1.5 + section 4 checklist).
- Dev Container first, reserved ports, synthetic-only evaluation, no staging
  (section 1.1) — subject to B1 command-form corrections.
- Installer preview discipline: `--dry-run`/`--verify` read-only, verify
  exclusivity, foreign-cluster refusal as stop sign, live `--load` blocker
  (sections 1.2, K2).
- First-admin typed refusals exist as named (section 1.3 codes confirmed at
  HEAD; invocation text still owed, B1.3).
- Web-from-Local absence and pinning-without-second-device limits
  (sections 1.4, K4) — confirmed, with C10 FAIL strictness owed (K1 errata).
- No N/N−1/restore claim, no screen-reader/native-keyboard claim, deferred
  CI stated as pending never green (K5/K7, section 4 "Explicitly not
  included") — all confirmed at HEAD.
- Issue template's synthetic-data / no-credentials / typed-code discipline
  (section 3) — confirmed; field additions in section D do not weaken it.

## Container run record (this lane)

```text
environment: DOCKER_CONTEXT=colima-erpx-foundation
  ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1
  docker-compose -f .devcontainer/foundation/compose.yaml exec -T workspace
  in /workspace/erpx; ERPX_BUN_BIN=/usr/local/bin/bun CARGO_BUILD_JOBS=1
rustc 1.99.1 (58cf8f9c3 2026-10-13) — in-container, confirmed
cargo 1.99.1 (5f94df478 2026-08-27) — in-container, confirmed
git HEAD in-container: 6777bc0fd5 — confirmed
cargo check --locked -p erpx-platform-composition: FAILED in-container on
  HEAD plus dirty tree — "could not compile erpx-platform-composition (lib)
  due to 12 previous errors; 1 warning emitted" (e.g. E0271 type mismatch at
  platform/composition/src/project_read.rs:323, missing argument at :294;
  sccache compiler also killed by signal 9 during the run). Shell pipeline
  exit was tail's; cargo itself failed as quoted. Clean-tree attribution
  still owed (N2).
host cargo: none run by this lane.
files written by this lane: this evidence file only.
```

## Blockers and executable next step (lead)

Blockers in dependency order: (1) dirty tree (175 entries) — land or shelve
to one candidate SHA before any notes promotion (N7); (2) composition build
state at that SHA must be receipted `--locked` before sections 1.2–1.3 of
the draft are executable claims (N2); (3) draft errata B1/B2/D applied in
`p08-notes.md` itself (this lane edits no draft text): command form,
prerequisites, first-admin invocation, K1/K3/K6/K8 corrections, per-family
section C split; (4) `P08-UPGRADE` rehearsals + final CI gate unchanged —
216 cells stay `unrun`/`blocked`, approvals `not-submitted`.

Next executable command for the lead once (1) holds at a chosen candidate:

```sh
git rev-parse HEAD && git status --short   # must be empty
export DOCKER_CONTEXT=colima-erpx-foundation ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1
docker-compose -f .devcontainer/foundation/compose.yaml exec -T workspace sh -c \
  'export ERPX_BUN_BIN=/usr/local/bin/bun CARGO_BUILD_JOBS=1; cargo check --locked -p erpx-platform-composition'
```

Expected: exit `0` with `Finished` on the clean candidate. Only then may
the refreshed draft cite HEAD-built `erpx-server` behaviour; until then the
draft stays draft, 0 of 216 cells pass, and nothing in it is a release
claim.


