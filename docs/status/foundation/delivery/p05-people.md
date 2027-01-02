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

## 7. Release review submission (P05-PEOPLE-05)

Submission only: this section was refreshed on 2026-12-18 against the live
working tree at HEAD `6777bc0fd500ca4a67e1f903b378ca71992503be`, including the
uncommitted changes then present in `products/people/ui-dioxus/`,
`apps/launcher/src/people.rs`, and `platform/ui/src/foundation.rs`. It
supersedes the stale text that cited HEAD `20a10fff30`, 27 tests, four read
methods, and no standalone/Shell mounts. It is not certification, not
P04-READY, and not release authorization. Anything labelled unproven below
was not exercised against a live native server or database and was not
observed in a rendered DOM.

Crate under review: `products/people/ui-dioxus/` (`erpx-people-product-ui`):
`src/port.rs` (2902 lines), `src/screens.rs` (4604 lines), `src/people.css`
(52 lines), and `tests/screen_tests.rs` (3576 lines, 88 `#[test]` functions).
The `PeoplePort` trait in `src/port.rs` now has 22 methods, not four:
`list_people`, `get_person`, `get_person_profile`, `list_runs`, `get_run`,
`get_leave_summary`, `preview_leave`, `create_leave`, `get_leave`,
`cancel_leave`, `decide_leave`, `list_overtime`, `get_overtime`,
`preview_overtime`, `create_overtime`, `command_overtime`, `list_payslips`,
`list_run_payslips`, `get_payslip`, `get_payslip_export`, `get_benefits`, and
`get_benefit_detail`. Writes exist only for leave and overtime; there is no
payroll-run write, benefits command, roster, organization, evaluation,
clearance, hire-handoff, HR-settings, users-access, or payroll-settings
method. The 13 exported screens in `src/screens.rs` are `PeopleHome`,
`PersonList`, `PersonRecord`, `RunList`, `RunRecord`, `LeaveList`,
`OvertimeList`, `PayslipList`, `RunPayslipList`, `PayslipRecord`,
`BenefitsList`, `MyBenefitsList`, and `BenefitRecord`.

HTTP routes are built as `{base}/api/v1/holdings/{slug}` plus a suffix:
`/people-payroll/people-list`, `/people/{id}`, `/people/payroll/runs`,
`/people/payroll/runs/{id}` (`data.run`), `/leave/summary`,
`POST /leave-requests/preview`, `POST /leave-requests`,
`GET /leave-requests/{id}`, `/leave-requests/{id}/transition`,
`/leave-requests/{id}/approve`, `/leave-requests/{id}/cancellation-review`,
`/overtime-requests`, `POST /overtime-requests/preview`,
`POST /overtime-requests`, `/overtime-requests/{id}`,
`/people/payroll/payslips`, `/people/payroll/runs/{id}/payslips`,
`/people/payroll/payslips/{id}`, `/people/payroll/payslips/{id}/export`
(raw body, HTML-head and 1,000,000-byte checks), `/benefits` (with
`x-erpx-benefits-personal: 1` when personal), and `/benefits/{id}`.
`get_person_profile` is a two-leg read: the person raw record, then
`/people/explorer-detail?kind=person&id={engagement_id}&tab=Profile` with
`&archived=true` derived from the person status.

### 7.1 Journey-to-evidence table

| Journey (§2) | Dioxus evidence | Verdict |
| --- | --- | --- |
| J01 entry (sign-in, launch, work-role, holding frame) | No entry flow or holding frame in the crate. `PeopleError::Unauthorized` renders sign-in text only (`error_lines_and_retry_flags`). Entry/selection is supplied by the launcher/Shell hosts, not this crate. | Absent in crate; host-wired only |
| J02 directory | `list_people`/`get_person`/`get_person_profile` reads, client-side filter/pager helpers. Tests: `http_list_people_parse_array`, `http_get_person_parse_nested`, `http_get_person_profile_full_two_leg`, `http_get_person_profile_trimmed_leg_and_restricted_private`. Restricted profile (`fields: None`) has a dedicated notice. Explorer kinds other than the profile leg, current/archived lists as standalone journeys, and record-pane/requested-section variants have no dedicated port method. | Partial (list/detail/profile reads) |
| J03 organization, drafts, moves | No port method, no screen. | Absent |
| J04 roster | No roster port method or screen. `roster_shift_id` is only an overtime-details field. | Absent |
| J05 external / unclassified | No port method, no screen. | Absent |
| J06 hire handoffs | No port method, no screen. | Absent |
| J07 clearance | No port method, no screen. | Absent |
| J08 evaluation | No port method, no screen; compensation omission unproven. | Absent |
| J09 HR settings | No port method, no screen. | Absent |
| J10 users-access | No port method, no screen; IAM boundary (G6) untouched. | Absent |
| J11 payroll runs | `list_runs`/`get_run` reads only. Tests: `http_list_runs_parse_array`, `http_list_runs_parse_totals_net`, `http_list_runs_net_presence_rules`, `http_get_run_parse_detail`. Workspace, dashboard, pay-month record, and every run write (create/calculate/approve/post/correct/cancel) have no port method. | Partial (runs list/detail reads only) |
| J12 payroll settings / posting | No port method, no screen. | Absent |
| J13 advances / recoveries / history | No payroll-advance, recovery, or history port method or screen. | Absent |
| J14 payslips | `list_payslips`/`list_run_payslips`/`get_payslip`/`get_payslip_export` reads. Tests: `http_list_payslips_parse_and_shape`, `http_list_run_payslips_parse_and_shape`, `http_get_payslip_parse_statutory_detail`, `http_get_payslip_parse_company_detail`, `http_get_payslip_export_raw_bytes`, `mock_payslip_list_detail_export_and_gates`. Retained-bytes behaviour is proven only against canned export bodies. | Partial (list/detail/export reads) |
| J15 benefits | `get_benefits`/`get_benefit_detail` reads in `BenefitsList`/`MyBenefitsList`/`BenefitRecord`; screen gate helpers for plan/window/dependent/election actions are present and unit-tested (`benefit_gate_matrix`, `benefit_election_gate_matrix`, `mock_benefits_workspace_detail_and_gates`), but the port has no benefits write method, so those actions are gates over read data, not exercised commands. | Partial (workspace/detail reads; no write) |
| J16 / Shell task surface | Leave and overtime self-service now have port methods and screens (`LeaveList`, `OvertimeList`; tests in §7.5). No `tasks/people_payroll` deep link exists in the crate, launcher, or Shell panel. | Partial (leave/overtime); task deep link absent |

Screen-level helpers are covered at unit level only. No mounted Dioxus
render, browser DOM, keyboard walk, reduced-motion, offline, or viewport
evidence is recorded in this crate: `tests/screen_tests.rs` uses a recording
`Rec` transport and a `Mock` port, with no `VirtualDom`/test-renderer
harness and no listener on the canned `127.0.0.1:4100` base URL.

### 7.2 Standalone and Shell wiring (live inspection)

Standalone (`apps/launcher`): `apps/launcher/Cargo.toml` depends on
`erpx-people-product-ui`; `apps/launcher/src/main.rs` registers
`select::Product::People => people::PeopleStandalone`. In
`apps/launcher/src/people.rs`, `PeopleStandalone` builds one
`HttpPeoplePort` from `select::stand("PEOPLE")` (base, slug, headers),
attaches `select::context("PEOPLE")` when present, and uses
`erpx_ui::live_transport()`. Its `Screen` enum has 13 variants matching the
13 exported crate screens, navigated by a tab bar; `Person`, `Run`,
`RunPayslips`, `Payslip`, and `Benefit` records open through a manual
ID-lookup box (non-blank ID required, Enter or Open). The file carries 2
unit tests (`every_screen_has_unique_key_and_label`,
`lookup_open_requires_a_nonblank_id`); they were inspected, not run in this
lane. This proves wiring by inspection only — no standalone opening,
rendered DOM, or live call is recorded here.

Shell (`platform/ui`): `platform/ui/Cargo.toml` depends on
`erpx-people-product-ui`. In `platform/ui/src/foundation.rs`,
`live_people_port` builds the same `HttpPeoplePort` from the live config
(fingerprint transport, blocked transport on config error, optional live
context), and `PeoplePanel` mounts only three of the thirteen screens —
`PeopleHome`, `PersonList`, and `RunList` — inside a `People` card. The
panel is gated by `people_active` (area must be exactly `people_payroll`
with a server section/tile entitlement; see the two
`people_active_*` unit tests in the same file) and rendered only when
`people_on` is true. `PersonRecord`, `RunRecord`, `LeaveList`,
`OvertimeList`, the payslip screens, and the benefits screens are therefore
mounted standalone but not in Shell. This corrects the expectation in the
2026-12-17 lead update below that Shell mounts for `LeaveList`,
`PersonRecord`, and `RunRecord` were proven: on live inspection they are
not in `PeoplePanel`.

### 7.3 Allowed and denied summary (from tests)

- Allowed: HTTP 200 with the expected envelope parses into typed rows
  (list/detail/profile, leave, overtime, payslip, and benefits found tests
  in §7.1/§7.5). An empty list is a valid empty page, not an error
  (`empty_pages_have_no_rows`).
- Denied: 401 and 403 map to `PeopleError::Unauthorized` on lists and
  details, never to `None`
  (`http_unauthorized_maps_to_error`,
  `http_detail_denied_is_unauthorized_not_none`, including server code
  `PERSON_DETAILS_FORBIDDEN`; leave/overtime/payslip/benefits error tests
  map forbidden the same way).
- Not-found is code-aware on person/run/profile details only: 404 with
  `PERSON_NOT_FOUND`, `PAYROLL_RUN_NOT_FOUND`, or
  `EXPLORER_ITEM_NOT_FOUND` returns `None`; any other 404 code, or a
  codeless 404, is `PeopleError::NotFound`, and a list 404 is also
  `NotFound`
  (`http_not_found_detail_is_none`, `http_detail_generic_404_is_not_none`,
  `http_get_person_profile_not_found_legs`).
- Local validation: empty holding slug, empty record id, invalid leave/
  overtime details, duplicate/changed plan input, and invalid idempotency
  keys fail as `PeopleError::Invalid` before any transport call, and a
  result-unknown create/cancel/decide reuses its key instead of minting a
  second command (`http_validation_errors_stay_local`,
  `http_create_leave_local_validation_stays_local`,
  `http_create_leave_result_unknown_lock_reuses_key`,
  `leave_plan_gates_and_lock`, `cancel_plan_gates_and_result_unknown_lock`,
  `leave_decide_plan_changed_input_remints_key`,
  `overtime_create_plan_changed_details_remints_key`,
  `overtime_command_plan_lock_and_changed_input`).
- Transport and malformed bodies: transport failure, 5xx, missing envelope,
  wrong row shape, id mismatch on detail, malformed leave/overtime/
  payslip/benefits bodies, and non-HTML or oversized payslip exports all
  map to `PeopleError::Unavailable`
  (`http_unavailable_on_transport_and_server_errors`,
  `http_detail_transport_is_unavailable`, malformed tests in §7.1,
  `http_payslip_malformed_is_unavailable`,
  `http_get_benefits_malformed_is_unavailable`).
- Unproven: signed-out vs other-holding actors against the live server,
  purchase fences, compensation omission, own-recipient payslip/benefits
  axes, record-reads-by-id-only against a live owner
  (`http_record_reads_are_by_id_only` is recording-transport only), and
  every write command in §3 beyond the leave/overtime request shapes.

### 7.4 Round-trip statement

Proven: recording-transport and mock round trips only. `Rec` (a fake
`Transport`) captures the request method, URL, and headers (and POST body)
and replays canned JSON; `Mock` proves screen row selection and gate
helpers without HTTP. The request-shape tests prove the URLs, `host`,
`accept`, context headers, and idempotency keys the client sends, for
people, runs, profile, leave, overtime, payslips, and benefits.

Owed (unproven): any round trip against the live native owner routes and a
real database — including holding/company scoping, branch/department
filtering, cross-holding denial, persisted payroll data rendering
unchanged, and a leave/overtime command persisting server-side and
re-reading identically. No live-DB proof, browser/rendered-DOM proof, or
standalone/Shell opening is recorded here, so no §3 round trip (payroll
prepare→approve→post, payslip retained bytes from a posted run, recovery
installment, roster publish, benefit election write) is claimed.

### 7.5 Server/client gaps the client cannot close alone

- Person detail carries `branch_id`, never `branch_name`: the list route
  joins `organization_nodes` for `branch_name`, but `person_detail_of`
  reads `branch_id`, so `PersonRecord` shows the id where the list shows
  the name. Showing the name needs an organization lookup route or a
  detail payload change server-side.
- Payment-only run net can still be blank in the client: `get_run` reads
  only `data.run` and `net_of` reads only that row's `net_payable_minor` /
  `totals_json.net`, with no sibling payment-batch net read. A run whose
  money lives only in the payment batch therefore renders an empty net.
- Branch-header translation is no longer the stale risk for the people
  list/profile legs: the port sends `x-erpx-workspace-branch` /
  `x-erpx-workspace-department` from `Context`, and the native
  people-list ingress now reads exactly those names (rejecting the legacy
  `x-erpx-context-branch`/`x-erpx-context-department`). Direct-to-native
  filtering for those legs is therefore header-compatible by inspection;
  it remains unproven live (§7.4), and other owner routes were not checked
  here.
- Runs over 2000 error server-side with no client cursor: the runs read
  fetches `LIMIT 2001` and rejects more than `RUN_LIMIT` (2000) rows as
  source-invalid. A server `runs-page` cursor route exists, but
  `list_runs` still calls `/people/payroll/runs` with no cursor, so
  holdings past the limit get an error instead of a next page.

### 7.6 Verbatim crate evidence

Run in the Foundation container (bind-mounted checkout), 2026-12-18,
`CARGO_BUILD_JOBS=1`, `ERPX_BUN_BIN=/usr/local/bin/bun`. The shared build
lock delayed the run (`Blocking waiting for file lock on build directory`,
finished in 11m 40s) but did not change the result:

```bash
DOCKER_CONTEXT=colima-erpx-foundation ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1 docker-compose -f .devcontainer/foundation/compose.yaml exec -T workspace sh -c 'cd /workspace/erpx && export ERPX_BUN_BIN=/usr/local/bin/bun CARGO_BUILD_JOBS=1 && cargo test --locked -p erpx-people-product-ui --test screen_tests'
```

```text
warning: profiles for the non root package will be ignored, specify profiles at the workspace root:
package:   /workspace/erpx/modules/ai-platform/server/Cargo.toml
workspace: /workspace/erpx/Cargo.toml
    Blocking waiting for file lock on build directory
    Finished `test` profile [unoptimized] target(s) in 11m 40s
     Running tests/screen_tests.rs (target/debug/deps/screen_tests-d09719cb37711416)

running 88 tests
test benefit_election_gate_matrix ... ok
test benefit_rows_and_election_filter ... ok
test benefit_gate_matrix ... ok
test empty_pages_have_no_rows ... ok
test cancel_plan_gates_and_result_unknown_lock ... ok
test http_benefit_validation_stays_local ... ok
test http_benefits_errors_map_honestly ... ok
test http_cancel_leave_forbidden_and_server_validation ... ok
test error_lines_and_retry_flags ... ok
test http_cancel_leave_errors ... ok
test http_command_overtime_server_validation_and_local ... ok
test http_command_overtime_shape_and_parse ... ok
test http_create_leave_errors ... ok
test http_cancel_leave_request_shape_and_parse ... ok
test http_create_leave_local_validation_stays_local ... ok
test http_command_overtime_errors ... ok
test http_create_leave_request_shape_and_parse ... ok
test http_create_overtime_forbidden_unknown_and_validation ... ok
test http_create_leave_result_unknown_lock_reuses_key ... ok
test http_create_leave_forbidden_and_server_validation ... ok
test http_decide_leave_errors ... ok
test http_create_overtime_shape_and_parse ... ok
test http_decide_leave_server_validation_and_local ... ok
test http_detail_generic_404_is_not_none ... ok
test http_detail_denied_is_unauthorized_not_none ... ok
test http_detail_transport_is_unavailable ... ok
test http_decide_leave_shapes_and_parse ... ok
test http_get_benefit_detail_parse_shape_and_mismatch ... ok
test http_get_benefits_parse_workspace_and_purchase ... ok
test http_get_benefits_malformed_is_unavailable ... ok
test http_get_leave_errors ... ok
test http_get_benefits_request_shape_and_personal_header ... ok
test http_get_leave_summary_errors ... ok
test http_get_overtime_parse_decide_detail ... ok
test http_get_payslip_export_raw_bytes ... ok
test http_get_payslip_parse_company_detail ... ok
test http_get_leave_parse_detail ... ok
test http_get_person_malformed_is_unavailable ... ok
test http_get_person_parse_nested ... ok
test http_get_person_parse_trimmed ... ok
test http_get_payslip_parse_statutory_detail ... ok
test http_get_person_profile_archived_flag_from_status ... ok
test http_get_person_profile_denied_and_malformed_legs ... ok
test http_get_person_profile_full_two_leg ... ok
test http_get_leave_summary_parse_and_setup ... ok
test http_get_run_malformed_is_unavailable ... ok
test http_get_person_profile_trimmed_leg_and_restricted_private ... ok
test http_get_person_profile_not_found_legs ... ok
test http_list_overtime_parse_and_shape ... ok
test http_list_people_malformed_is_unavailable ... ok
test http_get_run_parse_detail ... ok
test http_list_people_null_names_are_not_the_id ... ok
test http_list_people_parse_array ... ok
test http_list_people_request_shape ... ok
test http_list_run_payslips_parse_and_shape ... ok
test http_list_runs_malformed_is_unavailable ... ok
test http_list_runs_net_presence_rules ... ok
test http_list_runs_parse_array ... ok
test http_list_runs_parse_totals_net ... ok
test http_not_found_detail_is_none ... ok
test http_payslip_errors_map_honestly ... ok
test http_overtime_errors ... ok
test http_payslip_validation_stays_local ... ok
test http_list_payslips_parse_and_shape ... ok
test http_preview_leave_request_shape_and_parse ... ok
test http_preview_leave_errors ... ok
test http_payslip_malformed_is_unavailable ... ok
test http_preview_overtime_shape_and_parse ... ok
test http_record_reads_preserve_error_semantics ... ok
test http_preview_overtime_errors ... ok
test http_unavailable_on_transport_and_server_errors ... ok
test http_record_reads_are_by_id_only ... ok
test leave_decide_plan_changed_input_remints_key ... ok
test leave_decide_plan_gates ... ok
test leave_plan_gates_and_lock ... ok
test mock_benefits_workspace_detail_and_gates ... ok
test mock_failure_surfaces_error ... ok
test mock_payslip_list_detail_export_and_gates ... ok
test mock_people_list_then_record_selection ... ok
test http_validation_errors_stay_local ... ok
test http_unauthorized_maps_to_error ... ok
test mock_run_list_then_record_selection ... ok
test money_formats_minor_units ... ok
test overtime_create_plan_changed_details_remints_key ... ok
test overtime_command_plan_lock_and_changed_input ... ok
test overtime_form_and_plan_gates ... ok
test run_title_falls_back_to_period_range ... ok
test overtime_filter_and_rows ... ok

test result: ok. 88 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.02s
```

### 7.7 Recommendation: NO-GO for release

Recommend **no-go** for release of the People family. The crate now proves
a broad honest pattern slice (people list/detail/profile, payroll runs
list/detail, leave and overtime read/preview/create/cancel/decide shapes,
payslip list/detail/export reads, and benefits workspace/detail reads,
with code-aware not-found, denied, malformed, transport, and local
validation handling; 88 passed in the container, §7.6), and both hosts
wire it — 13 screens standalone, 3 screens in Shell (§7.2). Release
blockers remain:

1. J03–J10 plus J12–J13, the J01 entry flow in-crate, and the Shell
   `tasks/people_payroll` deep link have no port methods or screens; most
   of §2 is still absent, not partially evidenced (§7.1).
2. No live round trip and no rendered DOM: recording-transport and mock
   tests only; live native-server/database proof, browser render proof,
   and standalone/Shell opening are all owed (§7.4). Shell also mounts
   only `PeopleHome`/`PersonList`/`RunList`, so `LeaveList`,
   `PersonRecord`, and `RunRecord` are unproven in Shell even by wiring
   inspection (§7.2).
3. Client/server gaps in §7.5 (detail `branch_name`, payment-only net
   blank, >2000-runs error with no client cursor) are open and cannot be
   closed client-side alone.
4. No payroll-run or benefits write journey is implemented or proven
   (payroll lifecycle, roster, evaluation, benefits commands, clearance,
   hire handoffs), so the §3 `-04` correctness cases beyond leave/overtime
   request shapes and read allow/deny remain unproven.

Next executable step: keep P05-PEOPLE-05 as submitted-not-certified;
extend the port journey-by-journey (J03–J10, J12–J13, payroll/benefits
writes, Shell task deep link, and the remaining Shell mounts), prove each
against the live native owner and a rendered standalone/Shell DOM before
re-submission. Retained-TS retirement deltas (§4) remain zero for People
until a Dioxus surface passes its live round trip.

### 7.8 Executed-evidence refresh (DOC-PEOPLE-64, 2026-12-18)

Documentation-only refresh. No cargo, docker, or build was run in this
lane, so every count below is taken from an executed log and receipt under
`.scratch/dev/managed-fleet/`, never re-run here. Receipt `exit_code` is
the lane process exit, not a test count; counts are quoted only where the
log itself states them. This subsection supersedes the stale counts in
§7.6 (88 tests at HEAD `6777bc0fd5`) and the three-mount Shell statement
in §7.2 for the working tree only; the pushed state is stated separately
below. The §7.7 recommendation is unchanged.

| Leg | Executed evidence | Verdict |
| --- | --- | --- |
| Screen tests (`screen_tests`) | `IMPL-PEOPLE-JOURNEY-59.log` (receipt `exit_code` 0): `screen_tests` 142 passed, 0 failed, in one sequential container run. Earlier counts in the same log series (88, 113, 123, 134, 142) are superseded by this latest run. | GREEN (executed, working tree at log time) |
| Rendered tests (`rendered_tests`) | `FIX-PEOPLE-RENDER-31.log`: `cargo test --locked -p erpx-people-product-ui --test rendered_tests` finished `31 passed; 0 failed; 0 ignored`. The same 31 is included in the JOURNEY-59 sequential run. The earlier compile failure in `VFYA-PEOPLE-27.log` (0 executed) is superseded by the FIX lane. | GREEN (executed) |
| Crate total (lib + screen + rendered + doc) | `IMPL-PEOPLE-JOURNEY-59.log`: lib unit 42 passed, `rendered_tests` 31 passed, `screen_tests` 142 passed, doc-tests 0 — 215 passed, 0 failed, including 7 new payroll-lifecycle tests. Corroborating sequence: JOURNEY-53 totalled 199 (26 + 31 + 142) and JOURNEY-55 totalled 208 (35 + 142 + 31), so the total grows only where a log states it. | GREEN (executed, working tree at log time) |
| Live Postgres round-trip (`people_live_round_trip_postgres`) | `RUN-PEOPLE-LIVE-ROUND-TRIP-POSTGRES-42.log`: tests passed 0, failed 0, executed 0 (attempt 1 OOM-killed compiling `erpx-finance-server`, attempt 2 stopped unfinished). `RUN2-PEOPLE-LIVE-46.log`: Phase 1 `--no-run` build never finished, no test result. `RUN3-PEOPLE-LIVE-46.log`: six short attempts plus a queued persistent attempt, no result. No later people live log records a pass. | PENDING — missing lane: rerun the RUN2/RUN3 command (`cargo test --locked -p erpx-platform-composition --test people_live_round_trip_postgres --no-run`, then the built binary with `ERPX_TEST_ADMIN_URL` set) in the Foundation container until a `test result` line exists |
| Shell parity wiring (`platform/ui/src/foundation.rs`) | Pushed HEAD: `PeoplePanel` stacks 3 mounts (`PeopleHome`, `PersonList`, `RunList`) behind `people_active`/`live_people_port`, as in §7.2. Working tree (inspected in this lane, uncommitted): `PeopleScreen` has 38 variants and the panel has 38 match arms, matching the static claim in `IMPL-SHELL-PEOPLE-11.log`. That log also states `cargo test --locked -p erpx-ui` never finished, and no later green `erpx-ui` people log exists. | PENDING (executed test) — wiring present in working tree only; missing command: `cargo test --locked -p erpx-ui` (people panel/`people_active`) in the Foundation container, then commit the working-tree panel |
| Latest pushed family commit | `git log` on `origin/codex/erpx-dioxus-foundation`: `0fd61750e08b257c158b0e33b736e0abfd171890` (2026-12-18, "people ui: journey implementation [skip ci]", `products/people/ui-dioxus/{lib,port,screens}.rs`). In this lane `git ls-remote` and local HEAD both resolved to `086fc39305bffc44d4c3fdc385056dadb9ae01de`, and no unpushed people commit exists. The working tree still carries uncommitted changes in `platform/ui/src/foundation.rs` and `products/people/ui-dioxus/src/{lib,port,screens}.rs` on top of that push, so the 215-count and 38-arm states above are working-tree evidence, not pushed-state evidence. | PUSHED (cited commit); working-tree delta unpushed |
| Remaining journeys and browser proof | `IMPL-PEOPLE-JOURNEY-59.log` remaining gaps: run adjustments/corrections, accounting-preview, export-review, issue-payslips, remit/other-remittances, readiness reads, payment batches, pay-group schedules, compensation, directory invitations, engagement transitions, access review, lifecycle cases/packages, org acceptance, Thai profile decisions, templates, worker-startup journeys. No standalone/Shell browser opening, viewport, keyboard, or reduced-motion log exists for People. | PENDING — missing lanes: one journey lane per gap above plus a rendered standalone/Shell opening lane; no command in the fleet logs discharges them yet |

Net effect on §7.7: the crate-quality blocker is now discharged by
executed evidence (215 passed, rendered suite green), but blockers 2–4
stand until the live Postgres round-trip executes green, the `erpx-ui`
Shell test runs green on the 38-arm working-tree panel and that panel is
pushed, and the remaining journey gaps gain executed proof. Recommendation
remains **NO-GO for release**; P05-PEOPLE-05 stays submitted-not-certified.


## 2026-12-17 lead acceptance update

REV-PEOPLE-04 aligned the stylesheet with the shared tokens and REV-PEOPLE-05 independently passed every acceptance criterion: 44 passed, 0 failed (erpx-people-product-ui, container, CARGO_BUILD_JOBS=2), committed 10ed00738b. P05-PEOPLE-04 (Verify correctness) is therefore done for the implemented slice. P05-PEOPLE-05 stays in review until the live round trip and the launcher/Shell mounts for LeaveList, PersonRecord, and RunRecord are proven.

### -04 Verify correctness evidence (lane 243, 2026-12-19): BLOCKED on infrastructure

No product verdict recorded. Harness-B assembly passed (lane PG 4 DBs + roles, scanner defs, synthetic first-admin bootstrap; first attempt's `--local-config` rejection traced to missing `private-field-api` in the shared binary). Every journey leg NOT RUN: server builds OOM-killed (`sccache: Compiler killed by signal 9`), then host data volume hit 100% (295Mi avail) wedging the VM fleet-wide — cargo lock EIO, all docker exec failing, container meta.db EIO. The only available server binary predates the stamp-fix commits and was not used as write-leg evidence. Drivers/probe written and rerun-ready (recipe in lane report); fixture SQL generated but never applied. Resume lane 274 dispatched after disk remediation. Evidence: `.scratch/dev/ember-native/lane243/REPORT.md`.

### -04 resume evidence (lane 274, 2026-12-19): write PASS, snapshot read FAIL on missing control pool


P05-PEOPLE-04 live verify-correctness evidence (lane 274 resuming lane 243, harness B: disposable lane PostgreSQL `erpx_local_274_*` 480 migrations, configured 4-database Local install, real jobs worker, production-api server freshly rebuilt at HEAD `00545980de` — 27m03s, dispatch-probed for `--local-config`, stamp-capture commits `17802fe219`/`22dc5542c5` effective — behind a byte-identical-to-lane-258 DOM bundle): health 200 `schemaVersion 480 writesAllowed true` scanner/preview/jobs ready. Stamped API: people-list and payroll-runs reads 200 (payroll runs with full echoed context); the sanctioned people-relationship write round-trips — preview 200 → apply 200 (`iam-organization-…` v1, DB read-back verified), replay with the same idempotency key 409 `IDEMPOTENCY_CONFLICT` with no duplicate. Partial-role (finance-only) stamped reads deny 403 `MODULE_UNAVAILABLE`. Browser: Shell sign-in→select→People & Payroll panel renders the People permission card and 40-tile list, People home mounts, start-page preference saves `people_payroll` via UI with read-back; the partial fixture's `?area=people_payroll` deep link shows `Area not available` / `isn't available for your role` with a Finance-only home and a clean `?area=finance` control. Two product defects block certification: (1) the relationships Snapshot GET deterministically 503s `IDENTITY_ACCESS_UNAVAILABLE` because `people_command`'s snapshot branch requires the Control pool (`identity_access.rs:876`) but the Local composition builds its people-relationships backend without `.with_control_pool` (`private_development_api.rs:12585`, unlike sibling backends at :12627+) — preview/apply unaffected, so no API read-back of the write exists; (2) browser people-list fetches 422 (no stamp headers on the wire; stamped probe 200) leaving the People home directory card in error, and standalone `?product=people` mounts its tab chrome unauthenticated (fail-open mount; data legs still fail closed, no leak). Recommendation: NO-GO to certify P05-PEOPLE-04 until the control-pool wiring (or holding-only snapshot fallback) lands, browser stamp transport or the 422 contract is settled, and the standalone entry holds session/context before mounting; then rerun snapshot read-back + People home legs. Evidence: `.scratch/dev/ember-native/lane274/REPORT.md` + logs/screenshots.



## Release review submission pack (P05-PEOPLE-05, lane 354, 2026-12-19)

Submission pack assembled docs-only (lane 354; no code, no new test claims) for `P05-PEOPLE-05` ("Submit for release review") on `codex/erpx-dioxus-foundation`, checkout HEAD `37eec5a9f2` at assembly. It appends after the lane 274 `-04` resume receipt above and supersedes §§7.6–7.8 only where they predate lanes 274/289/319; §7's journey-to-evidence table, allowed/denied roles, data round-trip statement, and earlier counts keep their recorded scope and lanes, and no locked number in §7 may be quoted without its lane and SHA. Submission for review is not certification and not release authorization (§3 `-05`): anything marked unproven or pending below is unproven/pending for the reviewer. Queue at assembly (read, not edited): `P05-PEOPLE-01` done, `-02` review (integrated), `-03` review (integrated), `-04` review, `-05` review (integrated).

### `-02`/`-03`/`-04` verdicts packed (recorded evidence only)

| Task | Recorded verdict | Lane / commit pointers |
| --- | --- | --- |
| `-02` Standalone use | Review, integrated (queue). Lane 274 browser: admin `?product=people` renders the People tab strip/home PASS; partial standalone mounted tab chrome unauthenticated (fail-open mount, data legs fail closed, no company data leaked) — since fixed by the lane 289 sign-in gate (below). Live standalone re-drive still PENDING (lane 335 in flight, no report yet). | `.scratch/dev/ember-native/lane274/REPORT.md`; gate `2259fa68aa` (lane 289) |
| `-03` Open in ERPX (Shell integration) | Review, integrated (queue). Lane 274 Shell admin PASS: sign-in → select → People & Payroll panel with the People permission card and 40-tile list, People home mounts, start-page preference saves `people_payroll` via UI with read-back. Partial deep link `?area=people_payroll` denied PASS (`Area not available`, Finance-only home, clean `?area=finance` control). Note: browser people-list fetch 422 leaves the People home directory card in error (residual 2). | `.scratch/dev/ember-native/lane274/REPORT.md` |
| `-04` Verify correctness | Lane 274 resume (harness B, server rebuilt at `00545980de`, stamp-capture `17802fe219`/`22dc5542c5` effective): health 200 `schemaVersion 480 writesAllowed true`; stamped people-list and payroll-runs reads 200 PASS; sanctioned people-relationship write PASS (preview 200 → apply 200 v1, DB read-back verified, same-key replay 409 `IDEMPOTENCY_CONFLICT`, no duplicate); partial stamped reads deny 403 `MODULE_UNAVAILABLE` PASS. Relationships Snapshot read FAIL: deterministic 503 `IDENTITY_ACCESS_UNAVAILABLE` (control-pool wiring, residual 1) — fixed in lane 319 (`3a6a6ab39c`), live re-drive lane 335 in flight = PENDING. | Lane 274 `.scratch/dev/ember-native/lane274/REPORT.md`, recorded in `212baa2ad4`; binary HEAD `00545980de`; DOM bundle byte-identical to lane 258 at `148c38b085` |

Fixture corrections recorded in lane 274 (append-only role revisions after the immutable-evidence trigger `ERROR: Immutable IAM evidence` on UPDATE): (1) "`module.people_payroll.read` missing → `effective_modules` strips `people_payroll` (`work_admission.rs:60-69`) → payroll-runs and relationships both `403 MODULE_UNAVAILABLE` despite the module being assigned. Fixed as role revision 2" (`logs/06-seed-fix-module-perm.log`). (2) "Catalog-live `payroll.*` perms missing (`payroll.read/prepare/approve/calculate/configuration.read/payment.prepare/payment.execute/payment.read` — all verified in `iam_permissions`) → payroll runs `403 PERMISSION_REQUIRED`. Fixed as revision 3, plus the missing `iam_members` row (`local:<user_id>` principal shape per `control_read_plan.rs:6410` test seed) that `current_authority` joins (`people_access_postgres.rs:352`)" (`logs/06-seed-fix2.log`).

Lane 289 standalone gate: "`?product=people` mounted People tab chrome unauthenticated: `PeopleStandalone` constructed `HttpPeoplePort` unconditionally and only attached context when the native env fallback (`crate::select::context("PEOPLE")`) happened to be set. Data legs failed closed (no leak), but there was no sign-in gate. Fixed by mirroring the landed CRM (`01c6dc3862`) / Service / POS pattern exactly." Landed as `2259fa68aa` (`apps/launcher/src/people.rs` only); lane 289 host run `cargo test --locked -p erpx-launcher people`: 7 passed (5 pre-existing + 2 new gate tests), 0 failed (`.scratch/dev/ember-native/lane289/REPORT.md`). No live browser re-drive of the gate is recorded yet.

Supporting crate evidence already recorded in §7.8 (not re-run in this lane, counts bound to their lane/SHA): `screen_tests` 142 passed, `rendered_tests` 31 passed, lib 42 passed — 215 passed, 0 failed at `IMPL-PEOPLE-JOURNEY-59` (working tree at log time). Earlier counts in §7.6 (88 passed at `6777bc0fd5`) and the pushed family commit `0fd61750e08b` are superseded slices per §7.8 and are not cited as current counts here.

### Known residuals (not closed by this pack)

1. **Relationships Snapshot 503 (control-pool) — fix landed, re-drive pending.** Lane 274 verbatim: "the relationships Snapshot GET deterministically 503s `IDENTITY_ACCESS_UNAVAILABLE` because `people_command`'s snapshot branch requires the Control pool (`identity_access.rs:876`) but the Local composition builds its people-relationships backend without `.with_control_pool` (`private_development_api.rs:12585`, unlike sibling backends at :12627+) — preview/apply unaffected, so no API read-back of the write exists". Lane 319 item 6 landed the fix at `private_development_api.rs:12617` (`.with_control_pool(pools[0].clone())`, commit `3a6a6ab39c`), with lane 319 residual verbatim: "Live re-drive still owed by verification lanes: POS/CRM/maintenance/Service data legs and people-relationships snapshot read need a PDA rebuild+restart (not done here per instructions) and harness-B/probe reruns (lanes 247/256/272/274 shapes) to certify items 1–4 and 6 end-to-end." Lane 335 re-drive is in flight (logs `00-baseline`/`01-dx-*` only, no `REPORT.md` at assembly) = PENDING.
2. **Browser people-list 422.** Lane 274 verbatim: "Browser fetches carry no `x-erpx-context-*` stamp headers on the wire (fleet-wide note, lane 269); stamped probe read is 200. People home card renders `!` "Use one bounded people-directory selection."" Lane 274 recommendation verbatim in substance: NO-GO to certify until "browser stamp transport or the 422 contract is settled"; no settlement is recorded yet.
3. **Tier-2 acceptance stays at the P08 gate per the two-tier policy.** This pack does not claim tier-2 done. Per §3 `-05`, readiness and approval status are recorded separately and release authorization is never inferred from submission.
4. **Still pending from §7.8, not superseded by lanes 274/289/319:** live Postgres round-trip (`people_live_round_trip_postgres`) 0 executed; Shell `erpx-ui` test execution on the 38-arm working-tree panel never finished; remaining journey gaps (run adjustments/corrections, accounting-preview, export-review, issue-payslips, remit/other-remittances, readiness reads, payment batches, pay-group schedules, compensation, directory invitations, engagement transitions, access review, lifecycle cases/packages, org acceptance, Thai profile decisions, templates, worker-startup journeys); no standalone/Shell browser viewport/keyboard/reduced-motion log. Client/server gaps in §7.5 (detail `branch_name`, payment-only net blank, >2000-runs error with no client cursor) also stand.

### Recommendation: go / no-go for release review

**GO to release review. NO-GO for release of the People product, for route retirement, and for any certification claim.**

Grounds, strictly from the records above: `-02` and `-03` are integrated, `-04` reads and the sanctioned write round-trip passed live in lane 274, and both blocking wiring defects have landed fixes (gate `2259fa68aa`, control pool `3a6a6ab39c`) — enough to submit the slice for release review. The pending lane 335 snapshot-read-back re-drive, the open browser 422 contract, tier-2 acceptance held at the P08 gate, and the pending executions in residual 4 keep People itself out of release and keep every legacy People route retained (§4). Reviewer next action: complete the lane 335 re-drive (snapshot read-back + People home legs on the fixed wiring), settle the 422 contract, and confirm residuals 2–4 before any readiness status changes.

### -02 lane 460 live re-drive (2026-12-21, brackets `77001`→`99987`)

Live PDA + gateway drive, sign-in/company-select/assignment-select redone on both pids with identical verdicts (HEAD `6f05a247fe`→`64220a78eb`, people paths unchanged).

Assignment select: `hr_admin` select PASS (`revision=2 assignmentVersion=3`) but every hr_admin leg then failed the module gate (`403 MODULE_UNAVAILABLE`); the follow-on `holding_owner` select (labeled deviation) is the passing actor. Synthetic persisted selection now sits at `holding_owner`.

PASS (holding_owner, PDA stamped): people-list `200` (133 rows), payroll-runs `200` (3), payslips `200` (0), snapshot `200` — lane 274 residual 1 DISCHARGED (zero `503` in any log; PDA + gateway `200`). Leave PDA `200`; roster derived-dept `200 len=316`, bare `503 PEOPLE_PAYROLL_ROSTER_UNAVAILABLE`, wrong-dept `403 ROSTER_SCOPE`. Signed-out deny `401`/`422`/`409` only, cross-holding `404` — no leak. Browser signed-out gate card exact (lane 455 live-gate leg discharged); browser signed-in `holding_owner`: People home + full tab strip mount, payroll-runs card PASS (`3`).

BLOCKED: people-list gateway `404` (unproxied) blocks the browser directory card (`That record was not found.`); leave-summary gateway `502`; benefits `403 PACKAGE_REQUIRED` both paths (needs package fixture); browser port never sends `x-erpx-context-user` (leave/roster screens cannot pass by construction). Payroll writes NOT RUN (lane 335 disposable slice owns them).

`-02` remains NOT Done-ready until (1) the gateway people-list proxy + leave `502` diagnosis, (2) the port context-user fix, and (3) a benefits package fixture land; tier-2 acceptance still held at the P08 gate. Evidence: `.scratch/dev/ember-native/lane460/REPORT.md`.

### -02 lane 471 browser re-drive (2026-12-21, HEAD `66c4f7d39b` task / `40d0d152ab` end)

Bundle provenance proven (lane 451 release DOM bundle reused; `git diff ea622b5a71..HEAD` over people paths empty; SHAs `1f82ebe0…a7b998` / `420eb0f1…f9ceb2e43`). Mount via own scratch proxy on `:3471` upstream = gateway `:3100` (lane 451 pattern; PDA pid `99987` + gateway `12590` unchanged, health 200/200, proxy terminated at end).

Signed-in `holding_owner`: signed-out gate card exact PASS; People home PASS (`133` First page, payroll runs `3`); directory card PASS — `133 of 133 people`, `Page 1 of 7`, `people-list -> 200` len 92925 — **lane 274 residual 2 discharged in browser** via the lane 465 gateway route; payroll-runs card PASS (`3 of 3`); leave card PASS via gateway (`Leave setup required`, `leave/summary -> 200`; PDA-direct stamped still 422 — gateway supplies user context, port fix still owed for non-gateway paths); benefits card BLOCKED package-bound (`403 PACKAGE_REQUIRED`; UI conflates it with session expiry — wording defect noted). API corroboration PDA+GW identical (people-list 200×133, runs 200×3, payslips 200×0, benefits 403); signed-out denies no leak; signed out at end.

Remaining for `-02`: benefits package fixture (lane 474 traced: Enforced `people.benefits` needs `people-benefits` v1 + dependency `people` v1 grants on `acme-co`; seeder exists in the composed benefits suite, lead SQL spec in lane 474 report), the port `x-erpx-context-user` fix, and the registered-origin mount. Evidence: `.scratch/dev/ember-native/lane471/REPORT.md`.

### -02 lane 474 trace + lead seed (2026-12-21)

Trace: benefits route hardcodes the Enforced `people.benefits` History inspection (`benefits.rs:152` fetch; `workspace.rs:155` `require_history()`), decided over `company_package_grants`/`company_package_history_rights` (`packages.rs:109`): needs `people-benefits` v1 **plus** dependency `people` v1 (`packages.v1.json`). Synthetic `acme-co` had neither source row; disposable composed-harness proof passes 200 with both grants and denies 403 without. Lead seeded the dev business DB (`erpx_dev_h001_write`) per the lane 474 spec — both grants `active` v1 `starts_at=0` `ends_at NULL` plus matching `company_package_grant_events` (insert-only, pre-checked zero existing rows, reversible by deleting those two grant ids) — then re-probed: benefits `200` len 3839 on **both** PDA-direct and gateway (baseline rerun moments before seeding: `403 PACKAGE_REQUIRED` both paths). Evidence: `.scratch/dev/ember-native/lane474/REPORT.md`, `seed-lead.py`.

### Scoped verification appendix (2026-12-26, tested WIP at `007a39284c`)

Documentation-only appendix. No status changes: this note records executed
test counts only and changes no task, review, readiness, or release verdict
in this file or on the board. History above is preserved unchanged.

| Leg | Executed evidence | Verdict |
| --- | --- | --- |
| People UI tests | 565 passed on `bce6776cbd` plus WIP, reported at tested WIP `007a39284c`: 297 lib + 77 rendered + 191 screen. | GREEN (executed, WIP scope only) |
| Payroll money reads (`native_r3_payroll_money_reads`) | 13 passing on permitted loopback. | GREEN (executed, loopback scope only) |

Limits of this evidence:

1. Legacy absence of actor read-only: legacy People carries no actor
   read-only surface to compare against, so actor-scoped read-only
   behavior is not evidenced here by legacy parity.
2. Live authenticated create/reread not proven: neither leg above proves
   a live authenticated create followed by reread against the native
   owner. That proof remains owed and is not claimed by this appendix.
3. Scope is WIP at `007a39284c` (base `bce6776cbd` plus WIP) and the
   permitted-loopback payroll reads only; no broader suite, browser, or
   release claim follows from these counts.

## Evidence refresh (2026-12-28, docs-only delta, no acceptance claim)

This append records only the scoped Dioxus workforce-routing slice of
`aaec9c18066c66bc2458687518186a476052c8e4` "Connect scoped Dioxus workforce
and field-service routes [skip ci]" (parent
`c834e8d6fb8731ee5a8f82f76aeadb787c7990e3`; 3 files, +1356/-27:
`apps/launcher/src/people.rs`, `apps/launcher/src/service.rs`,
`platform/ui/src/foundation.rs`) and the focused UI attempts behind it.
It changes no earlier verdict, count, or lane record above, ticks no
gate, and claims no end-to-end migration. This lane ran no build/test;
counts below are as recorded for that commit.

- Pushed support (STATIC): the People launcher mount gains the
  holding hire-handoff route (`entry_for_holding_hire_handoff`,
  `hire_handoff_query_ok`, `HireHandoffsView`/`HireHandoffView`) beside
  the existing clearance, move/review, standalone-bootstrap and
  HR-settings routes, each failing closed outside its scope.
- Executed focused slice (isolated target, preimage tree at the
  parent): `launcher-bin` 25 passed / 0 failed (8 essential People
  filters; the bare `every_screen...` filter also matched same-named
  tests in other bin modules). The `launcher-lib` form errored rc101
  `no library targets found` (bin-only package) and is not a pass.
  People selectors were not part of the one failing `erpx-ui` test in
  that attempt (see the Projects append).

Remaining work (all gates above stay exactly as unchecked/checked as
already written): live authenticated People create/reread against the
native owner is still not proven (appendix limit 2 stands); no
browser/Blitz/native drive, disposable-DB round trip, or standalone
click-through for the new hire-handoff route was run. Deferred to
stable architecture at late P08 (explicit deferred register): full
browser-workflow, platform-parity and candidate-binary rerun proof.
Recommendation unchanged: NO-GO for release, route retirement, or
certification on this evidence.
