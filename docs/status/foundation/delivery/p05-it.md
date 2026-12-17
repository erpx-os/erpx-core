# P05-IT scope

Scope definition for `P05-IT-01` on `codex/erpx-dioxus-foundation` (queue baseline `d1f9fee6ee`, checkout HEAD `032d25f17f` at discovery). The [queue](../queue.json) tracks `P05-IT-01` through `-05` as `planned`. This document defines scope only; it cites no Dioxus code, because none exists for Admin Technology yet. Every journey below traces to a legacy intent row with `owner=it` in [it.csv](../intents/it.csv) (55 rows) joined through the trace register [cases.csv](../trace/cases.csv) to a Next.js file read in this checkout.

GOAL.md delivery sequence, P05 row: run all registered product families in parallel where independent; for each family complete its five tasks in order from scope through standalone use, Shell integration, correctness and release review; trace real user journeys to legacy intent, test allowed and denied roles and verify data round trips; a scaffold or screenshot alone cannot close a product.

## 1. Family-to-owner mapping

The IT family is the holding-scoped Technology workspace inside the Admin app: `/holdings/[holdingSlug]/administration/technology/...` (Organization & Access explorer, Directory, Resources, Access settings). It is not the whole Admin app. The Admin app also hosts agents, brand, approvals, AI, business-readiness, notifications, pilot-features, stripe, usage and `erpx-management` (billing, executive, IAM, usage); none of those areas has an `it` intent row, and [it.csv](../intents/it.csv) contains no agent/brand/billing/stripe/approval intent at all. `-02` to `-05` cover the technology subtree only; the remaining Admin areas need their own family decision and must not be retired or claimed by accident through shared components (see §4).

| Layer | Path | Role |
| --- | --- | --- |
| App (host) | `apps/admin/` (`@erpx/app-admin`) | Next.js app shell. Every technology page re-exports `@erpx/product-admin-ui` (verified: no technology `page.tsx` under `apps/admin` lacks that specifier). 169 `page.tsx` files in total, 55 of them under `administration/technology/`; only 2 `route.ts` files: `account/continue/route.ts`, `admin/launch/route.ts`. Entry pages `page.tsx`, `login/page.tsx`, `product-entry/page.tsx` re-export `@erpx/platform-workplace`. No `Cargo.toml` exists under `apps/admin/`; there is no Dioxus Admin entry point. |
| Product assembly | `products/admin/ui/` (`@erpx/product-admin-ui`) | Canonical Admin pages. The 55 technology `page.tsx` files mirror the app tree exactly (relative sets equal, checked by script). 165 `page.tsx` files in total; the 4 app-only pages are root `page.tsx`, `login/page.tsx`, `product-entry/page.tsx` and `@record/[...path]/page.tsx`. Technology area homes (`technology/page.tsx`, `directory/page.tsx`, `resources/page.tsx`, `settings/page.tsx`) render `DestinationIndex` with `path="administration/technology/..."`; all other technology pages delegate to workplace presenters or render consoles inline. |
| Workplace presenters | `platform/workplace/src/routes/holdings/[holdingSlug]/administration/technology/` (`_context.ts`, `organization/_screen.tsx`, 6 `_entry.tsx`) plus legacy `.../_presenters/technology/screen.tsx` | `_context.ts` (`technologyContext`) requires the work context, loads `iamPresentationQueries`, computes `canReadDirectory`, and forbids directory/settings access without `iam.read`. `organization/_screen.tsx` loads the native organization read, lifecycle, directory automation, technology and GPO-rule data in parallel. The legacy single-page workspace in `_presenters/technology/screen.tsx` serves the same four views by `?view=` query and redirects legacy entity queries to the organization view. |
| Identity & access owner | `modules/identity-access/server/` (391 TS, 367 Rust) and `modules/identity-access/ui/` (62 TS/TSX), plus `modules/identity-access/iam-ui/` (`@erpx/identity-access-iam-ui`) | Owns the presentation queries (`public/presentation-context-queries.ts` → `adapters/presentation-context-queries.ts`: `iamOverview`, `technologyData`, `readManagement`, `peopleAccessSnapshot`), the Technology consoles (`ui/src/components/technology/`: organization-access, directory, provisioning, position and section workspaces), the section IAM consoles (`IamConsole` sections roles/matrix/groups/reviews/connections), `UserManagementWorkspace`, `PeopleAccessWorkspace`, `AccountInvitations`, and `technology-navigation.ts` section definitions. |
| Organization owner | `modules/organization/server/` (218 TS, 142 Rust) and `modules/organization/ui/` (22 TS/TSX) | Source of organization nodes, positions and levels, consumed only through the native read port `@erpx/organization-ui/lib/native-organization` behind `platform/workplace/src/lib/native-admin-organization.ts` (`readAdminOrganization`). The Admin projection validates that the native response still names the current Company and actor before use. |
| People-payroll owner (dependency) | `modules/people-payroll/server/` (511 TS, 516 Rust) and `modules/people-payroll/ui/` (138 TS/TSX) | Supplies `peopleLifecycleData` (packages, preparation tasks) and `peopleAccessData` through the identity presentation queries, and the `AccessPackages` / `PreparationTasks` consoles. HR placement writes stay with People per the HR/IT contract below; P05-IT consumes its reads and must not reimplement placement. |
| API surface in tree | `products/admin/ui/src/routes/api/v1/holdings/[holdingSlug]/technology/[[...path]]/` (empty) | The catch-all directory exists but contains no files (`git ls-files` returns nothing for it), and `platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/` has no `technology` handler. Page reads run server-side through presenters; browser consoles call `/api/v1${base}/iam`, `/api/v1${base}/people/access` and `/api/v1${base}/iam/people-access` (props read in the `_entry.tsx` files and `resources/accounts/page.tsx`). The `/technology` API prefix described in the contracts has no Next handler file in this tree; verify the live Rust/gateway mount before `-02` (see §5). |
| Platform-administration | `modules/platform-administration/server/` (36 TS, 107 Rust), `modules/platform-administration/ui/` (15 TS/TSX) | Not an owner of these pages. Despite the name, no technology page or presenter read for this scope imports `@erpx/platform-administration-server`; its importers are rollout/evidence consumers in other owners (see §4). Do not assign P05-IT screens or data to this module by name similarity. |
| Contracts | `docs/contracts/next/hr-it-technology.md`, `docs/contracts/next/identity-access.md`, `docs/contracts/next/route-table.md` (technology rows) | HR/IT boundary (People owns placement, Technology owns access/resource editors, Directory Preview → Apply with fresh MFA), IAM reviews/matrix/connections rules, and the `/api/v1/holdings/:slug/technology...` endpoint table. There is no `contracts/next/` directory in this checkout (`contracts/` holds only `modules/` and `plugins/`); the brief's `contracts/next/` reference resolves to `docs/contracts/next/`. Recorded as a correction, not guessed. |
| Cross-owner consumers | `modules/people-payroll/ui/`, `platform/workplace/.../erpx-management/iam/`, `.../_presenters/people/relationships-page.tsx` | Reuse the same technology components and presentation queries outside the Admin technology pages (see §4). P05-IT retirement must keep them working. |

No `modules/it/` and no `apps/it/` exist. The family identity is `legacy_app=admin`, `review_owner_proposed=it` in [cases.csv](../trace/cases.csv): all 55 `owner=it` intent rows resolve to `apps/admin` technology pages. The trace register proposes no Rust crate for any of the 55 rows (`rust_crates_proposed=unassigned_pending_review` throughout), so owner attribution above comes from presenter imports read for this scope, not from the trace proposal.

## 2. User-journey inventory

Counts from [it.csv](../intents/it.csv) `owner=it` rows (55): 27 list intents, 20 record intents, 8 explorer-section intents. All 55 use the single permission "Authenticated holding member with technology administration access"; allow means the authorized actor sees only the path holding's data, deny means anonymous, unauthorized and other-holding actors see none of it, and failure means a missing record/section or a load failure shows an error and changes nothing. The 55 pages split exactly as 27 lists (5 area indexes + 22 leaf lists) + 20 records (8 organization records + 12 IAM record sections) + 8 explorer sections, and each page carries exactly one intent (trace `source_path` join checked for all 55). Paths below are holding-scoped under `holdings/[holdingSlug]/administration/technology/` in both `apps/admin/src/app/...` (re-export) and `products/admin/ui/src/routes/...` (canonical); the presenter column names the workplace file the product page delegates to.

| # | Journey | Legacy intent source ([it.csv](../intents/it.csv)) | Current Next.js implementation |
| --- | --- | --- | --- |
| J01 | Shared Admin entry (not `it`-owned): sign-in, workspace entry, account continue, launch, work-role choice, app and holding shells | Trace rows `legacy_app=admin`, `review_owner_proposed=core-review`: `T-4bdde462e138` (`/login`), `T-65495081e52c` (`/`), `T-f42e491869a3` (`/product-entry`), `T-b031cf75bb32` (`/account/continue`), `T-c70304a8eaa7` (`/admin/launch`), `T-808d4fde743f` (`/admin/choose-work-role`), `T-d9bec43bd656` (app layout), `T-ffaa38afbad2` (holding layout) | `apps/admin/src/app/login/page.tsx`, `page.tsx`, `product-entry/page.tsx` → `@erpx/platform-workplace`; `account/continue/route.ts`; `admin/launch/route.ts` → `@erpx/product-admin-ui/routes/admin/launch/route`; `admin/choose-work-role/page.tsx`; `layout.tsx` and `holdings/[holdingSlug]/layout.tsx` → `@erpx/platform-workplace/routes/...` |
| J02 | Technology area indexes: technology areas, directory areas, organization units, technology resources, technology settings areas | `T-2e2afea3c4d6`, `T-796c34b17466`, `T-98418b30adec`, `T-9ba50b058b13`, `T-726615a6d9c9` | `technology/page.tsx`, `directory/page.tsx`, `resources/page.tsx`, `settings/page.tsx` → `DestinationIndex` (`path="administration/technology/..."`); `organization/page.tsx` → `organization/_screen.tsx` |
| J03 | Organization & Access explorer lists: companies, branches, departments, teams, organization levels, people, positions, unassigned people | `T-2b988b3191ea`, `T-8fd84988d2c2`, `T-51218a51937e`, `T-73b6a8088b25`, `T-632d166eccfc`, `T-9366716f9a36`, `T-e560e0f23026`, `T-791dadb443cb` | `organization/<kind>/page.tsx` (8 kinds) → `organization/_screen.tsx` (`StandardOrganizationAccessWorkspace` over `readAdminOrganization` + lifecycle/automation/technology/GPO data) |
| J04 | Organization records: one company, branch, department, team, organization level, person, position, unassigned person by id | `T-b5365a066ccf`, `T-d43c28913afe`, `T-96289c1ecbbd`, `T-9bb9ba655f0d`, `T-34b53a01dfad`, `T-d9ffe3833a4b`, `T-85201261c8ec`, `T-675a3723e43a` | `organization/<kind>/[id]/page.tsx` (8 kinds) → `organization/_screen.tsx` with the record preselected (sample read: company defaults `explorerSection=policies`, any other value `notFound()`, `directory` section requires `iam.read`) |
| J05 | Organization explorer sections: one explorer section (`policies` / `directory` / `delivery`) by id for each of the 8 kinds above | `T-6f283eb90437`, `T-0bc1b80bcac6`, `T-a6553283e263`, `T-0a4e16733ebf`, `T-e6311800a7b7`, `T-3831e27295ad`, `T-6c3aafd2cbfa`, `T-d30bcd641654` | `organization/<kind>/[id]/[explorerSection]/page.tsx` (8 kinds) → `organization/_screen.tsx`; sections outside `policies|directory|delivery` return `notFound()`, `directory` requires `iam.read`, `delivery` maps to section `operations` (sample read: person) |
| J06 | Directory lists: connections, field mappings, objects & OUs, work & verification | `T-cb8b2fba7827`, `T-1bce5610a579`, `T-94743c714881`, `T-2b8b22cf6393` | `directory/connections/page.tsx` → `directory/connections/_entry.tsx` (`IamConsole` section `connections`, api `/api/v1${base}/iam`); `directory/objects|mappings|work/page.tsx` → inline `StandardDirectoryWorkspace` (`directoryAutomationData`, plus `readManagement` for mappings) |
| J07 | Resources lists: accounts, groups, packages, policies, tasks | `T-33f82a78081e`, `T-7973b96e36d1`, `T-3057ce045674`, `T-4f4460abc492`, `T-8da62408b823` | `resources/accounts/page.tsx` → `PeopleAccessWorkspace` (api `/api/v1${base}/iam/people-access`) + `AccountInvitations` when `iam.roles.manage`; `resources/groups/_entry.tsx` and `resources/policies/page.tsx` → `UserManagementWorkspace` (api `/api/v1${base}/people/access`); `resources/packages/page.tsx` → `AccessPackages`; `resources/tasks/page.tsx` → `PreparationTasks` (both people-payroll lifecycle data) |
| J08 | Access settings lists: custom attributes, roles & permissions, access matrix, group mappings, reviews & audit | `T-4bc7688b8496`, `T-0da5c53f173b`, `T-62d0bfd6f913`, `T-118e098006ad`, `T-e5a029d4c014` | `settings/attributes/page.tsx` → `UserManagementWorkspace` view `attributes`; `settings/roles|matrix|groups|reviews/_entry.tsx` → `IamConsole` sections `roles|matrix|groups|reviews` (api `/api/v1${base}/iam`); reviews adds `AccountInvitations` when `iam.roles.manage` |
| J09 | IAM record sections: one IAM group / assignment record section (`overview` only) under directory connections, resource groups, settings groups, access matrix, access reviews and settings roles | `T-e21d1a3e2ec2`, `T-ea13426aa4a2`, `T-420dbb7b335c`, `T-f92db5768d2b`, `T-0b25e8dd46f3`, `T-ed50f9689618`, `T-4d25f7210aed`, `T-18d4363c9d7f`, `T-af786dfb3855`, `T-82cd37b6e5a7`, `T-34fb96244b7d`, `T-af9bebafe821` | `<area>/records/iam_group/[id]/[recordSection]/page.tsx` and `.../iam_assignment/[id]/[recordSection]/page.tsx` (12 pages, no `[id]`-only variant) → parent `_entry.tsx` with `detailKind`/`detailId` query params; any `recordSection` other than `overview` returns `notFound()` (samples read: settings roles group, directory connections assignment) |

No journey above is invented: J02–J09 cite an `it` intent `case_id` and a page present in both the app and product trees; J01 cites trace rows for the shared Admin shell and is explicitly not `it`-owned. There are no `@record` technology pages in either tree (0 found); IAM record opening is the J09 main-slot `[recordSection]` page plus the `@record/[...path]` catch-all, not a parallel drawer route.

### Gaps and conflicts in intent sources

- **Mixed-owner intent file.** [it.csv](../intents/it.csv) holds 122 rows: `it` 55, `support` 35, `customer` 26, `crm` 6. No other intent file contains `support`, `customer` or `crm` owners, so this file is also the legacy intent source for the P05-SUPPORT, P05-CUSTOMER and P05-CRM queue families. P05-IT claims only the 55 `it` rows; the other 67 rows are out of scope here and must not be closed, renamed or duplicated by `-02` to `-05`.
- **No `it` entry or shell intents.** All 55 `it` rows are holding-scoped technology pages. Sign-in, product entry, launch and role choice for the Admin app trace to `core-review` rows (J01). `-02` reuses the shared shell behavior; it does not own or retire it under P05-IT.
- **No write/command intents.** Every `it` intent is a GET list, record or section load. Mutations visible in code and contracts — Directory Preview → Apply under `iam.directory.apply` with fresh MFA, provisioning preview/apply/retry, GPO rule preview/publish, IAM role/assignment writes, package application, account invitations — have no intent rows. `-02` must scope each write from its component, presenter query and contract section before claiming it; J02–J09 assert reads only. HR placement writes belong to People (`/people/lifecycle...`) and are excluded.
- **Permission is uniform in the CSV but finer in code.** All 55 rows carry the one technology-administration permission, yet `_context.ts` and `_presenters/technology/screen.tsx` additionally require `iam.read` for directory/settings, a Company-level context (no `branchId`/`departmentId`) for directory reads, `iam.directory.apply` for apply capability, and `iam.roles.manage` for invitations. `-04` must test that derived matrix; the CSV permission alone under-tests denials.
- **Two URL generations coexist.** Nested `/administration/technology/...` pages are canonical in the trace register, while `technologyHref` still builds `${base}/technology?view=&section=` URLs and the legacy presenter redirects `view=attributes` and entity queries. `-02` must preserve both forms (canonical route plus redirect) or prove the legacy form unused; do not silently drop either.
- **Technology API mount unverified.** The contract endpoint table (`/api/v1/holdings/:slug/technology`, `/technology/organization`, `/technology/gpo-rules`) has no Next handler file in this tree (empty catch-all directory; no workplace `technology` API folder). Whether the gateway/Rust composition mounts these paths live is unknown from the tree alone and gates `-02` client wiring.

## 3. Release review submission (P05-IT-05)

Appended for `P05-IT-05` ("Submit for release review") on `codex/erpx-dioxus-foundation` (checkout HEAD `4832027a36` at submission; the `it` crate was swept at `4c7f8928b1`). This document previously held scope only (§1–§2) and had no §3/§4 implementation or retirement sections, so this submission is appended as §3 without renumbering anything. Submission for review is not certification and not release authorization: anything marked unproven below must be treated as unproven by the reviewer.

The pattern slice is read-only. `ItPort` (`products/it/ui/src/port.rs`) exposes exactly four methods — `list_entries`, `get_entry`, `list_assignments`, `get_assignment` — implemented by `HttpItPort` over `GET` only: `GET /api/v1/holdings/{slug}/people/access/entries` (optional `?cursor=`), `GET /api/v1/holdings/{slug}/people/access/objects/{id}`, and `GET /api/v1/holdings/{slug}/iam/assignments`. There is no `GET /iam/assignments/{id}` route (the identity-access router registers the list read and the revoke POST only), so `get_assignment` derives the picked row from the list response. Screens (`products/it/ui/src/screens.rs`) are `ItHome`, `EntryList`, `EntryRecord`, `AssignmentList`, `AssignmentRecord`. Evidence is in `products/it/ui/tests/screen_tests.rs` (recording `Rec` transport and an in-memory `Mock` port, 24 tests); screens have no rendered-DOM tests, only pure-helper tests. No test touches PostgreSQL, a live gateway, or a browser.

### 3.1 Journey-to-evidence table (§2 journeys J01–J09)

Verdicts: **Covered (slice)** means the port method and screen exist and the cited tests prove found, not-found, malformed, denied and transport behavior at the port/helper level. **Partial** means a named sub-surface exists but the journey as inventoried is mostly absent. **Absent remainder** means no port kind, screen or write exists in this crate. No §2 journey is fully covered: the slice proves two read surfaces (access entries, assignments), and every journey below is Partial or Absent against its inventoried form.

| Journey | Verdict | Port method / screen | Evidence (test names) or remainder |
| --- | --- | --- | --- |
| J01 shared Admin entry (not `it`-owned) | Absent remainder | none; denial text only | No sign-in, launch, work-role or shell screen in this crate. |
| J02 technology area indexes | Partial | `ItHome` count tiles over `list_entries(None)` + `list_assignments()` | No `DestinationIndex`, no area navigation, no organization-unit/resources/settings index screens. |
| J03 organization explorer lists (8 kinds) | Partial | `list_entries` / `EntryList` over mixed person/group/identity-shaped entry rows | Fixtures exercise person and directory-group rows only (`mock_entry_list_then_record_selection`, `http_list_entries_parse_page`). Companies, branches, departments, teams, organization levels, positions and unassigned-people kinds, and the organization workspace itself, are absent. |
| J04 organization records (8 kinds) | Partial (person only) | `get_entry` / `EntryRecord` over `/people/access/objects/{id}` | Person-shaped detail proven (`http_get_entry_parse_detail`); the other seven record kinds are absent. |
| J05 explorer sections (`policies`/`directory`/`delivery`) | Absent remainder | none | No section surface; the entry detail is not an explorer section, and no section gate (`directory` requires `iam.read`) exists client-side. |
| J06 directory lists (connections, mappings, objects & OUs, work & verification) | Partial | entry rows carrying `connection_id`/`external_id`, `linked` identities in the detail | Group/identity-shaped rows proven (`http_get_entry_parse_detail`, mock group row); connections, field-mappings and work lists absent. |
| J07 resources lists (accounts, groups, packages, policies, tasks) | Partial | entries read (accounts-adjacent) | Groups/policies (user-management), packages and tasks have no port method or screen. |
| J08 access settings lists (attributes, roles & permissions, access matrix, group mappings, reviews & audit) | Partial | `list_assignments` / `AssignmentList` (role-bearing rows) | Attributes, roles/matrix/groups/reviews consoles absent; no `iam.roles.manage` invitation surface. |
| J09 IAM record sections (group/assignment `overview` under six areas) | Partial (assignment overview only) | `get_assignment` derived from the assignments list; `AssignmentRecord` | Derivation proven (`http_get_assignment_derives_picked_row_from_list`); `iam_group` records, the six area mounts and section variants absent. |

Found, not-found, malformed, denied and transport proof for the two covered reads, all against the recording transport or the mock:

- Found: `http_list_entries_parse_page`, `http_list_entries_request_shape` (cursor escaping, context headers replacing stale caller values, branch sent and department omitted when absent), `http_get_entry_parse_detail`, `http_list_assignments_parse_workspace`, `http_get_assignment_derives_picked_row_from_list`, `mock_entry_list_then_record_selection`, `mock_assignment_list_then_record_selection`.
- Absent means `Ok(None)`: detail 404 for entries (`http_not_found_detail_is_none`), a 200 list without the assignment id (`http_get_assignment_missing_id_is_none`), and — flagged in §3.4 — a list 404 on the derived assignment read (`http_get_assignment_list_not_found_is_none`). A list 404 on `list_assignments` itself stays an error (`http_not_found_detail_is_none`).
- Malformed payloads fail `Unavailable`, never partial data: `http_list_entries_missing_items_is_unavailable`, `http_list_assignments_missing_assignments_is_unavailable`, `http_get_assignment_missing_assignments_is_unavailable`, `http_get_entry_malformed_entry_is_unavailable`, `http_get_entry_missing_detail_lists_is_unavailable`.
- Denied: `http_unauthorized_maps_to_error` (401 and 403 → `Unauthorized` on entries and entry detail), `http_assignment_reads_denied_are_unauthorized` (403 on the assignments list and on the derived read).
- Transport/server failure: `http_unavailable_on_transport_and_server_errors`, `http_get_entry_transport_failure_is_unavailable`, `http_get_assignment_transport_failure_is_unavailable`, `mock_failure_surfaces_error`. Local validation sends nothing: `http_validation_errors_stay_local` (empty slug/id → `Invalid`, zero recorded calls). Helpers: `empty_pages_have_no_rows`, `error_lines_and_retry_flags`.

### 3.2 Allowed and denied roles

Server gates (code-read, not exercised live in this run): the people-access reads (`entries`, `objects/{id}`) pass `actor()` header validation and then require `iam.read` in `with_data` (`modules/people-payroll/.../native_r3_people_access/http.rs`; denied → 403). The assignments workspace read requires `iam.read` through `AssignmentActor::require_read` (`modules/identity-access/.../domain/assignment.rs`, `platform.iam.read` on the platform twin), invoked on the read path (`application/assignment.rs`). Client mapping is proven by recording-transport tests only: 401/403 → `ItError::Unauthorized`, which screens render as the sign-in-required block with retry.

Grant gap: the legacy module-compatibility table maps the `identity_access` section to actors holding `iam.read` only, and no ordinary business role is seeded that section/permission today — so the Technology destination is unreachable for ordinary roles until the server grants it. That is a server grant gap, not a slice defect, but it means allowed-role evidence exists only as synthetic 200 payloads; no live allowed role, wrong-holding denial, or finer §2 role split (directory `iam.read`, `iam.directory.apply`, `iam.roles.manage`) is proven here. Unproven: every live authorization decision.

### 3.3 Data round trips

Proven: recording-transport round trips only. `HttpItPort` builds the exact GET shapes above with slug escaping, cursor escaping, context-header replacement (`x-erpx-context-company/assignment/revision/assignment-version`, workspace branch/department) and `accept: application/json`, and the tests assert the recorded URL, headers and parsed page/detail values against canned `{data}` envelopes matching the server reply shapes. The recording transport's `post` fails by construction ("post is not used by reads"): the slice contains no write of any kind, so no mutation round trip exists to prove.

Still owed and unproven: a live round trip against the running server and PostgreSQL (entries list → object detail, assignments list → derived detail, denied role sees the refusal, other-holding actor sees no data). One concrete blocker is already visible in code: people-access `actor()` requires gateway-injected `x-erpx-context-user`, `x-erpx-context-permissions` and scope headers, which the browser port cannot send (it is not the identity authority) — gateway stamping for these `/people/access/*` subpaths (and for `/iam/assignments`) is unverified in this submission, and without stamping `actor()` fails validation before the `iam.read` gate is reached. Screens also fetch the first page only (`list_entries(None)`); `next_cursor` is shown as a caption and never followed, so entries past page one are unreachable in the UI.

### 3.4 Server gaps and template residuals

- **No assignment detail route.** There is no `GET /iam/assignments/{id}`; `get_assignment` fetches the whole assignments list and picks the row client-side, so detail cost and failure mode are the list's. Its list-404 → `None` behavior is precedent-inherited through `get_opt` and is flagged: an unmounted route or unknown tenant reads as "assignment not found" rather than as an error (contrast `list_assignments`, whose 404 stays `NotFound`). Reviewers should not read `http_get_assignment_list_not_found_is_none` as server not-found semantics.
- **Id-less rows are dropped silently.** `entry_of`/`assignment_of` return `None` without a string `id`, and the list parsers `filter_map` over them, so a malformed row shrinks the page (and can disagree with `total`) instead of failing it; no test covers an id-less row.
- **Label/role fallbacks.** An entry with an empty `label` displays its id, and an assignment with an empty `role` displays its id (`entry_of`, `assignment_of`); the fallback is presentation, not server data.
- **Detail-only fields without a trait home.** `EntryDetail` carries only `entry` + `assignments` + `linked`; `Entry` drops server fields such as `nodes`, and `Assignment` keeps 7 of the 26 workspace row fields (company/branch/scope-node, validity window, revocation, person/connection and identity-status fields are dropped), so screens cannot show them and future kinds inherit the loss unless the trait grows.
- **§2 gaps stand.** The slice is read-only: directory Preview → Apply, provisioning, GPO rules, IAM writes, package application and invitations (no intent rows, §2) remain entirely absent, as do J05 sections and every write path. The `/technology` API mount question from §2 is unaffected by this slice, which reads the people-access and iam surfaces instead; live-host verification of those mounts through the gateway is unproven here.

### 3.5 Test evidence (verbatim)

Command (Foundation container `erpx-foundation-erpx-3595247530-arm64-workspace-1`, `DOCKER_CONTEXT=colima-erpx-foundation`, `ERPX_FOUNDATION_KEY=erpx-3595247530-arm64`):

```text
cargo test --locked -p erpx-it-product-ui
```

Result:

```text
    Finished `test` profile [unoptimized] target(s) in 33.27s
     Running unittests src/lib.rs (target/debug/deps/erpx_it_product_ui-aa65abff3a52c688)

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

     Running tests/screen_tests.rs (target/debug/deps/screen_tests-bc9e1ae69d4aa616)

running 24 tests
test empty_pages_have_no_rows ... ok
test error_lines_and_retry_flags ... ok
test http_assignment_reads_denied_are_unauthorized ... ok
test http_get_assignment_derives_picked_row_from_list ... ok
test http_get_assignment_list_not_found_is_none ... ok
test http_get_assignment_missing_assignments_is_unavailable ... ok
test http_get_assignment_transport_failure_is_unavailable ... ok
test http_get_assignment_missing_id_is_none ... ok
test http_get_entry_malformed_entry_is_unavailable ... ok
test http_get_entry_missing_detail_lists_is_unavailable ... ok
test http_get_entry_parse_detail ... ok
test http_get_entry_transport_failure_is_unavailable ... ok
test http_list_assignments_missing_assignments_is_unavailable ... ok
test http_list_assignments_parse_workspace ... ok
test http_list_entries_missing_items_is_unavailable ... ok
test http_list_entries_parse_page ... ok
test http_list_entries_request_shape ... ok
test http_not_found_detail_is_none ... ok
test http_unauthorized_maps_to_error ... ok
test http_validation_errors_stay_local ... ok
test mock_assignment_list_then_record_selection ... ok
test http_unavailable_on_transport_and_server_errors ... ok
test mock_entry_list_then_record_selection ... ok
test mock_failure_surfaces_error ... ok

test result: ok. 24 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

   Doc-tests erpx_it_product_ui

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```

Code issues found, not fixed (docs-only task): HTTP 403 maps to the same "session has expired / sign in again" copy as 401 (`ItError::Unauthorized`, `error_line`), so a user denied for lack of `iam.read` is told to sign in rather than that access is refused; the browser port cannot supply the `x-erpx-context-user`/permissions/scope headers people-access `actor()` requires (§3.3); screens never follow `next_cursor`; and id-less list rows are dropped without a failure (§3.4).

### 3.6 Recommendation

**Go for release review of the pattern slice; no-go for IT family release or certification.** The entries and assignments read pattern is proven at the port layer (found, absent, malformed, denied, transport and local-validation states) and is a sound template for the remaining kinds. Blockers before family release: build the J03 organization kinds/workspace, J05 sections, J06 directory lists, J07 resources and J08 settings surfaces, and J09 group records with their section mounts; follow `next_cursor` beyond page one; fix the 403 sign-in copy and decide the derived-assignment 404 semantics (server detail route preferred); seed or otherwise resolve the `identity_access` grant gap so ordinary roles can reach the destination; verify gateway header stamping for `/people/access/*` and `/iam/assignments`; and execute the live server/PostgreSQL round trip (allowed and denied roles, other-holding denial) that this submission leaves unproven. No write-path claim is made anywhere in this section.



## 2026-12-17 lead acceptance update

REV-IT-04 fixed the styling and readiness gaps (committed 8a1fc47acdb6) and REV-IT-05 independently passed every acceptance criterion: 66 unit + 24 integration passed, 0 failed (container, CARGO_BUILD_JOBS=2). P05-IT-04 (Verify correctness) is done for the implemented slice. P05-IT-05 stays in review pending the live round trip.
