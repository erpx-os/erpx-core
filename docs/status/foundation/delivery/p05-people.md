# P05 People scope (P05-PEOPLE-01)

Define-scope record for the People family. Discovery only: no code, queue, or
Cargo change is made by this task. Implementation starts at P05-PEOPLE-02
(standalone use) only after the entry criteria in section 5 pass.

Sources read for this record: [`GOAL.md`](../../../../GOAL.md) delivery-sequence
table (P05 row, line 55), [`docs/production-plan.md`](../../../production-plan.md)
Foundation section, [`docs/status/foundation/queue.json`](../queue.json),
[`docs/status/foundation/intents/people.csv`](../intents/people.csv),
[`p03.md`](p03.md) for document style,
[`docs/status/foundation/inventory/owners.csv`](../inventory/owners.csv) and
[`routes.csv`](../inventory/routes.csv), and the People contracts in
`docs/contracts/next/` (see gap G2 on the path). Every journey in section 2
traces to a file listed there or to a Next implementation path read in the tree.

## 1. Family-to-owner mapping

The registered product is `people`. The queue registers five tasks for it:
`P05-PEOPLE-01` Define scope, `P05-PEOPLE-02` Standalone use,
`P05-PEOPLE-03` Open in ERPX, `P05-PEOPLE-04` Verify correctness, and
`P05-PEOPLE-05` Submit for release review, all `planned` in
`docs/status/foundation/queue.json`. The product inventory
(`docs/status/foundation/inventory/owners.csv`) maps exactly two server owners
to the legacy `people` product: `benefits` (`erpx-benefits-server`) and
`people-payroll` (`erpx-people-payroll-server`). The wider family below adds
the co-owners the tree proves are involved; section 2 flags where ownership is
contested instead of guessing.

| Layer | Path | Role today |
| --- | --- | --- |
| App entry | `apps/people/` (`@erpx/app-people`) | Thin Next app. `apps/people/src/app/page.tsx` re-exports `@erpx/platform-workplace/entries/workspace`; `layout.tsx` and holding layout re-export platform-workplace routes; every holding page re-exports a `products/people/ui` page (for example `apps/people/src/app/holdings/[holdingSlug]/people-organization/people/page.tsx`). Only app-owned handlers are `launch/route.ts`, `account/continue/route.ts`, `choose-work-role/page.tsx`, and `login/page.tsx`, each re-exporting platform-workplace. |
| Product assembly | `products/people/ui/` (`@erpx/product-people-ui`) | The `people-organization` route tree: `people/` (directory, payroll, payslips, roster, evaluation, hr-settings, clearance, organization, move, hire-handoffs, external, unclassified, users-access) plus `benefits/` (plans, enrollments, mine, records) and the `@record` parallel-slot pages. Most pages are one of three shapes read directly: `DestinationIndex` lists, delegation to a platform-workplace presenter screen, or (roster only) a direct server call. Its `src/routes/api/v1/holdings/[holdingSlug]/people/...` directories (`access`, `evaluation`, `relationships`, `roster`, `hr-settings`, `leave/admin`) contain no `route.ts` files (gap G9). |
| People/Payroll server owner | `modules/people-payroll/server/` (`erpx-people-payroll-server`, `modules/people-payroll/server/Cargo.toml`) | Primary owner: people directory, organization drafts/moves presentation data, roster, evaluation, HR settings, clearance/lifecycle, hire-handoffs, payroll runs/advances/recoveries/payslips, leave and self-service, expenses. Hexagonal layout `src/domain`, `src/application`, `src/adapters`, `src/public`. Coexists as Rust adapters (516 `.rs` files, including `native_r3_*` families) and TypeScript adapters (511 `.ts/.tsx` files) under the same `src/`. |
| People/Payroll UI owner | `modules/people-payroll/ui/` (`@erpx/people-payroll-ui`) | All current screens as React: `people-directory-workspace`, `payroll-workspace`, `payroll-form`, `evaluation-console`, `roster-owner-workspace`, `organization-draft-workspace`, `people-hr-settings`, `clearance-workspace`, `hire-handoff-console`, `access-explorer`, `user-management`, `self-service/*`, `leave/*`, `expense-*` (138 `.ts/.tsx`, 0 `.rs`). |
| Benefits server owner | `modules/benefits/server/` (`erpx-benefits-server`) | Benefits workspace, plans/elections, payroll inputs, settlement events. Rust (`workspace.rs`, `command.rs`, `native_lane_32`, `native_settlement_events`) plus 25 retained `.ts` bridge files. Route census: `modules/benefits/server/docs/BENEFITS_ROUTE_CENSUS.md`. |
| Benefits UI owner | `modules/benefits/ui/` (`@erpx/benefits-ui`) | `benefits-console`, `benefit-editor`, `use-benefit-command`, and the native client `public/native-benefits-workspace.ts` / `native-benefits-workspace-page.ts` (10 `.ts/.tsx`). |
| Organization co-owner | `modules/organization/server/` (`erpx-organization-server`) and `modules/organization/ui/` | Organization structure, hierarchy, drafts and position authority used by the People organization/directory surfaces (`organization-workspace`, `organization-structure`, `organization-chart`). Inventory maps it to no legacy product (gap G7). Its server depends on `erpx-people-payroll-server` (`modules/organization/server/Cargo.toml`). |
| Access/IAM co-owner | `modules/identity-access/server/`, `modules/identity-access/ui/`, `modules/identity-access/iam-ui/` | Authority for accounts, roles, groups, grants and reviews behind the People `users-access` surface and external relationships. Contracts assign ownership there, not to People (gap G6): `docs/contracts/next/people-external-access.md`, `user-management.md`, `hr-it-technology.md`. The IAM console sections are at `modules/identity-access/iam-ui/src/components/sections/` (`users`, `roles`, `groups`, `matrix`, `reviews`, `my-access`). |
| Workplace presenters (shared, retained) | `platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/people/` and `.../people-organization/benefits/*/_screen.tsx` | SSR screens most People pages delegate to: `payroll/screen.tsx`, `payroll/settings/screen.tsx`, `payroll/settings/posting/screen.tsx`, `payroll/advances/screen.tsx`, `payroll/history/screen.tsx`, `payroll/recoveries/screen.tsx`, `payroll/runs/[id]/screen.tsx`, `payslips/screen.tsx`, `organization/screen.tsx`, `organization/drafts/screen.tsx`, `move/screen.tsx`, `hire-handoffs/screen.tsx`, `clearance/[id]/screen.tsx`, `evaluation/screen.tsx`, `access/screen.tsx`, `roster/screen.tsx`, `relationships-page.tsx`. Also `tasks/people_payroll/` presenters for Shell task deep links. |
| Shell/launcher | `apps/launcher/` (`erpx-launcher`), `platform/ui/` (`erpx-ui`) | The only Dioxus UI crates today (`docs/status/foundation/delivery/crates.csv`: People/Benefits/Organization are `is_ui=false`). People has no Dioxus screen crate yet (gap G12); `-02` creates it, following `apps/launcher/Cargo.toml` and `platform/ui` as the pattern. |
| Adjacent families (not People) | `modules/talent/`, `modules/learning/`, `modules/legal/`; `products/recruit/`, `products/learn/`, `products/legal-portal/`; `apps/recruit/`, `apps/learn/`, `apps/legal/` | Separate P05 families (`P05-RECRUIT-*`, `P05-LEARN-*`, `P05-LEGAL-*` in the queue). They appear inside `people.csv` (gap G3) and touch People only at hire-handoffs (Talent → People) and learner/worker preparation (`docs/contracts/next/hr-it-technology.md`). Excluded from this scope except as named dependencies. |

Server dependency direction proved in the manifests: `erpx-people-payroll-server`
depends on Benefits, Commercial, Records, Workflow and platform runtime/shared
servers; Organization depends on People-Payroll. Dioxus screens must therefore
call the owner by contract/client and never link a server crate into WASM
(`docs/status/foundation/architecture.md`, crate layer table).

## 2. User-journey inventory

Intent source is `docs/status/foundation/intents/people.csv`: 237 rows, of
which 111 have `owner=people`. The other 126 (`legal` 78, `learn` 25,
`recruit` 23) belong to the Legal, Learn and Recruit families and are excluded
here (gap G3). All 111 People rows are GET-load intents with the same shape:
allow = a signed-in member of the target holding authorised for people and
benefits (100 of 111); deny = signed-out or other-holding actor sees none of
the data; failure = error state without partial data. Write commands have no
intent rows (gap G4) and are traced to the named contract in
`docs/contracts/next/` instead. Journeys below group the 111 rows; case IDs
are representative of each group, not exhaustive.

### J01 — Enter the product: sign-in, launch, work-role picker, holding frame

- Intents: `T-ed42de677c9e` anonymous sign-in page; `T-16206585d4e4`
  work-role picker; `T-97de21043168` launch GET/POST handler; `T-bf29a4455ff6`
  app-root workspace entry; `T-65c4f362c29a` product-entry workspace entry;
  `T-5ddb7a52fd4a` account-continue handler; `T-731199d4558f` root layout
  shell; `T-da02b4bce0bf` holding layout shell (frames all holding pages for
  the target holding only).
- Next today: `apps/people/src/app/page.tsx`, `layout.tsx`,
  `login/page.tsx`, `choose-work-role/page.tsx`, `launch/route.ts`,
  `account/continue/route.ts`, `product-entry/page.tsx`, and
  `holdings/[holdingSlug]/layout.tsx`, each re-exporting platform-workplace.
- Denied cases: signed-out visitor gets the shell/sign-in only, no holding
  data; signed-out launch is sent to sign-in or work-role recovery; role
  lookup failure grants no surface.

### J02 — People workspace and directory explorers

- Intents: `T-e1467036152e` People workspace list; `T-f12d9f38b521` People
  directory list; `T-85748211369f` current people; `T-86d4f66d91b9` archived
  people; `T-2b266d855fcc`/`T-423f50c28e9e` person directory list/detail;
  `T-02cb31369110` unclassified people list; explorer lists/details for
  branch (`T-b2987cfa1426`, `T-cc2af7bfae7b`), company (`T-58a281d47032`,
  `T-5ab4c1cc273e`), department (`T-c57abbe06584`, `T-9eab99e45741`), level
  (`T-b7dcd2d8da55`, `T-a5522a806afe`), position (`T-771acfe6eed5`,
  `T-d06339159cf6`), team (`T-b34ccb745d0f`, `T-0fe66ca0cff0`), unassigned
  (`T-e26fbf8b0320`, `T-29ecc27ff6d8`); record-pane details (`T-5702f3da00f6`,
  `T-8c1140a1e6be`) and requested sections (`T-83c65d8b6d13`, `T-972a5e77bb60`).
- Next today: `products/people/ui/src/routes/holdings/[holdingSlug]/people-organization/people/page.tsx`
  and `.../directory/page.tsx` render `DestinationIndex` with path
  `people-organization/people` / `people-organization/people/directory`;
  sub-pages `directory/{current,archived,branch,company,department,level,person,position,team,unassigned}/page.tsx`
  and `[id]/page.tsx`, `[id]/[explorerSection]/page.tsx`,
  `[id]/[recordSection]/page.tsx` exist in both `products/people/ui/src/routes/...`
  and the mirrored `apps/people/src/app/holdings/...` tree. Screens live in
  `modules/people-payroll/ui/src/components/people-directory-workspace.tsx`,
  `people-directory.tsx`, `directory-workspace.tsx`, with the panel variant in
  `.../@record/people-organization/people/directory/[id]/page.tsx`.
- Contract: `docs/contracts/next/people-lifecycle.md` fixes the directory
  rule the Dioxus screen must keep: an account awaiting explicit profile
  linking stays unlinked; names/emails never infer a verified link.

### J03 — Organization workspace, drafts, and people moves

- Intents: `T-58f88c4fc6fd` organization workspace list; `T-0068dfb238ac`
  organization drafts list; `T-41c504501ee7` organization drafts review;
  `T-e00c13684612` people moves list; `T-f07378406154` people move batches
  list; `T-64a3f3c82015` people moves review.
- Next today: `products/people/ui/.../people/organization/page.tsx` delegates
  to `platform/workplace/.../_presenters/people/organization/screen.tsx`;
  drafts at `.../organization/drafts/page.tsx` and `drafts/[id]/review/page.tsx`
  with presenters `organization/drafts/screen.tsx` and `drafts/[id]/review/screen.tsx`;
  moves at `.../people/move/page.tsx`, `move/batch/page.tsx`,
  `move/review/page.tsx` with presenters `move/screen.tsx`, `move/batch/screen.tsx`,
  `move/review/screen.tsx`. Owner UI: `modules/people-payroll/ui/src/components/organization-draft-workspace.tsx`,
  `organization-explorer.tsx`, `people-move-tray-state.ts`, and
  `modules/organization/ui/src/components/organization-workspace.tsx`,
  `organization-structure.tsx`.
- Contract: occupied-position and individual moves are previewed,
  effective-dated, version-checked whole-cohort changes; a stale move blocks
  as a whole (`docs/contracts/next/hr-it-technology.md`, Occupied Position
  moves). The GET intents prove only the read side today (gap G4).

### J04 — Roster (planned workforce scheduling)

- Intent: `T-7fee1649f3fb` People roster list (people-and-benefits permission).
- Next today: `products/people/ui/.../people/roster/page.tsx` is the one
  People page that calls the server owner directly:
  `requireWorkContext(holdingSlug)` from
  `@erpx/identity-access-server/public/authorization`, `holdingWrite` from
  `@erpx/product-people-ui/lib/holding-write`, `rosterData(write, actor, query)`
  from `@erpx/people-payroll-server/public/people-roster`, rendering
  `RosterOwnerWorkspace` from `@erpx/people-payroll-ui`.
- Contract: `docs/contracts/next/people-roster.md` — weekly grid, templates,
  publish/copy, extra-slot/move/swap requests with independent approval, no
  participant as final reviewer, `Idempotency-Key` + expected versions, and
  the explicit boundary that a roster is neither attendance evidence nor a
  payroll input. Calendar embedding is `docs/contracts/next/calendar.md`.

### J05 — External relationships and unclassified accounts

- Intents: `T-9f9dec65bcaa` external directory list; `T-34e0d0fdcc78` external
  organizations; `T-37302fee8759` external teams; `T-400ec33d8af2` external
  users; `T-02cb31369110` unclassified people list (shared with J02).
- Next today: `products/people/ui/.../people/external/page.tsx` and
  `external/{organizations,teams,users}/page.tsx`, and `unclassified/page.tsx`
  (`classification="unclassified", section="users"`), all rendering
  `RelationshipsPage` from
  `platform/workplace/.../_presenters/people/relationships-page.tsx`.
- Contract: `docs/contracts/next/people-external-access.md` — People presents
  relationships; IAM owns accounts/grants. HR edits metadata only with
  `people.relationships.read/manage`; they never create accounts, links, or
  grants, and take effect immediately through `iam_principal_active`.

### J06 — Hire handoffs (Recruit → People bridge)

- Intents: `T-8e218eebb13f` hire handoffs list; `T-a64a79e905e9` detail;
  `T-82a9e17d1613` overview.
- Next today: `products/people/ui/.../people/hire-handoffs/page.tsx` and
  `[id]/page.tsx`, `[id]/overview/page.tsx`, delegating to
  `platform/workplace/.../_presenters/people/hire-handoffs/screen.tsx`; owner
  UI `modules/people-payroll/ui/src/components/hire-handoff-console.tsx`. The
  empty API stub at
  `platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/people/hire-handoffs/[id]/pay-groups/`
  matches the contract's same-page pay-group drawer
  (`docs/contracts/next/people-lifecycle.md`, Recruit-only accepted-hire
  prerequisite), which needs current HR + `payroll.prepare` and creates no
  Payroll collection.

### J07 — Clearance checks (departure/retirement case work)

- Intents: `T-195355a66ee5` clearance checks list; `T-0c5ff64ae408` detail;
  `T-1c22311fc22e` detail in record pane; `T-6bf3eb8d4752`,
  `T-d9ee4613eda9` requested sections.
- Next today: `products/people/ui/.../people/clearance/page.tsx`
  (`DestinationIndex`, path `people-organization/people/clearance`),
  `clearance/[id]/page.tsx` and `[recordSection]/page.tsx` in both the main
  and `@record` trees; presenter `clearance/[id]/screen.tsx`; owner UI
  `modules/people-payroll/ui/src/components/clearance-workspace.tsx`.
- Contract: `docs/contracts/next/people-lifecycle.md` (Retirement and
  cross-department clearance) — six preparation tasks, exact assigned
  principal + department permission to complete, evidence scoped to the task,
  and the Payroll final-pay command bound to the clearance task. Completion
  never approves, posts, or pays a source document.

### J08 — Evaluation: skills, performance, compensation read

- Intents: `T-6aea6bfedfd1` evaluation workspace list; `T-2fc2256919d2`
  criteria list; `T-7893de55f371` cycles list; `T-53f07a12892f` graph list;
  `T-960bb782196e` table list; `T-80650d51bf78` individual evaluation list.
- Next today: `products/people/ui/.../people/evaluation/page.tsx`,
  `evaluation/{criteria,cycles,graph,individual,table}/page.tsx`
  (`DestinationIndex` at the root), presenter
  `platform/workplace/.../_presenters/people/evaluation/screen.tsx`, owner UI
  `modules/people-payroll/ui/src/components/evaluation-console.tsx` and
  `evaluation-editors.tsx`.
- Contract: `docs/contracts/next/people-evaluation.md` — draft → submitted →
  calibrating → confirmed with independent confirmer; compensation fields are
  omitted entirely without `people.compensation.read`; `people_manager` sees
  only the recursive reporting team; AI is advisory only and never changes
  scores or pay. Write endpoints (`POST /criteria`, `/assessments`, …) are in
  the contract, not in intent rows (gap G4).

### J09 — HR settings

- Intents: `T-64434a23371e` HR settings workspace list; `T-2cb4123771a3` HR
  levels list; `T-3fec23c58770` HR leave settings list; `T-6e5068661bd7` HR
  calendars list; `T-780b74dbf006` HR pay groups list; `T-cd4aaaa045d2` HR
  lifecycle settings list; `T-e8d7421c6ee6` HR templates list.
- Next today: `products/people/ui/.../people/hr-settings/page.tsx` plus
  `hr-settings/{calendars,leave,levels,lifecycle,pay-groups,templates}/page.tsx`;
  owner UI `modules/people-payroll/ui/src/components/people-hr-settings.tsx`
  and `holding-templates.tsx`. Leave-policy editing also appears as
  `platform/workplace/.../_presenters/people/settings/leave-policy/new/screen.tsx`.
- Contract: versioned leave policies keyed by Staff Level; a Position never
  grants leave directly (`docs/contracts/next/staff-self-service.md`);
  People settings is a full workspace with right-hand form drawers
  (`docs/contracts/next/hr-it-technology.md`, Shared console presentation).

### J10 — Users and Access (People presentation of IAM)

- Intents: `T-dc51a141a1dc` users and access workspace list;
  `T-09e3c6270122` access teams list; `T-7e7342e35853` access roles list;
  `T-97125c8ac08b` access organizations list; `T-b02dfd4b6812` access users
  list.
- Next today: `products/people/ui/.../people/users-access/page.tsx` and
  `users-access/{organizations,roles,teams,users}/page.tsx`; screens at
  `platform/workplace/.../people-organization/people/users-access/{organizations,roles,teams,users}/_screen.tsx`
  and `_presenters/people/access/screen.tsx`; owner-shaped UI in
  `modules/people-payroll/ui/src/components/access-explorer.tsx` and
  `user-management.tsx`, with the authority surfaces in
  `modules/identity-access/iam-ui/src/components/sections/`.
- Boundary warning (gap G6): the intents grant the load to "people and
  benefits", but `docs/contracts/next/user-management.md` and
  `people-external-access.md` assign account/role/grant authority to IAM and
  Technology, with historical `/people/access` destinations forwarding there.
  `-02` must not re-implement IAM decisions inside the People screen.

### J11 — Payroll workspace, dashboard, runs, and pay-month record

- Intents: `T-e1467036152e` is J02's workspace; payroll rows are
  `T-07e57c66703a` payroll workspace list; `T-563544e48449` payroll dashboard
  list; `T-11d27ed88742` payroll runs list; `T-b4adfec2e0d0` run detail;
  `T-35b8fc100059` run detail in record pane; `T-0ed90c17bdc7` and
  `T-0ff26259b468` payroll month record (main and record-pane);
  `T-2839cf0b2835`, `T-5ebcd55a801f` month requested sections;
  `T-12ef83841a5b`, `T-2e57dd6c5f6a` run requested sections.
- Next today: `products/people/ui/.../people/payroll/page.tsx`,
  `payroll/runs/page.tsx` (`DestinationIndex`), `payroll/dashboard/page.tsx`
  delegating to `platform/workplace/.../_presenters/people/payroll/screen.tsx`
  (read: `PayrollDashboard`, `ownedPeoplePayrollRuns`/`ownedPeoplePayrollSummary`
  from `@erpx/people-payroll-ui/public/native-payroll-summary-owned`,
  `payrollPurchaseControls`, redaction without `payroll.read`, company totals
  only without branch/department scope), `payroll/runs/[id]/page.tsx` and
  `payroll/records/payroll_month/[id]/page.tsx` in main and `@record` trees,
  presenter `payroll/runs/[id]/screen.tsx`. Owner UI:
  `modules/people-payroll/ui/src/components/payroll-workspace.tsx`,
  `payroll-form.tsx`, `payroll-controls.tsx`, `use-payroll-command.ts`.
- Contract: `docs/contracts/next/payroll-core.md` — versioned Company-scoped
  runs; `payroll.prepare` creates/calculates, a different `payroll.approve`
  holder approves the exact preview, corrections/cancel/adjustments are
  separate expected-version commands, and posted runs are immutable.

### J12 — Payroll settings and posting prerequisites

- Intents: `T-04ee5b494ae2` payroll settings GET (permission: member
  authorised to administer payroll settings; ordinary/signed-out/other-holding
  denied, no values shown); `T-734aacbaf458` payroll posting settings GET
  (permission: authorised to administer payroll posting settings).
- Next today: `products/people/ui/.../people/payroll/settings/page.tsx`
  delegating to `.../_presenters/people/payroll/settings/screen.tsx`, and
  `.../payroll/settings/posting/page.tsx` to
  `.../_presenters/people/payroll/settings/posting/screen.tsx`. Owner UI:
  `payroll-schedule-settings.tsx`, `payroll-statutory-settings.tsx`,
  `payroll-posting-prerequisites.tsx`.
- Contract vs intent (gap G10): `docs/contracts/next/payroll-core.md`
  (Closed posting prerequisites) requires a Company `finance.approve` holder
  plus both `people.directory` and `people.payroll` purchases for the posting
  page, with `GET .../payroll/posting-prerequisites?payGroupId=…` and four
  POST children reusing Finance constructors. The intent's coarser
  "administer" wording must not widen that gate in `-04` tests.

### J13 — Payroll advances, recoveries, and history

- Intents: `T-8e218eebb13f` is J06; payroll rows are `T-8e2f6e1f3cfb`
  advances list; `T-26a23f26e4db` recoveries list; `T-182799053e2d` history
  list.
- Next today: `products/people/ui/.../people/payroll/advances/page.tsx`,
  `recoveries/page.tsx`, `history/page.tsx` delegating to presenters
  `payroll/advances/screen.tsx`, `payroll/recoveries/screen.tsx`,
  `payroll/history/screen.tsx`. Owner UI: `payroll-recovery-console.tsx`,
  `payroll-adjustment-controls.tsx`, `payroll-command-recovery.tsx`.
- Contract: `docs/contracts/next/payroll-core.md` — advances need a different
  `payroll.approve` holder to decide; recoveries need employee consent
  (`POST .../recoveries/{id}/consent`), independent `payroll.approve` review,
  then separate Finance recognition; each installment is collected once with
  an immutable receipt. Negative amounts never create a negative bank
  instruction.

### J14 — Payslips (own copy and Payroll review)

- Intents: `T-36c0c3d8423d` payslips list; `T-e48d98c91154` detail;
  `T-b23a09803560` detail in record pane; `T-42c064987b07`,
  `T-7e85eb9fbc6b` requested sections.
- Next today: `products/people/ui/.../people/payslips/page.tsx` delegating to
  `platform/workplace/.../_presenters/people/payslips/screen.tsx`, details at
  `payslips/[id]/page.tsx` / `[recordSection]/page.tsx` and
  `_presenters/people/payslips/[id]/screen.tsx`.
- Contract: `docs/contracts/next/payroll-core.md` (Immutable employee
  payslips) — posting issues one immutable slip per employee/run revision;
  `GET /people/payroll/payslips` defaults to the current employee's copies,
  and detail/export require the captured recipient to remain linked to the
  current user and active assignment. Any other employee, Company, or revoked
  grant is denied. A Dioxus download must serve the retained bytes, not a
  re-render.

### J15 — Benefits workspace, plans, enrollments, and My benefits

- Intents: `T-1dc320ac993c` benefits workspace list; `T-22016451b36f`,
  `T-b1aecb83faa7` workspace detail (main/record pane); `T-2e5aa3a603e8`,
  `T-b15dc8d7841d` workspace requested sections; `T-3421cf39a6c4` benefit
  plans list; `T-4183f6178cb6`, `T-8a440623ad08` benefit plan record;
  `T-3a15515f7260`, `T-e12d374f3930` plan requested sections; `T-da7d6cae7e8d`
  benefit enrollments list; `T-11c6bcc72242` My benefits list (own benefits
  only; the member sees their own, not other members').
- Next today: `products/people/ui/.../benefits/page.tsx` (`DestinationIndex`),
  `benefits/plans/page.tsx`, `benefits/enrollments/page.tsx`,
  `benefits/mine/page.tsx` delegating to
  `platform/workplace/src/routes/holdings/[holdingSlug]/people-organization/benefits/{mine,plans,enrollments}/_screen.tsx`
  (the mine screen was read: `requireWorkContext`, then
  `nativeBenefitsWorkspace(actor, true)` from
  `@erpx/benefits-ui/public/native-benefits-workspace-page`, own-election
  filtering). Record pages at `benefits/[id]/page.tsx`,
  `benefits/records/benefit_plan/[id]/page.tsx` in main and `@record` trees.
  Owner UI: `modules/benefits/ui/src/components/benefits-console.tsx`,
  `benefit-editor.tsx`.
- Contract/native state: `modules/benefits/server/docs/BENEFITS_ROUTE_CENSUS.md`
  records every retained TS benefits handler family as covered by a native
  Rust route (`benefits_workspace_http_router`, `benefits_command_http_router`,
  `native_lane_32`, `native_settlement_events`), pinned by
  `modules/benefits/server/tests/benefits-route-compat.test.rs`. The Dioxus
  work is the screen and its client, not a new server route.

### J16 — Self-service leave, overtime, and my roster (intent gap)

- Intent source: none found. `people.csv` has no My-leave, overtime, or
  my-shifts load row; the nearest rows are HR leave settings (`T-3fec23c58770`,
  J09) and the roster list (`T-7fee1649f3fb`, J04). Recorded as gap G5; no
  journey is claimed from intent.
- Contract and code traced instead: `docs/contracts/next/staff-self-service.md`
  (`{W}/leave`, `{W}/overtime`, `{W}/people/roster?view=mine`,
  `/api/v1{W}/leave-requests`, `/api/v1{W}/overtime-requests`, versioned
  policy-frozen submissions, immutable Payroll Handoff on final overtime
  approval); owner UI `modules/people-payroll/ui/src/components/self-service/`
  (`home`, `leave-editor`, `overtime`, `time-entry-editor`,
  `leave-policy-wizard`) and `leave/leave-self-service.tsx`; workplace routes
  `platform/workplace/src/routes/holdings/[holdingSlug]/overtime/[id]/[recordSection]/page.tsx`
  and `@record/overtime/...`. No `leave/` or `overtime/` page exists under
  `apps/people/.../people-organization/people/` (only `hr-settings/leave`), so
  product placement must be decided before `-02` includes J16 screens.

### Shell task surface (counts under J03/J11/J16, proved for `-03`)

Leave and people-payroll work also renders as Shell tasks:
`platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/tasks/people_payroll/[id]/screen.tsx`
and `task-form.tsx`, with routes `tasks/people_payroll/page.tsx` and
`tasks/people_payroll/[id]/[recordSection]/page.tsx` (main and `@record`).
`docs/status/foundation/inventory/routes.csv` lists the launcher copies
(`apps/launcher/src/app/holdings/[holdingSlug]/tasks/people_payroll/[id]/page.tsx`,
assessment `pending_owner_review`). A Dioxus Shell deep link to a leave or
payroll task must land on the same record the Next task opens.

## 3. Dioxus scope for `-02` to `-05`

One Dioxus business screen set serves standalone and Shell; platform
differences stay behind adapters (`docs/status/foundation/architecture.md`).
No people Dioxus crate exists yet, so `-02` creates the screen crate(s) under
the owning modules (following `modules/<owner>/ui/` convention and the
`apps/launcher` + `platform/ui` (`erpx-ui`) pattern) and a product assembly
under `products/people/ui/` in Rust form. Server crates
(`erpx-people-payroll-server`, `erpx-benefits-server`,
`erpx-organization-server`) are reused as contract/client targets; no SQL or
server crate links into WASM.

### P05-PEOPLE-02 — Standalone use

Concrete surfaces, in journey order: J01 entry (sign-in handoff, work-role
picker, launch/product-entry routing, holding frame); J02 directory lists and
explorers (person, branch, company, department, level, position, team,
unassigned, current, archived) with record-pane detail and requested sections;
J03 organization workspace, drafts list/review, moves/batches/review; J04
roster weekly grid (manager and `view=mine` staff); J05 external/unclassified
relationships; J06 hire-handoffs list/detail/overview; J07 clearance list and
case detail; J08 evaluation workspace/criteria/cycles/graph/table/individual;
J09 HR settings (levels, leave settings, calendars, pay groups, lifecycle,
templates); J10 users-access presentation (organizations, roles, teams,
users) over IAM contracts; J11 payroll workspace/dashboard/runs/pay-month;
J12 payroll settings and posting prerequisites; J13 advances/recoveries/
history; J14 payslips list/detail/download; J15 benefits workspace/plans/
enrollments/mine. J16 screens enter `-02` only if the G5 placement decision
puts self-service in this product; otherwise `-02` records them as Shell-only.

Data round trips to prove standalone, each against the current native owner
route the Next screen already calls or the contract route:

- Directory/organization: list → explorer section → record detail/section,
  with holding scope from the work context; a cross-holding URL returns
  not-found/error with no partial data (intent failure mode).
- Roster: `GET .../people/roster?department=&week=` then template/week/shift/
  request commands with `Idempotency-Key` and expected versions; publish and
  swap approval revalidate leave/overlap/capacity
  (`docs/contracts/next/people-roster.md`).
- Payroll: create/calculate run → independent approve of the exact preview
  digest → post (issues immutable payslips + journal) → payslip list/detail/
  export as retained bytes; correction request/decide and draft cancel keep
  prior exports downloadable and unchanged; advances decide by a different
  `payroll.approve` holder; recoveries consent → review → Finance recognize →
  installment collection with one receipt per installment
  (`docs/contracts/next/payroll-core.md`).
- Benefits: workspace/plans/enrollments/mine reads and benefit commands over
  the already-native routes in `BENEFITS_ROUTE_CENSUS.md`, including the
  `GET .../benefits?id=` detail dispatch closure.
- Evaluation: criteria/assessment commands per
  `docs/contracts/next/people-evaluation.md`, with compensation omitted when
  `people.compensation.read` is absent.

Allowed/denied role cases that define `-02` acceptance (from intents +
contracts): authorised people-and-benefits member allowed; signed-out and
other-holding actors denied with no data; payroll settings only for its
administrator (J12 intent) and posting prerequisites only for the contract
gate (`finance.approve` + `people.directory` + `people.payroll`, G10); My
benefits and own payslips only for the linked employee; evaluation
compensation only with `people.compensation.read`; roster staff view only
published weeks of their department, managers also drafts in scope.

### P05-PEOPLE-03 — Open in ERPX (Shell integration)

- The same screens open from Shell Tiles/Inbox and as detached window
  contexts, keeping company, branch, and role independent per window
  (`GOAL.md` approved direction). Role-allowed start pages may deep-link to
  J02/J11/J15 destinations.
- Deep links preserved: `tasks/people_payroll/[id]` task records, `@record`
  panes for payroll runs/months, payslips, clearance, directory, benefit
  plans, roster `view=mine&request=` from Inbox, and benefits `mine`.
- Independent installation: the product installs from a separate manifest
  into an existing registry without rebuilding Core (`p03.md` P03-CAT), and
  opens standalone and in Shell from the same screen set
  (`docs/status/foundation/architecture.md`). Trust freshness/revocation
  failures refuse to open, matching the Catalog contract.
- Technology boundary stays intact in Shell: Users & Access and directory
  work link to their IAM/Technology owners instead of duplicating editors
  (G6; `docs/contracts/next/hr-it-technology.md`).

### P05-PEOPLE-04 — Verify correctness

- Replay every intent row's allow/deny/failure triple in the Dioxus build:
  allowed authorised load renders the holding-scoped data; signed-out and
  other-holding actors see none of it; unknown/cross-holding records and load
  failures show error/not-found without partial data. Requested-section and
  record-pane variants are separate cases, not one screenshot.
- Command correctness beyond the GET intents (G4), from the contracts:
  payroll prepare/approve separation, expected-version and idempotency
  replay, correction/cancel immutability, advance decide separation, recovery
  consent/review/recognize ordering and 10%/20% installment limits, payslip
  immutability and own-recipient-only export, roster publish/swap validity,
  evaluation independent confirmation and compensation omission, benefits
  own-only axis, clearance exact-assignee completion, hire-handoff pay-group
  prerequisite refusal when a suitable group exists.
- Purchase/authority fences: the `ERPX_PEOPLE_PACKAGE_ENFORCEMENT` behaviour
  in `payroll-core.md` and `people-roster.md` (new work needs the active
  package; settlement/replay on retained history) must hold in Dioxus exactly
  as in Next — purchase booleans reach the screen as minimal flags only.
- A scaffold or screenshot alone cannot close a product (`GOAL.md` P05 row):
  each journey needs its data round trip exercised through the real Dioxus
  client against the native owner, at narrow/medium/wide sizes with keyboard,
  reduced-motion, and loading/empty/error/offline states recorded.

### P05-PEOPLE-05 — Submit for release review

- Per-product readiness evidence: journey-by-journey allow/deny results,
  round-trip receipts (run, payslip, recovery installment, roster publish,
  benefit election), retained-TS retirement deltas (section 4), and known
  issues carried from gaps G5–G10 if still open.
- Compatibility: supported legacy links (holding paths in section 2, task
  deep links, `?id=` benefits detail) still reach the correct record;
  standalone server and Shell opening both recorded, with N/N−1 API
  compatibility stated for the owner routes actually consumed.
- Release review records readiness and approval status separately; it does
  not infer release authorization (`GOAL.md` P08 rule applied per product).

## 4. Retained TypeScript consumers and retirement criteria

Retire a legacy route only after proving its replacement (`GOAL.md` approved
direction). A retained consumer is retired per surface, never per family:
the Dioxus screen must pass the section 3 round trip for that surface, the
native owner route must return the complete payload (no TS overlay shaping),
and the exact Next/Ts paths below must then be deleted or reduced to a
non-business transport, with before/after counts recorded
(`docs/production-plan.md` retirement KPI: `bun scripts/testing/ts-execution-kpi.ts`).

| Retained consumer | Paths proved today | Retirement condition |
| --- | --- | --- |
| Next app shell | `apps/people/src/app/` (123 `.ts/.tsx`, mostly re-exports to platform-workplace and product-people) | Retire per entry (launch, login, choose-work-role, holding frame) when the Dioxus standalone entry + Shell entry pass J01 allow/deny cases; keep until both pass. |
| Product assembly pages | `products/people/ui/src/routes/holdings/...` (104 `.ts/.tsx`); empty `src/routes/api/v1/...` stubs (G9) | Retire a page when its Dioxus destination serves the same URL/record in standalone and Shell. The empty API stubs retire by proving the native proxy path, not by adding Next handlers. |
| Workplace presenters | `platform/workplace/.../_presenters/people/**`, `.../people-organization/benefits/**/_screen.tsx`, `.../tasks/people_payroll/**` | Retire a presenter when the corresponding Dioxus screen passes `-04` for that journey, including `@record` and task deep links. Presenters that call TS server adapters (payroll dashboard, benefits mine) retire only with that adapter call replaced by the Dioxus client. |
| People-Payroll server TS | `modules/people-payroll/server/src/` — 511 `.ts/.tsx` beside 516 `.rs`; exported adapters in its `package.json` (for example `native-people-payroll-command`, `payroll-purchases`, `leave`, `people-access`, `people-roster`, `payroll-readiness`) | Not a `-02` deletion target. Retire an adapter only when its Rust owner route executes the capability (not a SQL plan) and the strict audit/KPI delta for the owner strictly decreases; record exact symbols removed. |
| People-Payroll UI TS | `modules/people-payroll/ui/src/` (138 files listed in section 1) | Retire component-by-component as its Dioxus screen passes `-04`; shared form-drawer and command-retry behaviour (`payroll-form-drawer`, `use-payroll-command`, draft boundaries) must be reproduced, not dropped. |
| Benefits TS | `modules/benefits/server/src/` (25 `.ts`) and `modules/benefits/ui/src/` (10 `.ts/.tsx`) | Server handlers are already native per `BENEFITS_ROUTE_CENSUS.md`; retire the TS client/bridge (`native-benefits-workspace`, `command.ts`) when the Dioxus benefits screen passes J15 round trips against the same native routes and the compat test still pins parity. |
| Organization TS | `modules/organization/server/src/` (218 `.ts/.tsx`), `modules/organization/ui/src/` (React) | Retire only the People-facing structure/draft surfaces when J02/J03 Dioxus screens pass; split ownership (G7) decides which files move. |
| IAM/access TS | `modules/identity-access/server/src/` adapter `.ts` files, `modules/identity-access/ui/`, `modules/identity-access/iam-ui/` | Out of People retirement: People `-02`/`-03` link to these owners; their retirement belongs to the IAM/Account families. People retires only its presentation duplicates (`access-explorer`, `user-management` wrappers) when the Dioxus link-out passes. |
| Dev transport | `scripts/local/native-api-paths.json` (people/payroll/roster/organization routes proxied to native Rust); empty Next API catch-alls in `platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/people/[...path]` | Retire an entry only when the Dioxus client reaches the same native route directly or through the non-business gateway with Host/session preserved. |

## 5. Entry criteria for `-02`, blockers, and risks

`-02` (standalone use) may start only when all of the following hold:

- [ ] **P04-READY gate.** `GOAL.md` P04 row: "Require reviewed P04-READY
  evidence before dispatching product implementation." Today
  `docs/status/foundation/queue.json` shows `P04-LOGIN`, `P04-SHELL`,
  `P04-LOCAL`, and `P04-READY` all `planned`, and
  `docs/status/foundation/progress.md` reports P04 at 0/4. The gate therefore
  **fails today**; `-02` dispatch before its review would violate `GOAL.md`.
  P03 evidence (`p03.md`: edge proxy, Catalog install/trust, launcher
  Blitz/DOM rendering) is necessary background but is not P04-READY.
- [ ] First-administrator bootstrap, branch and organization login, offline
  expiry, role-specific Tiles/Inbox, deep links, isolated window contexts,
  and macOS Local/Server/free-LAN modes exercised per the P04 row.
- [ ] A native owner route exists and executes for every J11–J15 round trip
  claimed in `-02` (payroll runs/payslips/advances/recoveries, benefits,
  roster, evaluation); SQL-plan-only replies do not count
  (`docs/production-plan.md` Rust execution bar).
- [ ] Gap decisions recorded by the lead: G5 (self-service placement), G6
  (Users & Access boundary), G7 (Organization ownership split).
- [ ] Dioxus screen crate placement and product manifest agreed (owner-local
  `modules/*/ui` Rust form plus `products/people/ui` assembly), with the
  shared `platform/ui` components named; no server crate linked into WASM.

Blockers and risks:

- **P04 not ready (blocking).** See the gate above; independent prep
  (design, contract tests against the native owner) may proceed, product
  implementation dispatch may not.
- **Intent coverage is read-only (G4).** All 111 People intents prove GET
  loads. Every write journey in `-02`/`-04` rests on
  `docs/contracts/next/*.md`, whose dated verification notes must be re-proved
  in Dioxus rather than inherited.
- **Mixed strategy conflict (G6).** Intent permissions for J10 say
  people-and-benefits; contracts give authority to IAM/Technology. Building
  to the intent alone would duplicate IAM decisions and fail `-04` review
  against the contracts.
- **Purchase/enforcement coupling.** Payroll and roster screens receive
  purchase state from TS today (`payrollPurchaseControls`,
  `ERPX_PEOPLE_PACKAGE_ENFORCEMENT`). If enforcement wiring is not available
  to the Dioxus client, `-02` ships a screen that can offer forbidden work;
  the minimal-flags contract in `payroll-core.md` is the mitigation.
- **Statutory scope.** Production Thai payroll needs the recognized
  `thai-payroll-v1` rule pack and approved profiles (`payroll-core.md`);
  fixture-labelled previews must stay labelled in Dioxus and never present
  as certified statutory output.
- **Immutability surface.** Posted runs, payslip bytes, review exports, and
  recovery receipts are immutable in Next. Any Dioxus re-render or
  recalculation path that rewrites them fails `-04` outright.
- **Scale of retained TS.** People-Payroll server is half TS by file count
  (511 vs 516). Family-level retirement claims will not survive review;
  `-05` must list per-surface deletions with KPI deltas.

Gaps recorded where sources conflict or are missing (not guessed):

- G1: `docs/production-plan.md` has no P05 section (search finds P05 only via
  the Foundation pointer to `GOAL.md`); scope derives from `GOAL.md:55` and
  `queue.json` `P05-PEOPLE-*`.
- G2: There is no `contracts/next/` at the repo root; the behavior contracts
  are `docs/contracts/next/` (the root `contracts/` holds
  `modules/` and `plugins/` registries). Citations above use the real path.
- G3: `people.csv` mixes four families (counts in section 2); Legal, Learn,
  and Recruit rows are excluded to their own P05 families.
- G4: No intent rows for write commands; contract-only tracing, flagged per
  journey.
- G5: No intent rows for self-service leave/overtime/my-shifts (J16);
  placement undecided.
- G6: Users & Access ownership conflict between intents and contracts.
- G7: Organization owner split unconfirmed by inventory.
- G8: Expense capability inside `modules/people-payroll` (`expense-*` UI,
  `expense.ts`/expense adapters) has no `apps/people` route found; excluded
  from People journeys pending a placement decision. Do not claim it in `-02`.
- G9: Product/workplace People API directories are empty stubs; transport is
  the native proxy (`scripts/local/native-api-paths.json`), so there is no
  Next API contract to port literally.
- G10: Payroll posting intent wording is coarser than the contract gate.
- G11: P04-READY unmet (section 5 gate).
- G12: No Dioxus People UI crate exists; `-02` is new-crate work.

## 6. Evidence commands

Rerun from the repository root to confirm today's claims. Expected results
are the values observed while writing this scope.

```bash
# Queue: P05-PEOPLE-01..05 and P04-* all planned; P04-READY gate unmet
python3 -c "import json; q=json.load(open('docs/status/foundation/queue.json')); print([t for t in q['tasks'] if t['id'].startswith(('P05-PEOPLE','P04'))])"
python3 scripts/docs/foundation-progress.py

# Intent census: 237 rows = people 111, legal 78, learn 25, recruit 23
python3 -c "import csv,collections; r=list(csv.DictReader(open('docs/status/foundation/intents/people.csv'))); print(len(r), collections.Counter(x['owner'] for x in r))"

# Owner mapping: only benefits + people-payroll map to legacy product people
grep -E "^(benefits|people-payroll|organization|identity-access)," docs/status/foundation/inventory/owners.csv

# Every cited intent ID resolves in people.csv
python3 - <<'PY'
import csv,re
rows={r['case_id'] for r in csv.DictReader(open('docs/status/foundation/intents/people.csv'))}
ids=set(re.findall(r'T-[0-9a-f]+', open('docs/status/foundation/delivery/p05-people.md').read()))
print('missing:', sorted(ids-rows))
PY

# People routes exist in product assembly and mirror app tree
find products/people/ui/src/routes apps/people/src/app/holdings -name page.tsx | grep -E "payroll/(settings|dashboard|runs|advances|recoveries|history)|benefits/(mine|plans|enrollments)|users-access|roster|evaluation|hr-settings|clearance|hire-handoffs" | sort

# Representative page shapes: DestinationIndex vs presenter vs direct server call
cat "products/people/ui/src/routes/holdings/[holdingSlug]/people-organization/people/payroll/page.tsx"
cat "products/people/ui/src/routes/holdings/[holdingSlug]/people-organization/people/payroll/dashboard/page.tsx"
cat "products/people/ui/src/routes/holdings/[holdingSlug]/people-organization/people/roster/page.tsx"

# Retained TS vs Rust by owner, and the empty API stubs
python3 -c "
import pathlib
for root in ['modules/people-payroll/server/src','modules/benefits/server/src','modules/organization/server/src','modules/people-payroll/ui/src','products/people/ui/src','apps/people/src']:
    p=pathlib.Path(root); print(root, len(list(p.rglob('*.ts')))+len(list(p.rglob('*.tsx'))), len(list(p.rglob('*.rs'))))"
find products/people/ui/src/routes/api platform/workplace/src/routes/api/v1/holdings -name route.ts | grep -i people; echo "no people route.ts above = G9"

# Benefits native coverage and parity test named by the census
cat modules/benefits/server/docs/BENEFITS_ROUTE_CENSUS.md
cargo test --locked -p erpx-benefits-server --test benefits_route_compat

# No Dioxus people UI crate yet (launcher + erpx-ui only)
grep -E "people|benefits|organization" docs/status/foundation/delivery/crates.csv

# Retirement KPI baseline for section 4 deltas
bun scripts/testing/ts-execution-kpi.ts
```

