# P05-EXIT-NEXT-MAP follow-up: proposed owners for the 253 unassigned cases

Task `P05-EXIT-NEXT-MAP` (owner assignment follow-up). This document proposes an owning module or family for every unassigned case group in [p05-exit-next.md](p05-exit-next.md). It changes no register, queue state or code, and it assigns nothing by itself: every row below is a proposal for the lead to accept or reject.

Checkout HEAD for every count below is `8665a490d58383cb0fd32e37e0ae4b3b5bce3080` (`git rev-parse HEAD`, confirmed before counting). The [exit map](p05-exit-next.md) was counted at `c0a5b0f86d3515ed43a9ae2eaa616629d5074242`; §5 re-checks that its headline counts still hold at this HEAD.

Sources used, and only these: [cases.csv](../trace/cases.csv), the seven files in [intents/](../intents/), [mounts/](../mounts/) (`README.md` plus `inventory.json`, baseline `d1f9fee6ee1be2b888a6421271c0c0aa555f23da`), [owners.csv](../inventory/owners.csv), and the 18 family scope documents [p05-apps.md](p05-apps.md) through [p05-support.md](p05-support.md) in this directory. No route equivalence is inferred from a similar name alone: a proposal names the exact register columns and values that support it, and §3 records where registers disagree.

Confidence labels, applied uniformly:

- **direct** — an exact register match names the owner: the same `source_path` already appears in [cases.csv](../trace/cases.csv) under the proposed owner with a single-crate `rust_crates_proposed`, and [owners.csv](../inventory/owners.csv) has that `owner_folder` row.
- **proposed** — [owners.csv](../inventory/owners.csv), a family document and [mounts/inventory.json](../mounts/inventory.json) agree on the candidate owner(s), but `review_owner_proposed` itself has no `owner_folder` row, so the crate in [cases.csv](../trace/cases.csv) `rust_crates_proposed` still has to be written by the lead.
- **needs-review** — registers disagree, or no register names a business owner for the group. The candidate(s) are listed, but a human must decide before any `-02` work claims the cases.

Headline result: 253 cases have `rust_crates_proposed=unassigned_pending_review` in [cases.csv](../trace/cases.csv). They fall into 10 `legacy_app` / `review_owner_proposed` groups (§2). Confidence splits as **direct 4, proposed 71, needs-review 178** (§5). All 253 still carry `verification_status=not_verified` and `signoff_status=pending_owner_review` in [cases.csv](../trace/cases.csv), so no proposal here is proof of a replacement.

## 1. Register facts that bound every proposal

- [cases.csv](../trace/cases.csv) has 1681 rows. Filtering `rust_crates_proposed=unassigned_pending_review` gives 253 rows in 7 `review_owner_proposed` values (§5, command C1).
- [owners.csv](../inventory/owners.csv) has 39 rows keyed by `owner_folder`, each with `rust_crate`, `server_manifest` and `legacy_products_by_normalized_id`. None of `core-review`, `it`, `customer`, `account`, `platform-composition_pending_review`, `platform-runtime_pending_review` or `lane_projects` appears as an `owner_folder` (command C2). Every proposal below therefore has to pick a different folder than the review lane name, or record that no folder fits.
- Intent coverage is uneven. [intents/account.csv](../intents/account.csv) (`owner` column) holds all 119 `core-review` rows and all 17 `account` rows; [intents/it.csv](../intents/it.csv) holds all 55 `it` rows and all 26 `customer` rows. The 24 `platform-composition_pending_review`, 8 `platform-runtime_pending_review` and 4 `lane_projects` rows appear in no intent file (command C3).
- [mounts/inventory.json](../mounts/inventory.json) `counts` is `routes` 1897 and `jobs` 72 at baseline `d1f9fee6ee1be2b888a6421271c0c0aa555f23da`. Its `owner` field is the module name under `modules/<owner>/` or `platform/<segment>` taken from file location ([mounts/README.md](../mounts/README.md)), so a mount `owner` proves where Rust code sits, not which legacy case it replaces. Mount counts below are therefore supporting evidence only, never a join.
- Dispositions of the 253 rows in [cases.csv](../trace/cases.csv) `candidate_disposition`: `route_pending_owner_review` 217, `candidate_needs_owner_review` 32, `duplicate_of_route_file_likely_false_positive` 4. The 32 are the two platform groups (§3.8, §3.9); the 4 duplicates are §3.10.

## 2. Summary: one proposal per `legacy_app` / `review_owner_proposed` group

Query for every row: [cases.csv](../trace/cases.csv) `rust_crates_proposed=unassigned_pending_review` grouped by `legacy_app` and `review_owner_proposed` (command C1). Rows sum to 253.

| `legacy_app` | `review_owner_proposed` | Cases | Proposed owning module / family | Confidence |
| --- | --- | ---: | --- | --- |
| `admin` | `core-review` | 119 | No single owner; split candidates in §3.1 | needs-review |
| `admin` | `it` | 55 | `identity-access` + `organization` (family P05-IT) split in §3.2 | proposed |
| `account` | `account` | 17 | `identity-access` candidate, `work-projection` conflict (§3.3) | needs-review |
| `portal` | `customer` | 8 | `customer-360` + `customer-authority` (family P05-CUSTOMER) (§3.4) | proposed |
| `booking` | `customer` | 7 | Surface P05-CUSTOMER, backend `pms` candidate (§3.5) | needs-review |
| `legal-portal` | `customer` | 7 | Surface P05-CUSTOMER, backend `legal` + `customer-authority` (§3.6) | needs-review |
| `forms` | `customer` | 4 | Surface P05-CUSTOMER, backend `marketing` candidate (§3.7) | needs-review |
| *(empty)* | `platform-composition_pending_review` | 24 | Host `platform/composition`; business owner per file (§3.8) | needs-review |
| *(empty)* | `platform-runtime_pending_review` | 8 | Host `platform/runtime` (§3.9) | proposed |
| `projects` | `lane_projects` | 4 | `projects` (`erpx-projects-server`) (§3.10) | direct |

Groups `portal`, `booking`, `legal-portal` and `forms` share `review_owner_proposed=customer` (26 cases in total) but are kept separate rows because `legacy_app` differs and §3.4–§3.7 reach different backend candidates. The two platform groups have empty `legacy_app` on all 32 rows (§3.8, §3.9).

## 3. Evidence per group

### 3.1 `legacy_app=admin`, `review_owner_proposed=core-review` — 119 cases, needs-review

Register values: [cases.csv](../trace/cases.csv) `legacy_app=admin` and `review_owner_proposed=core-review` on 119 route rows (`source_kind=route`; `page.tsx` 114, `layout.tsx` 3, `route.ts` 2), all with `rust_crates_proposed=unassigned_pending_review`. [intents/account.csv](../intents/account.csv) `owner=core-review` covers exactly these 119 `case_id` values (command C3). No [owners.csv](../inventory/owners.csv) `owner_folder=core-review` row exists, and no family document names a `core-review` family: [p05-it.md](p05-it.md) §2 journey J01 states the Admin entry rows (`legacy_app=admin`, `review_owner_proposed=core-review`) are "not `it`-owned", and [p05-apps.md](p05-apps.md) §1.2 treats entry, workspace choice and role choice as APPS/launcher surfaces over `identity-access` and `work-projection` reads.

The 119 rows are not one business area. Counting [cases.csv](../trace/cases.csv) `canonical_url_path` segments (command C4) gives: `erpx-management/billing` 31, `erpx-management/iam` 25, `administration/agents` 21, `administration/brand` 12, `administration/approvals` 4, `erpx-management/usage` 3, `administration/usage` 1, `erpx-management/executive` 1, `erpx-management/records` 1, `administration/other` (`ai`, `business-readiness`, `notifications`, `pilot-features`, `stripe`) 5, and `entry/shell/other` 15 (the two `erpx-management` roots, the `administration` root, three `provider...` paths, and `/`, `/login`, `/product-entry`, `/account/continue`, `/admin/launch`, `/admin/choose-work-role`, holding root and `[...path]`). Sum: 31 + 25 + 21 + 12 + 4 + 3 + 1 + 1 + 1 + 5 + 15 = 119.

Candidate owners the registers offer, per segment — each a candidate, none an assignment:

| Segment (cases) | Candidate in [owners.csv](../inventory/owners.csv) | Mount evidence in [mounts/inventory.json](../mounts/inventory.json) |
| --- | --- | --- |
| `erpx-management/billing` (31) | `billing` → `erpx-billing-server` | `owner=billing`, 43 routes, paths under `/api/v1/holdings/{holding_slug}/billing/...` |
| `erpx-management/iam` (25) | `identity-access` → `erpx-identity-access-server` | `owner=identity-access`, 180 routes; [p05-it.md](p05-it.md) §4 also names `platform/workplace/.../erpx-management/iam/` as a cross-owner consumer of the technology components |
| `administration/agents` (21) | `agent` → `erpx-agent-server`, or `platform-administration` → `erpx-platform-administration-server` | `owner=agent`, 18 routes (`/assistant`, `/agents` paths); `owner=platform-administration`, 28 routes, paths under `/api/v1/holdings/{holding_slug}/agents/evidence` — the two registers point at different folders for the same segment |
| `administration/brand` (12) | `brand` → `erpx-brand-server` | `owner=brand`, 10 routes, paths under `/api/v1/holdings/{holding_slug}/brand` |
| `administration/approvals` (4) | `workflow` → `erpx-workflow-server` | `owner=workflow`, 15 routes, paths under `/api/v1/holdings/{holding_slug}/workflow/approvals` |
| `erpx-management/usage` (3) + `administration/usage` (1) | `commercial` → `erpx-commercial-server` (candidate only for the `provider...` paths below) | `owner=commercial`, 25 routes, paths under `/commercial/companies/{company_id}/packages` |
| `executive` (1) + `records` (1) + `administration/other` (5) | No single candidate; `records` mounts exist under `owner=records` (21 routes) | `owner=records`, 21 routes, paths under `/records/native-command` |
| Entry/shell/other (15, including `provider...` 3 and roots 3) | `work-projection` → `erpx-work-projection-server` (account/role reads), or `identity-access`; `commercial` candidate for the 3 `provider...` paths | `owner=work-projection`, 35 routes including `/api/v1/account/switcher-context`; [p05-apps.md](p05-apps.md) §1.2 names `work-projection` for `account/continue` and `launch` reads |

Conflicts: (a) no single `owner_folder` covers even the largest segment set, so one proposal for all 119 would misassign at least the billing, iam, agents and brand segments to each other's folders; (b) the `agents` segment has two mount candidates (`agent`, `platform-administration`) and no intent column separates them — [intents/account.csv](../intents/account.csv) `permission` is the uniform text "signed-in administrator of the target holding" sampled on these rows; (c) [p05-it.md](p05-it.md) excludes `platform-administration` as an owner of the technology pages for the neighbouring `it` group (§3.2), which cuts against the `platform-administration` mount candidate here. A human must split this lane before any case in it can be claimed.

### 3.2 `legacy_app=admin`, `review_owner_proposed=it` — 55 cases, proposed P05-IT split

Register values: [cases.csv](../trace/cases.csv) `legacy_app=admin`, `review_owner_proposed=it`, 55 route rows, all `page.tsx`, all with `canonical_url_path` under `/holdings/[holdingSlug]/administration/technology/...`. [intents/it.csv](../intents/it.csv) `owner=it` covers all 55 `case_id` values (command C3). [owners.csv](../inventory/owners.csv) has no `it` row. [p05-it.md](p05-it.md) §1 states there is no `modules/it/` and no `apps/it/`, and its §1 table names two owners: "Identity & access owner" `modules/identity-access/server/` (`erpx-identity-access-server` in [owners.csv](../inventory/owners.csv)) and "Organization owner" `modules/organization/server/` (`erpx-organization-server`). The same table states `modules/platform-administration/` is "Not an owner of these pages" — recorded here because it conflicts with the §3.1 `agents` mount candidate.

Proposed split, counting [cases.csv](../trace/cases.csv) `canonical_url_path` segment after `technology/` (command C4): `organization` 25 cases → `organization`; `settings` 14 + `resources` 8 + `directory` 7 + technology root 1 = 30 cases → `identity-access`. Mount support: [mounts/inventory.json](../mounts/inventory.json) `owner=identity-access` has 180 routes and `owner=organization` has 28 routes plus 1 job. Confidence is **proposed**, not direct, because `review_owner_proposed=it` matches no `owner_folder`, and the technology-root case (`/holdings/[holdingSlug]/administration/technology`) sits in neither segment.

### 3.3 `legacy_app=account`, `review_owner_proposed=account` — 17 cases, needs-review

Register values: [cases.csv](../trace/cases.csv) `legacy_app=account`, `review_owner_proposed=account`, 17 route rows (`page.tsx` 13, `route.ts` 3, `layout.tsx` 1), paths `/signup`, `/login`, `/activate`, `/join`, `/my-access`, `/my-profile`, `/security`, `/forgot-password`, `/reset-password`, `/verify-email`, `/`, `/product-entry`, `/account/launch`, `/account/device-return`, `/legal-portal/continue`, `/legal-portal/enroll` and the layout. [intents/account.csv](../intents/account.csv) `owner=account` covers all 17 (command C3); its `intent` texts describe central account sign-up, sign-in, password and profile journeys ("creating the account is a separate command", "signing in is a separate command").

Conflicts: [owners.csv](../inventory/owners.csv) has no `account` folder; no family document owns this group ([p05-exit-next.md](p05-exit-next.md) §2.3 records the same: no queue family, no dedicated P05 document, and not to be folded into the `apps` lane whose intents share `account.csv`). [mounts/inventory.json](../mounts/inventory.json) offers three candidate hosts with `account` paths: `owner=identity-access` (180 routes, including `/api/auth/sign-up/email` and `/api/auth/request-password-reset`), `owner=work-projection` (35 routes, including `/api/v1/account/switcher-context` and `/api/v1/account/role-selection`), and `owner=platform/composition` (236 routes, including `/api/v1/account/time-preference`). [p05-apps.md](p05-apps.md) §1.2 names `identity-access` as the session/SSO authority APPS calls, and `work-projection` as the supplier of `account-switcher` reads. `identity-access` is the strongest candidate, but the registers do not separate central-account pages from launcher account-switching, so this stays needs-review.

### 3.4 `legacy_app=portal`, `review_owner_proposed=customer` — 8 cases, proposed P05-CUSTOMER core

Register values: [cases.csv](../trace/cases.csv) `legacy_app=portal`, `review_owner_proposed=customer`, 8 route rows (`page.tsx` 6, `layout.tsx` 1, `route.ts` 1 at `/public/launch`), paths under `/customer-portal/...`, `/login` and `/product-entry`. [intents/it.csv](../intents/it.csv) `owner=customer` covers all 8 (command C3); its `permission` values for the holding-scoped rows read "Signed-in customer bound to the path holding".

[p05-customer.md](p05-customer.md) §1.1–§1.2 names the CUSTOMER core owners as `modules/customer-360/server/` (`erpx-customer-360-server`) and `modules/customer-authority/server/` (`erpx-customer-authority-server`), and its §4 records that both crates already own portal projection, quick-access, attachments, enrollment and support reads. [owners.csv](../inventory/owners.csv) has both folders, each with `legacy_products_by_normalized_id=sales` — which conflicts with `legacy_app=portal` here and is why this is **proposed**, not direct. Mount support: `owner=customer-360`, 19 routes (paths under `/customers/...`); `owner=customer-authority`, 24 routes (paths under `/customer-access/...`). Conflict inside the group: the tickets page (`/customer-portal/[holdingSlug]/tickets`) is stated in [p05-customer.md](p05-customer.md) §1.1 to sit over Support-owned staff ticket operation, so that one case needs the §3.4 boundary recorded in [p05-support.md](p05-support.md) before `-02` claims it.

### 3.5 `legacy_app=booking`, `review_owner_proposed=customer` — 7 cases, needs-review

Register values: [cases.csv](../trace/cases.csv) `legacy_app=booking`, `review_owner_proposed=customer`, 7 route rows (`page.tsx` 5, `layout.tsx` 2, no handler), paths under `/book/[holdingSlug]/...` plus `/` and `/product-entry`. [intents/it.csv](../intents/it.csv) `owner=customer` covers all 7, with anonymous/guest `permission` values.

[p05-customer.md](p05-customer.md) §1.1 states booking content and transactions are PMS-owned (`@erpx/pms-ui` guest workspace, PMS booking gate) and that CUSTOMER owns only portal entry, invitation/binding and customer-session behavior. [owners.csv](../inventory/owners.csv) `pms` row gives `erpx-pms-server` with `legacy_products_by_normalized_id=pms`, and [mounts/inventory.json](../mounts/inventory.json) gives `owner=pms`, 57 routes. No register row, however, joins `legacy_app=booking` to `pms`: [cases.csv](../trace/cases.csv) proposes no crate, [intents/it.csv](../intents/it.csv) `owner` says `customer`, and [owners.csv](../inventory/owners.csv) maps `pms` to the `pms` product only. The backend candidate is therefore PMS-side (family [p05-pms.md](p05-pms.md)) under a CUSTOMER surface, and a human must confirm that split; needs-review.

### 3.6 `legacy_app=legal-portal`, `review_owner_proposed=customer` — 7 cases, needs-review

Register values: [cases.csv](../trace/cases.csv) `legacy_app=legal-portal`, `review_owner_proposed=customer`, 7 route rows (`page.tsx` 5, `layout.tsx` 1, `route.ts` 1 at `/public/launch`), paths `/legal-portal/[holdingSlug]`, `/legal-portal/enroll`, `/login`, `/`, `/product-entry`. [intents/it.csv](../intents/it.csv) `owner=customer` covers all 7.

[p05-customer.md](p05-customer.md) §1.1 states legal shared documents are Legal-owned (native Legal portal snapshot), while enrollment/invitation binding sits with `customer-authority`. [owners.csv](../inventory/owners.csv) has `legal` → `erpx-legal-server` (`legacy_products_by_normalized_id=legal`) and `customer-authority` → `erpx-customer-authority-server`; [mounts/inventory.json](../mounts/inventory.json) gives `owner=legal`, 48 routes, and `owner=customer-authority`, 24 routes. As in §3.5, no register joins `legacy_app=legal-portal` to either folder, and the enroll/home rows do not separate the Legal backend from the authority binding. Needs-review, candidate split: documents home → `legal` (family [p05-legal.md](p05-legal.md)), enroll/launch → `customer-authority` under the P05-CUSTOMER surface.

### 3.7 `legacy_app=forms`, `review_owner_proposed=customer` — 4 cases, needs-review

Register values: [cases.csv](../trace/cases.csv) `legacy_app=forms`, `review_owner_proposed=customer`, 4 route rows (`page.tsx` 3, `layout.tsx` 1), paths `/forms/[holdingSlug]/[formId]`, `/`, `/product-entry`. [intents/it.csv](../intents/it.csv) `owner=customer` covers all 4, all anonymous.

[p05-customer.md](p05-customer.md) §1.1 states public forms are Marketing-owned (`@erpx/marketing-server` presentation queries). [owners.csv](../inventory/owners.csv) `marketing` row gives `erpx-marketing-server` with `legacy_products_by_normalized_id=sales`; [mounts/inventory.json](../mounts/inventory.json) gives `owner=marketing`, 20 routes. There is no `p05-marketing.md` among the 18 family documents, and no register column joins `legacy_app=forms` to `marketing`. Needs-review: a human must create or confirm the Marketing backend assignment (or fold forms into P05-CUSTOMER `customer-360` portal reads) before `-02`.

### 3.8 `legacy_app` empty, `review_owner_proposed=platform-composition_pending_review` — 24 cases, needs-review

Register values: [cases.csv](../trace/cases.csv) `legacy_app` empty and `review_owner_proposed=platform-composition_pending_review` on 24 `background_candidate` rows, all `source_path` under `platform/composition/src/` (§6 lists every file), `semantic_action` `background_job_or_worker` 23 + `worker_startup` 1, `candidate_disposition=candidate_needs_owner_review` on all 24. No intent row covers any of them (command C3). [owners.csv](../inventory/owners.csv) has no `platform/composition` folder and therefore no `rust_crate` value to propose.

Mount evidence is exact at file level: [mounts/inventory.json](../mounts/inventory.json) job rows with `owner=platform/composition` (42 jobs) name 23 of the 24 `source_path` files (command C5); only `attachment_dispatcher_ports.rs` has no job row. That proves the host, not the business owner. The file names themselves span several owners in [owners.csv](../inventory/owners.csv): `legal_*` 6 files (`legal`), `field_*` 3 files plus `service_count_worker.rs` (`field-service`), and singletons naming `customer_portal`, `directory_operation`, `executive_generation`, `files_scan`, `pos_stripe`, `position_gpo`, `quality_alert`, `records_request_ai`, `sales_notification`, `staff_task_alert`, `user_management`, `workflow_projection`, `attachment_dispatcher`. Family documents treat `platform/composition` as the Rust gateway that mounts owner routers (for example [p05-projects.md](p05-projects.md) §1 composition row, [p05-pos.md](p05-pos.md) §1 composition row), not as a business owner. Needs-review: the lead must assign each worker file to its business owner (or to platform host ownership as a recorded exception) case by case; no register does this.

### 3.9 `legacy_app` empty, `review_owner_proposed=platform-runtime_pending_review` — 8 cases, proposed platform host

Register values: [cases.csv](../trace/cases.csv) `legacy_app` empty and `review_owner_proposed=platform-runtime_pending_review` on 8 `background_candidate` rows, all `source_path` under `platform/runtime/server/src/` (`adapters/postgres/jobs.rs`, `adapters/postgres/outbox_supervisor.rs`, `adapters/postgres/worker.rs`, `adapters/runtime/jobs.ts`, `adapters/runtime/native-legal-worker.ts`, `domain/jobs.rs`, `domain/outbox-families.ts`, `domain/outbox_families.rs`), all `candidate_needs_owner_review`. No intent row covers any of them.

Proposed owner is the host itself, `platform/runtime`: all 8 `source_path` values sit under that tree, and [mounts/inventory.json](../mounts/inventory.json) gives `owner=platform/runtime` 21 routes and 4 jobs, including one exact `file` match (`platform/runtime/server/src/adapters/postgres/outbox_supervisor.rs`, job `MOUNT-J-0070`). Confidence is **proposed**, not direct, because [owners.csv](../inventory/owners.csv) has no `platform/runtime` row (its 39 folders are all `modules/<owner>/`), so there is no register `rust_crate` to assign. One conflict to record: `adapters/runtime/native-legal-worker.ts` names the `legal` owner in its file name, so that single case may belong to `legal` (family [p05-legal.md](p05-legal.md)) rather than to the runtime host.

### 3.10 `legacy_app=projects`, `review_owner_proposed=lane_projects` — 4 cases, direct `projects`

Register values: [cases.csv](../trace/cases.csv) `legacy_app=projects`, `review_owner_proposed=lane_projects`, 4 `background_candidate` rows, `semantic_action=page_view_mirrored_as_route`, `candidate_disposition=duplicate_of_route_file_likely_false_positive` on all 4. Their `source_path` values are exactly the 4 workers-settings paths that also appear in the same register as route rows with `review_owner_proposed=projects` and `rust_crates_proposed=erpx-projects-server` (command C6): `.../projects-routines/projects/settings/workers/page.tsx` and `.../workers/[personId]/page.tsx`, each with and without the `@record/` slot. [owners.csv](../inventory/owners.csv) `projects` row gives `erpx-projects-server` with `legacy_products_by_normalized_id=projects`; [mounts/inventory.json](../mounts/inventory.json) gives `owner=projects`, 43 routes. [p05-projects.md](p05-projects.md) §2 records the same four rows ("Four `lane_projects` trace rows duplicate the two workers-settings pages … alongside the owned rows") and instructs reconciliation in `-02` entry without double-counting.

Proposed owner: `projects` / `erpx-projects-server` (family P05-PROJECTS, [p05-projects.md](p05-projects.md)), confidence **direct** by the exact `source_path` match. The assignment does not make these four rows separate journeys: per their `candidate_disposition`, they are duplicate mirrors of the owned route rows and should be retired as duplicates once the lead confirms the marking, not implemented twice.

## 4. Conflicts summary

Where registers disagree, the proposal above follows the family document over file-location mounts, and records the loser:

- §3.1 `core-review` segment `administration/agents`: [mounts/inventory.json](../mounts/inventory.json) `owner=agent` (18 routes) vs `owner=platform-administration` (28 routes, `/agents/evidence` paths). [p05-it.md](p05-it.md) §1 excludes `platform-administration` for the `it` pages; no register resolves the `core-review` segment.
- §3.3 `account`: [mounts/inventory.json](../mounts/inventory.json) candidate hosts `identity-access` (180 routes), `work-projection` (35 routes) and `platform/composition` (236 routes) all carry `/account/` or `/api/auth/` paths; [p05-apps.md](p05-apps.md) §1.2 supports both `identity-access` (session/SSO authority) and `work-projection` (account-switcher reads).
- §3.4–§3.7 `customer`: [owners.csv](../inventory/owners.csv) maps `customer-360` and `customer-authority` to `legacy_products_by_normalized_id=sales`, while [cases.csv](../trace/cases.csv) `legacy_app` is `portal`/`booking`/`legal-portal`/`forms`. [p05-customer.md](p05-customer.md) §1.1 further splits backends to PMS, Marketing, Legal and Support per journey, so the surface family and the backend owner differ on 18 of the 26 rows (booking 7 + legal-portal 7 + forms 4).
- §3.8 platform composition: [mounts/inventory.json](../mounts/inventory.json) `owner=platform/composition` (236 routes, 42 jobs) is a file-location value; family documents ([p05-projects.md](p05-projects.md) §1, [p05-pos.md](p05-pos.md) §1) describe composition as gateway, not business owner.
- §3.9 platform runtime: host `platform/runtime` (mounts 21 routes, 4 jobs) vs the `legal` name inside `native-legal-worker.ts`.
- §1 (exit map) headline `verified_owner` 0/1513 comes from [routes.csv](../inventory/routes.csv), which is outside the source list for this follow-up; it is not used as evidence anywhere in §3. Within the allowed sources the equivalent statement is [cases.csv](../trace/cases.csv) `verification_status=not_verified` on 253 of 253 unassigned rows.

## 5. Counts reconciliation

All counts below are [cases.csv](../trace/cases.csv) filters at HEAD `8665a490d58383cb0fd32e37e0ae4b3b5bce3080` (commands C1–C6 in §7). The exit-map headline was re-checked at this HEAD: 253 unassigned, 279 multi-crate proposals (`rust_crates_proposed` containing `;`: `people` 111, `apps` 87, `supply` 81), 1681 cases in total.

By `legacy_app` / `review_owner_proposed` (the §2 rows): 119 + 55 + 17 + 8 + 7 + 7 + 4 + 24 + 8 + 4 = **253**.

By `review_owner_proposed`: `core-review` 119, `it` 55, `customer` 26, `platform-composition_pending_review` 24, `account` 17, `platform-runtime_pending_review` 8, `lane_projects` 4. Sum: **253**.

By confidence (§2): direct 4 (`lane_projects`) + proposed 71 (`it` 55 + `portal`/`customer` 8 + `platform-runtime_pending_review` 8) + needs-review 178 (`core-review` 119 + `account` 17 + `booking`/`customer` 7 + `legal-portal`/`customer` 7 + `forms`/`customer` 4 + `platform-composition_pending_review` 24) = **253**.

By `candidate_disposition`: `route_pending_owner_review` 217 + `candidate_needs_owner_review` 32 + `duplicate_of_route_file_likely_false_positive` 4 = **253**.

Intent coverage check: 119 + 55 + 26 + 17 = 217 covered rows (the `route_pending_owner_review` set), 0 covered among the 32 platform rows and the 4 `lane_projects` rows (commands C3, C6).

## 6. Cases no register can assign (human decision list)

These 178 cases are the needs-review bucket. No register in the allowed source list names a single business owner for them; each group needs a recorded human decision before `-02` work claims it.

| Group (`legacy_app` / `review_owner_proposed`) | Cases | Why no register assigns it | Decision needed |
| --- | ---: | --- | --- |
| `admin` / `core-review` | 119 | No `owner_folder=core-review`; segments point at `billing`, `identity-access`, `agent`/`platform-administration`, `brand`, `workflow`, `commercial`, `work-projection` (§3.1 table) | Split the lane per segment; resolve the `agents` candidate conflict |
| *(empty)* / `platform-composition_pending_review` | 24 | Host proven by `source_path` + mounts, business owner differs per worker file; no intent rows; no `owners.csv` platform row (§3.8) | Assign each of the 24 files to a business owner or record a platform-host exception |
| `account` / `account` | 17 | No `account` folder, no family document; mounts offer `identity-access`, `work-projection`, `platform/composition` (§3.3) | Confirm central-account owner vs launcher account-switching owner |
| `booking` / `customer` | 7 | Surface is CUSTOMER, backend candidate `pms` appears in no column joining `booking` (§3.5) | Confirm PMS backend under CUSTOMER surface |
| `legal-portal` / `customer` | 7 | Legal backend vs `customer-authority` enrollment not separated by any register column (§3.6) | Split documents (`legal`) from enroll/launch (`customer-authority`) |
| `forms` / `customer` | 4 | Marketing backend candidate from [p05-customer.md](p05-customer.md) prose only; no marketing family document (§3.7) | Confirm Marketing backend or fold into P05-CUSTOMER |

The 24 platform-composition files (§3.8), for the per-file decision: `attachment_dispatcher_ports.rs`, `customer_portal_invitation_worker.rs`, `directory_operation_worker.rs`, `executive_generation_worker.rs`, `field_dependency_worker.rs`, `field_files_cleanup_worker.rs`, `field_push_worker.rs`, `files_scan_worker.rs`, `jobs.rs`, `legal_destruction_worker.rs`, `legal_document_worker.rs`, `legal_pdf_worker.rs`, `legal_runtime_worker.rs`, `legal_system_worker.rs`, `legal_worker_bootstrap.rs`, `pos_stripe_worker.rs`, `position_gpo_worker.rs`, `quality_alert_worker.rs`, `records_request_ai_worker.rs`, `sales_notification_worker.rs`, `service_count_worker.rs`, `staff_task_alert_worker.rs`, `user_management_worker.rs`, `workflow_projection_worker.rs`. File-name tokens above are `source_path` values from [cases.csv](../trace/cases.csv), not business-owner proof.

## 7. Reproduction commands

Run from the repository root at HEAD `8665a490d58383cb0fd32e37e0ae4b3b5bce3080`. Each command prints the count cited beside it in §1–§6.

C1 — unassigned total, per-group counts, multi-crate headline, verification state:

```bash
python3 - <<'PY'
import csv, collections
rows = list(csv.DictReader(open('docs/status/foundation/trace/cases.csv')))
un = [r for r in rows if r['rust_crates_proposed'] == 'unassigned_pending_review']
print('cases', len(rows), 'unassigned', len(un))
print('by legacy_app/review', sorted(collections.Counter((r['legacy_app'], r['review_owner_proposed']) for r in un).items()))
print('by review', sorted(collections.Counter(r['review_owner_proposed'] for r in un).items()))
print('multi-crate', sum(1 for r in rows if ';' in r['rust_crates_proposed']), sorted(collections.Counter(r['review_owner_proposed'] for r in rows if ';' in r['rust_crates_proposed']).items()))
print('verification', collections.Counter(r['verification_status'] for r in un), collections.Counter(r['signoff_status'] for r in un))
print('disposition', collections.Counter(r['candidate_disposition'] for r in un))
PY
```

C2 — `owner_folder` absence and candidate rows in owners.csv:

```bash
python3 - <<'PY'
import csv
rows = list(csv.DictReader(open('docs/status/foundation/inventory/owners.csv')))
folders = [r['owner_folder'] for r in rows]
print('owners', len(rows))
for k in ['core-review', 'it', 'customer', 'account', 'platform-composition_pending_review', 'platform-runtime_pending_review', 'lane_projects']:
    print(k, k in folders)
for r in rows:
    if r['owner_folder'] in ('billing', 'identity-access', 'organization', 'agent', 'platform-administration', 'brand', 'workflow', 'commercial', 'work-projection', 'customer-360', 'customer-authority', 'pms', 'legal', 'marketing', 'projects'):
        print(r)
PY
```

C3 — intent coverage per unassigned group:

```bash
python3 - <<'PY'
import csv, collections, glob
cases = list(csv.DictReader(open('docs/status/foundation/trace/cases.csv')))
un = [r for r in cases if r['rust_crates_proposed'] == 'unassigned_pending_review']
intent_owner = {}
for p in sorted(glob.glob('docs/status/foundation/intents/*.csv')):
    for r in csv.DictReader(open(p)):
        intent_owner[r['case_id']] = r['owner']
for key in sorted(set((r['legacy_app'], r['review_owner_proposed']) for r in un)):
    grp = [r for r in un if (r['legacy_app'], r['review_owner_proposed']) == key]
    cov = collections.Counter(intent_owner[r['case_id']] for r in grp if r['case_id'] in intent_owner)
    print(key, len(grp), 'covered', sum(cov.values()), dict(cov))
PY
```

C4 — `core-review` and `it` URL-segment buckets (§3.1, §3.2):

```bash
python3 - <<'PY'
import csv, collections
rows = list(csv.DictReader(open('docs/status/foundation/trace/cases.csv')))
cr = [r for r in rows if r['review_owner_proposed'] == 'core-review']
def bucket(p):
    for seg in ('billing', 'iam', 'usage', 'executive', 'records'):
        if f'/erpx-management/{seg}' in p:
            return f'erpx-management/{seg}'
    if '/administration/agents' in p: return 'administration/agents'
    if '/administration/brand' in p: return 'administration/brand'
    if '/administration/approvals' in p: return 'administration/approvals'
    if '/administration/usage' in p: return 'administration/usage'
    if '/administration/' in p: return 'administration/other'
    return 'entry/shell/other'
print('core-review', sum(collections.Counter(bucket(r['canonical_url_path']) for r in cr).values()), sorted(collections.Counter(bucket(r['canonical_url_path']) for r in cr).items()))
it = [r for r in rows if r['review_owner_proposed'] == 'it']
print('it', sum(collections.Counter(r['canonical_url_path'].split('/administration/technology/')[-1].split('/')[0] or '(root)' for r in it).values()), sorted(collections.Counter(r['canonical_url_path'].split('/administration/technology/')[-1].split('/')[0] or '(root)' for r in it).items()))
PY
```

C5 — mount counts and platform file matches (§3.8, §3.9):

```bash
python3 - <<'PY'
import csv, collections, json
inv = json.load(open('docs/status/foundation/mounts/inventory.json'))
print('baseline', inv['baseline'], 'counts', inv['counts'])
print('routes by owner', {k: v for k, v in sorted(collections.Counter(r['owner'] for r in inv['routes']).items()) if k in ('billing', 'identity-access', 'organization', 'agent', 'platform-administration', 'brand', 'workflow', 'commercial', 'work-projection', 'customer-360', 'customer-authority', 'pms', 'legal', 'marketing', 'projects', 'platform/composition', 'platform/runtime')})
print('jobs by owner', {k: v for k, v in sorted(collections.Counter(r['owner'] for r in inv['jobs']).items()) if k in ('platform/composition', 'platform/runtime')})
rows = list(csv.DictReader(open('docs/status/foundation/trace/cases.csv')))
for grp in ('platform-composition_pending_review', 'platform-runtime_pending_review'):
    paths = set(r['source_path'] for r in rows if r['review_owner_proposed'] == grp)
    matched = sorted(set(r['file'] for r in inv['jobs'] if r['file'] in paths))
    print(grp, len(paths), 'job-file matches', len(matched))
PY
```

C6 — `lane_projects` exact `source_path` overlap with owned `projects` rows (§3.10):

```bash
python3 - <<'PY'
import csv
rows = list(csv.DictReader(open('docs/status/foundation/trace/cases.csv')))
lane = [r for r in rows if r['review_owner_proposed'] == 'lane_projects']
owned = {r['source_path'] for r in rows if r['review_owner_proposed'] == 'projects' and r['rust_crates_proposed'] == 'erpx-projects-server'}
print('lane_projects', len(lane), 'all source_paths owned', all(r['source_path'] in owned for r in lane))
for r in lane:
    print(r['source_path'], r['candidate_disposition'])
PY
```

## 8. Gaps and next step

- This document proposes; it does not write `rust_crates_proposed` back into [cases.csv](../trace/cases.csv) and does not change [owners.csv](../inventory/owners.csv). The 178 needs-review cases (§6) cannot be claimed by `-02` work until the lead records the split decisions there.
- Mount evidence is file-location based at baseline `d1f9fee6ee1be2b888a6421271c0c0aa555f23da` ([mounts/README.md](../mounts/README.md)); mount `owner` counts support host candidates only and were never joined to case IDs.
- Next command for the lead: record accept/reject per §2 row (starting with the §6 splits), then regenerate the trace proposal column from the accepted assignments and re-run C1 to confirm `unassigned_pending_review` drops by the accepted count.

