# P05-EXIT-NEXT-MAP: Next.js exit map

Task `P05-EXIT-NEXT-MAP` in the [queue](../queue.json): map every legacy route, handler, job and runtime dependency to a tested replacement or a documented retirement. This document is the map. It changes no code, queue state or Cargo file, and it retires nothing.

Checkout HEAD for every count below is `c0a5b0f86d3515ed43a9ae2eaa616629d5074242` (`git rev-parse HEAD`). The registers were counted at that HEAD. Their recorded baseline is older: [source.json](../inventory/source.json) `source_sha`, the [queue](../queue.json) `baseline` and [mounts/inventory.json](../mounts/inventory.json) `baseline` are all `d1f9fee6ee1be2b888a6421271c0c0aa555f23da`. Section 5 records what that skew allows and forbids.

Reading rule, applied throughout: only counted numbers are stated. A count is a field filter over a named register, a counted file on disk, or a queue field. No route equivalence, owner assignment or replacement completeness is inferred from a similar name, a shared prefix or a proposed crate. Where a [P05 family document](p05-apps.md) states a fact, the state column says so and cites that document; the underlying case count still comes from the register.

Sources counted: [cases.csv](../trace/cases.csv) (1681 cases), [routes.csv](../inventory/routes.csv) (1513 rows), [owners.csv](../inventory/owners.csv) (39 rows), [background-candidates.csv](../inventory/background-candidates.csv) (168 rows), [source.json](../inventory/source.json), [mounts/README.md](../mounts/README.md) and [mounts/inventory.json](../mounts/inventory.json) (1897 route lines, 72 job lines at the old baseline), the 21 app directories under `apps/*`, `platform/workplace`, and [suite-manifest.json](../../../../tests/catalogue/suite-manifest.json) (2736 suites). The delivery order itself comes from [GOAL.md](../../../../GOAL.md) and the Foundation pointers in [production-plan.md](../../../production-plan.md); the five `P05-EXIT-NEXT-*` queue tasks are `MAP` (this document, `in_progress`), `RUNTIME`, `DEPS`, `BUILD` and `VERIFY` (all `planned`).

Headline result: 1681 legacy cases are registered, 0 are verified, and 0 are signed off. Every replacement claim in this map is therefore a documented state, not a proof. Section 4 states the proof each surface still needs before deletion.

## 1. Counts by app and owner, with the queries used

### 1.1 Register totals

| Register | Rows counted | Key fields used below |
| --- | --- | --- |
| [cases.csv](../trace/cases.csv) | 1681 | `source_kind`, `legacy_app`, `file_kind`, `review_owner_proposed`, `rust_crates_proposed`, `semantic_action`, `candidate_disposition`, `verification_status`, `signoff_status`, `permission_status` |
| [routes.csv](../inventory/routes.csv) | 1513 | `legacy_app`, `file_kind`, `review_lane_hint`, `assessment`, `verified_owner` |
| [background-candidates.csv](../inventory/background-candidates.csv) | 168 | `source_path` suffix and top directory only; `owner`, `delivery_guarantee`, `test_id` are empty on 168 of 168 rows |
| [cases.csv](../trace/cases.csv) `source_kind=route` | 1513 | Identical `source_id` set to [routes.csv](../inventory/routes.csv): intersection 1513, routes-only 0 |
| [cases.csv](../trace/cases.csv) `source_kind=background_candidate` | 168 | Identical `source_path` set to [background-candidates.csv](../inventory/background-candidates.csv) |
| [source.json](../inventory/source.json) `entry_files` | 1513 | `route.ts` 49 + `page.tsx` 1423 + `layout.tsx` 41; equals the 1513 route rows |
| [source.json](../inventory/source.json) `background_candidates` | 168 | Equals both 168-row registers |
| [mounts/inventory.json](../mounts/inventory.json) | 1897 routes + 72 jobs | Rust `*.rs` text lines at baseline `d1f9fee6ee1be2b888a6421271c0c0aa555f23da`; separate register, no shared ID with the 1681 cases (see §2.4) |
| [suite-manifest.json](../../../../tests/catalogue/suite-manifest.json) | 2736 suites | `framework`: `vitest` 1278, `cargo` 806, unset 652; `lane`: `unit` 1916, `integration` 680, `e2e` 107, `journeys` 17, `provider` 14, `uat` 2 |

Arithmetic check: 1513 route cases + 168 background candidates = 1681 cases. Disk check at HEAD: all 1513 route `source_path` files and all 168 background `source_path` files exist on disk (0 missing in each register), and the `apps/*/src/app` file census equals [routes.csv](../inventory/routes.csv) per app in all 21 apps (§1.2).

### 1.2 Legacy routes and handlers by app

Query for each row: [cases.csv](../trace/cases.csv) `source_kind=route` grouped by `legacy_app` and `file_kind`, cross-checked against [routes.csv](../inventory/routes.csv) `legacy_app` and against the `apps/<app>/src/app` census (`page.tsx`, `route.ts`, `layout.tsx`). All three agree per app.

| Legacy app (`legacy_app`) | Total | `page.tsx` | `route.ts` (handlers) | `layout.tsx` |
| --- | ---: | ---: | ---: | ---: |
| `finance` | 274 | 270 | 2 | 2 |
| `pms` | 232 | 221 | 8 | 3 |
| `admin` | 174 | 169 | 2 | 3 |
| `pos` | 153 | 142 | 8 | 3 |
| `people` | 111 | 107 | 2 | 2 |
| `sales` | 93 | 89 | 2 | 2 |
| `launcher` | 87 | 83 | 2 | 2 |
| `supply` | 81 | 77 | 2 | 2 |
| `legal` | 78 | 74 | 2 | 2 |
| `support` | 35 | 31 | 2 | 2 |
| `manufacturing` | 31 | 27 | 2 | 2 |
| `assets` | 28 | 24 | 2 | 2 |
| `learn` | 25 | 21 | 2 | 2 |
| `projects` | 21 | 17 | 2 | 2 |
| `service` | 24 | 20 | 2 | 2 |
| `recruit` | 23 | 19 | 2 | 2 |
| `account` | 17 | 13 | 3 | 1 |
| `portal` | 8 | 6 | 1 | 1 |
| `booking` | 7 | 5 | 0 | 2 |
| `legal-portal` | 7 | 5 | 1 | 1 |
| `forms` | 4 | 3 | 0 | 1 |
| **Route total** | **1513** | **1423** | **49** | **41** |

Handler facts: the 49 `route.ts` files are the only Next route handlers in the route register, and [cases.csv](../trace/cases.csv) gives exactly 49 of them `semantic_action=api_route_handler`. Two apps hold 8 handlers each (`pms`, `pos`); `account` holds 3; `portal` and `legal-portal` hold 1 each; `booking` and `forms` hold 0. Every other app holds 2. The 21 app directories on disk are `account`, `admin`, `assets`, `booking`, `finance`, `forms`, `launcher`, `learn`, `legal`, `legal-portal`, `manufacturing`, `people`, `pms`, `portal`, `pos`, `projects`, `recruit`, `sales`, `service`, `supply`, `support` — the same 21 keys as [source.json](../inventory/source.json) `source_app_directories`, whose per-app values equal the totals above.

Surface-kind facts for the 1513 route cases ([cases.csv](../trace/cases.csv) `semantic_action`, `source_kind=route` only): `detail_view` 933, `list_or_index_view` 425, `settings_view` 59, `api_route_handler` 49, `layout_shell` 41, `create_view` 6. Sum: 933 + 425 + 59 + 49 + 41 + 6 = 1513.

Link-structure facts for all 1681 cases: `is_url_alias=true` on 990 rows; `alias_group_id` non-empty on 998 rows (the 8-row difference is counted in §5, gap G6); `is_parallel_view=true` on 300 rows and `parallel_slot` non-empty on the same 300 rows; `mirror_group_id` non-empty on 109 rows, of which 4 also carry `is_parallel_view=true` and 105 carry neither parallel flag. `canonical_url_path` is empty on 160 of the 168 background candidates and on 0 of the 1513 route cases.

### 1.3 Background candidates (jobs and workers) by owner

Query: [cases.csv](../trace/cases.csv) `source_kind=background_candidate` grouped by `review_owner_proposed` and `semantic_action`, cross-checked against [background-candidates.csv](../inventory/background-candidates.csv) `source_path` suffix (`.rs` 82, `.ts` 75, `.tsx` 11) and top directory. [background-candidates.csv](../inventory/background-candidates.csv) has no `legacy_app` column; in [cases.csv](../trace/cases.csv) `legacy_app` is empty on 164 of the 168 rows and `projects` on the other 4 (the four `page.tsx` mirrors listed in §1.5).

| Background group (`review_owner_proposed`) | Candidates | Of which `background_job_or_worker` / `worker_startup` |
| --- | ---: | --- |
| `people-payroll` | 55 | counted in §2 master table |
| `platform-composition_pending_review` | 24 | counted in §2 master table |
| `workflow` | 17 | counted in §2 master table |
| `identity-access` | 9 | counted in §2 master table |
| `projects` | 9 | counted in §2 master table |
| `billing` | 8 | counted in §2 master table |
| `platform-runtime_pending_review` | 8 | counted in §2 master table |
| `collaboration` | 7 | counted in §2 master table |
| `legal` | 7 | counted in §2 master table |
| `organization` | 4 | counted in §2 master table |
| `lane_projects` | 4 | counted in §2 master table |
| `files` | 3 | counted in §2 master table |
| `operations` | 3 | counted in §2 master table |
| `learning` | 2 | counted in §2 master table |
| `talent` | 2 | counted in §2 master table |
| `field-service` | 1 | counted in §2 master table |
| `finance` | 1 | counted in §2 master table |
| `inventory` | 1 | counted in §2 master table |
| `platform-administration` | 1 | counted in §2 master table |
| `pms` | 1 | counted in §2 master table |
| `records` | 1 | counted in §2 master table |
| **Background total** | **168** | `background_job_or_worker` 118 + `worker_startup` 35 + `page_view_mirrored_as_route` 8 + `health_or_readiness_check` 4 + `contract_definition` 3 = 168 |

Disposition facts ([cases.csv](../trace/cases.csv) `candidate_disposition`, background rows only): `candidate_needs_owner_review` 151, `likely_false_positive_ui_support` 6, `duplicate_of_route_file_likely_false_positive` 4, `likely_false_positive_page_file` 4, `candidate_contract_only_needs_review` 3. No background row is accepted, verified or retired; all 168 still need owner review. Top-directory facts ([background-candidates.csv](../inventory/background-candidates.csv) `source_path`): `modules/people-payroll` 55, `platform/composition` 24, `modules/workflow` 17, `modules/identity-access` 9, `modules/projects` 9, `modules/billing` 8, `platform/runtime` 8, `modules/collaboration` 7, `modules/legal` 7, `apps/projects` 4, plus 14 rows spread over `modules/organization` (4), `modules/files` (3), `modules/operations` (3), `modules/learning` (2), `modules/talent` (2) and six owners with 1 each (`field-service`, `finance`, `inventory`, `platform-administration`, `pms`, `records`).

### 1.4 Owner counts and proposed crates

Query: [cases.csv](../trace/cases.csv) grouped by `review_owner_proposed` (37 distinct values) and by `rust_crates_proposed`. The full 37-group table with route/background split is the master table in §2.1; this section states the aggregates.

| Query | Result |
| --- | --- |
| `rust_crates_proposed=unassigned_pending_review` | 253 cases: `core-review` 119, `it` 55, `customer` 26, `platform-composition_pending_review` 24, `account` 17, `platform-runtime_pending_review` 8, `lane_projects` 4 |
| `rust_crates_proposed` contains `;` (multi-crate proposals) | 279 cases: `people` 111 (`erpx-benefits-server;erpx-people-payroll-server`), `apps` 87 (`erpx-collaboration-server;erpx-operations-server`), `supply` 81 (`erpx-inventory-server;erpx-procurement-server;erpx-quality-server`) |
| Single-crate proposals | 1681 − 253 − 279 = 1149 cases |
| [routes.csv](../inventory/routes.csv) `review_lane_hint` vs [cases.csv](../trace/cases.csv) `review_owner_proposed` | Equal on all 1513 joined `source_id` rows (0 mismatches) |
| [routes.csv](../inventory/routes.csv) `verified_owner` non-empty | 0 of 1513 rows |
| [routes.csv](../inventory/routes.csv) `permission`, `business_outcome`, `target_path`, `test_id`, `evidence`, `reason_if_retired` non-empty | 0 of 1513 rows in each column |
| [cases.csv](../trace/cases.csv) `verification_status` | `not_verified` on 1681 of 1681 rows |
| [cases.csv](../trace/cases.csv) `signoff_status` | `pending_owner_review` on 1681 of 1681 rows |
| [cases.csv](../trace/cases.csv) `permission_status` | `pending_owner_review` on 1681 of 1681 rows |
| [routes.csv](../inventory/routes.csv) `assessment` | `pending_owner_review` on 1513 of 1513 rows |

Lane splits worth naming because app and owner differ: `legacy_app=admin` (174) splits into `review_lane_hint=core-review` 119 and `it` 55; `legacy_app=sales` (93) splits into `sales` 87 and `crm` 6; `legacy_app=launcher` (87) carries `review_lane_hint=apps` on all 87 rows. [owners.csv](../inventory/owners.csv) lists 39 owner folders, each with a `server_manifest` Cargo path and `rust_ui_manifest_exists=false` on 39 of 39 rows. Fifteen owner folders have 0 cases under their own name as `review_owner_proposed`: `agent`, `benefits`, `brand`, `commerce`, `commercial`, `customer-360`, `customer-authority`, `ecommerce`, `maintenance`, `manage-erpx`, `marketing`, `planning`, `procurement`, `quality`, `work-projection`. Their cases, where any exist, sit under product or lane names (`people`, `sales`, `supply`, `apps`, `assets`, `manufacturing`) — see §5, gap G4.

### 1.5 The eight mirrored page files inside the background register

Eight background candidates are `page.tsx` files, not jobs. All eight are `semantic_action=page_view_mirrored_as_route`: four under `apps/projects/.../projects-routines/projects/settings/workers` (with and without `@record`) marked `duplicate_of_route_file_likely_false_positive`, and the same four paths under `modules/projects/ui/...` marked `likely_false_positive_page_file`. They are the sole reason [cases.csv](../trace/cases.csv) counts 1431 `page.tsx` rows overall while the route register and [source.json](../inventory/source.json) count 1423. They are also the only 8 rows with `alias_group_id` set while `is_url_alias=false` (§5, gap G6). Owner review must confirm the duplicate marking per file; this map does not delete or merge them.

## 2. Legacy surface to Dioxus/Rust replacement state, grouped

### 2.1 State definitions (counted, applied uniformly)

- **Proven** means [cases.csv](../trace/cases.csv) `verification_status` is verified and `signoff_status` is signed off for that case. Count at HEAD: 0 of 1681 cases in every group below. No group is proven, in whole or in part, on register evidence.
- **In progress (scope)** means a P05 family document exists for the group and the [queue](../queue.json) tracks `-01` Define scope through `-05` Submit for release review. Queue facts at HEAD: 95 `P05-*` tasks (`planned` 84, `done` 10, `in_progress` 1 — the `in_progress` task is `P05-EXIT-NEXT-MAP`, this map). The 10 `done` tasks are exactly the `-01` scope tasks for `APPS`, `POS`, `PMS`, `FINANCE`, `SUPPLY`, `RECRUIT`, `LEARN`, `SUPPORT`, `CRM`, `CUSTOMER`. The other 8 families (`PEOPLE`, `SALES`, `ASSETS`, `PROJECTS`, `SERVICE`, `LEGAL`, `MANUFACTURING`, `IT`) still show `-01` as `planned` in the queue although a scope document exists for each (§5, gap G7). All 72 `-02` to `-05` tasks are `planned`; 0 are `done` or `in_progress`.
- **Not started (implementation)** means `-02` Standalone use has not started in the queue (true for all 18 families) and no Dioxus business screen for the family exists in the counted code census: [crates.csv](crates.csv) lists 47 crates with `is_ui=true` on exactly 1 (`erpx-ui`, `platform/ui`), and `platform/ui/src/lib.rs` exports only `FoundationScreen`. The single exception is `APPS`: [p05-apps.md](p05-apps.md) records the `erpx-launcher` Dioxus entry rendering that shared screen as an in-memory sample inbox (completing an item changes the session only; reload restores fixtures), which is not holding data and proves no `apps` case.
- **Rust crate registered** means [owners.csv](../inventory/owners.csv) names a `server_manifest` for the owner folder. All 39 folders have one. Registration is not route equivalence: [cases.csv](../trace/cases.csv) `rust_crates_proposed` is a proposal (`unassigned_pending_review` on 253 cases), and the Rust mount register (§2.4) shares no ID with the legacy registers.

### 2.2 Master grouped table (37 owner groups, sums to 1681)

Query per row: [cases.csv](../trace/cases.csv) `review_owner_proposed=<group>`, split by `source_kind`. Route + background = total; the 37 totals sum to 1681. The `P05 doc` column names the family document that owns the group by its stated owner or lane; `none` means no dedicated document exists for that review value. Queue shorthand: `-01 done/planned` then `-02..-05 planned` (all 72 are planned, §2.1).

| Group (`review_owner_proposed`) | Total | Route | Bg | Proposed crate(s) | P05 doc | Dioxus screen today |
| --- | ---: | ---: | ---: | --- | --- | --- |
| `finance` | 275 | 274 | 1 | `erpx-finance-server` | [p05-finance.md](p05-finance.md) | none stated; `-02` not started |
| `pms` | 233 | 232 | 1 | `erpx-pms-server` | [p05-pms.md](p05-pms.md) | none stated; `-02` not started |
| `pos` | 153 | 153 | 0 | `erpx-pos-server` | [p05-pos.md](p05-pos.md) | none stated; `-02` not started |
| `core-review` | 119 | 119 | 0 | unassigned (119) | none (admin remainder; §2.3) | none; no family task |
| `people` | 111 | 111 | 0 | `erpx-benefits-server;erpx-people-payroll-server` | [p05-people.md](p05-people.md) | none stated; `-02` not started |
| `apps` | 87 | 87 | 0 | `erpx-collaboration-server;erpx-operations-server` | [p05-apps.md](p05-apps.md) | sample screen only, not proven |
| `sales` | 87 | 87 | 0 | `erpx-sales-server` | [p05-sales.md](p05-sales.md) | none stated; `-02` not started |
| `legal` | 85 | 78 | 7 | `erpx-legal-server` | [p05-legal.md](p05-legal.md) | none stated; `-02` not started |
| `supply` | 81 | 81 | 0 | `erpx-inventory-server;erpx-procurement-server;erpx-quality-server` | [p05-supply.md](p05-supply.md) | none stated; `-02` not started |
| `it` | 55 | 55 | 0 | unassigned (55) | [p05-it.md](p05-it.md) | none stated; `-02` not started |
| `people-payroll` | 55 | 0 | 55 | `erpx-people-payroll-server` | [p05-people.md](p05-people.md) (payroll jobs) | none stated; `-02` not started |
| `support` | 35 | 35 | 0 | `erpx-support-server` | [p05-support.md](p05-support.md) | none stated; `-02` not started |
| `manufacturing` | 31 | 31 | 0 | `erpx-manufacturing-server` | [p05-manufacturing.md](p05-manufacturing.md) | none stated; `-02` not started |
| `projects` | 30 | 21 | 9 | `erpx-projects-server` | [p05-projects.md](p05-projects.md) | none stated; `-02` not started |
| `assets` | 28 | 28 | 0 | `erpx-assets-server` | [p05-assets.md](p05-assets.md) | none (`p05-assets.md`: no Dioxus assets screen or crate) |
| `customer` | 26 | 26 | 0 | unassigned (26) | [p05-customer.md](p05-customer.md) | none (no Cargo host in the 4 public apps) |
| `learn` | 25 | 25 | 0 | `erpx-learning-server` | [p05-learn.md](p05-learn.md) | none (`p05-learn.md`: no Dioxus product exists) |
| `service` | 24 | 24 | 0 | `erpx-field-service-server` | [p05-service.md](p05-service.md) | none (`p05-service.md`: none exists yet) |
| `platform-composition_pending_review` | 24 | 0 | 24 | unassigned (24) | none | none; no family task |
| `recruit` | 23 | 23 | 0 | `erpx-talent-server` | [p05-recruit.md](p05-recruit.md) | none stated; `-02` not started |
| `account` | 17 | 17 | 0 | unassigned (17) | none (§2.3) | none; no family task |
| `workflow` | 17 | 0 | 17 | `erpx-workflow-server` | none | none; no family task |
| `identity-access` | 9 | 0 | 9 | `erpx-identity-access-server` | none (adjacent authority in family docs) | none; no family task |
| `billing` | 8 | 0 | 8 | `erpx-billing-server` | none | none; no family task |
| `platform-runtime_pending_review` | 8 | 0 | 8 | unassigned (8) | none | none; no family task |
| `collaboration` | 7 | 0 | 7 | `erpx-collaboration-server` | [p05-apps.md](p05-apps.md) (APPS owner) | sample screen only via APPS |
| `crm` | 6 | 6 | 0 | `erpx-crm-server` | [p05-crm.md](p05-crm.md) | none (`p05-crm.md`: no CRM screen) |
| `lane_projects` | 4 | 0 | 4 | unassigned (4) | [p05-projects.md](p05-projects.md) (same app, §1.5) | none stated; `-02` not started |
| `organization` | 4 | 0 | 4 | `erpx-organization-server` | none | none; no family task |
| `files` | 3 | 0 | 3 | `erpx-files-server` | none | none; no family task |
| `operations` | 3 | 0 | 3 | `erpx-operations-server` | [p05-apps.md](p05-apps.md) (APPS owner) | sample screen only via APPS |
| `learning` | 2 | 0 | 2 | `erpx-learning-server` | [p05-learn.md](p05-learn.md) (same crate as `learn`) | none; `-02` not started |
| `talent` | 2 | 0 | 2 | `erpx-talent-server` | [p05-recruit.md](p05-recruit.md) (same crate as `recruit`) | none; `-02` not started |
| `field-service` | 1 | 0 | 1 | `erpx-field-service-server` | [p05-service.md](p05-service.md) (same crate as `service`) | none; `-02` not started |
| `inventory` | 1 | 0 | 1 | `erpx-inventory-server` | [p05-supply.md](p05-supply.md) (one of three SUPPLY crates) | none; `-02` not started |
| `platform-administration` | 1 | 0 | 1 | `erpx-platform-administration-server` | none | none; no family task |
| `records` | 1 | 0 | 1 | `erpx-records-server` | none | none; no family task |
| **Total** | **1681** | **1513** | **168** | unassigned 253; multi-crate 279 | 18 family docs | proven 0; screens 1 sample |

State summary, counted: proven 0 of 1681 (0 of 37 groups); scope done 10 of 18 families (`-01 done`, `-02..-05 planned`); scope documented but queue-planned 8 of 18 families; implementation started 0 of 18 families (72 `-02..-05` tasks planned). Residual groups without a dedicated family task total 119 + 24 + 17 + 17 + 9 + 8 + 8 + 4 + 3 + 1 + 1 = 211 cases (`core-review`, `platform-composition_pending_review`, `account`, `workflow`, `identity-access`, `billing`, `platform-runtime_pending_review`, `organization`, `files`, `platform-administration`, `records`). They still need an owner and a family assignment before any `-02` work can claim them; this map records the counts and assigns nothing.

### 2.3 App view (same 1681 cases, `legacy_app` axis)

Query: [cases.csv](../trace/cases.csv) grouped by `legacy_app`. Route rows per app are in §1.2; the background supplement is `legacy_app` empty on 164 rows plus `projects` 4 rows (the `apps/projects` mirrors in §1.5). No app is proven: `verification_status=not_verified` and `signoff_status=pending_owner_review` hold for every row in every app, including the 164 empty-`legacy_app` background rows. Two axes must not be conflated: `legacy_app` names the Next host directory, while `review_owner_proposed` names the proposed review lane. `admin` (174) is the only app whose rows split across lanes (`core-review` 119 + `it` 55); `sales` (93) splits as `sales` 87 + `crm` 6; `launcher` (87) is lane `apps` throughout. The `account` app (17 route rows, lane `account`, all unassigned) has no queue family and no dedicated P05 document; [p05-apps.md](p05-apps.md) discusses the `account.csv` intent file for the `apps` lane, which is a different 87-row group. Both counts are stated here and neither is folded into the other.

Test-catalogue view, for scale only: [suite-manifest.json](../../../../tests/catalogue/suite-manifest.json) holds 2736 suites over 33 modules. Suite `apps` values use the stable `apps` identity (`apps` appears in suite app lists; `launcher` appears in 0), while disk directories use `launcher` (§5, gap G5). Non-`cargo` suites number 1930 and `cargo` suites 806; suite files by suffix are `.ts` 2121, `.rs` 822, `.tsx` 12. No suite-to-case join is asserted in this map.

### 2.4 Rust mount candidates (separate register, no case join)

Query: [mounts/inventory.json](../mounts/inventory.json) `counts` and `owner` fields. At baseline `d1f9fee6ee1be2b888a6421271c0c0aa555f23da` the register lists 1897 route lines (`.route(` lines in `*.rs`, test IDs `MOUNT-R-####`, all 1897 unique; 61 rows have empty `methods` and empty `handlers`) and 72 job lines (`MOUNT-J-####`: composition cycle/entrypoint lines and `FOR UPDATE SKIP LOCKED` claim sites). [mounts/README.md](../mounts/README.md) states the limits explicitly: textual extraction, possible double-counting from public/test/string lines, methods outside the 8-line window missed, and no TypeScript-side work. There is no shared key between `MOUNT-*` IDs and legacy `source_id`/`case_id` values, and the baseline predates HEAD, so no mount row in this map is claimed as the replacement for any legacy case.

Mount routes by `owner` (top rows; full distribution stays in the register): `platform/composition` 236, `people-payroll` 218, `finance` 205, `identity-access` 180, `collaboration` 115, `pms` 57, `commerce` 54, `files` 51, `legal` 48, `billing` 43, `projects` 43, `operations` 41, `work-projection` 35, `inventory` 33, `manufacturing` 32, `pos` 31, then 29 and below (`crm`, `manage-erpx`, `support` 29 each; `organization`, `platform-administration` 28 each; `commercial` 25; `customer-authority` 24; `ecommerce`, `records`, `platform/runtime` 21 each; `marketing`, `talent` 20 each; `customer-360`, `sales` 19 each; `agent`, `procurement`, `quality` 18 each; `workflow` 15; `learning` 13; `planning` 11; `assets`, `brand`, `tests` 10 each; `benefits`, `maintenance` 7 each; `field-service` 5). Mount jobs by `owner`: `platform/composition` 42, `collaboration` 8, `identity-access` 4, `pms` 4, `platform/runtime` 4, `billing` 2, `people-payroll` 2, `pos` 2, `finance` 1, `legal` 1, `manage-erpx` 1, `organization` 1. Owners with mount routes but 0 legacy route cases under their own review name include `commerce` (54 mount routes), `commercial` (25), `agent` (18), `brand` (10) and `manage-erpx` (29); owners with legacy cases but small mount counts include `pos` (153 legacy cases, 31 mount routes) and `pms` (233 cases, 57 mount routes). The two registers measure different things and both numbers are kept.

## 3. Runtime dependency inventory

### 3.1 Next.js and React declarations (121 manifests searched)

Search scope, stated exactly: root `package.json` plus every `package.json` matched by the root `workspaces` globs in `package.json` (`apps/*`, `modules/*/ui`, `modules/*/server`, `modules/identity-access/iam-ui`, `products/*/ui`, `platform/ui`, `platform/workplace`, `platform/front`, `platform/contracts`, `platform/native-sdk`, `platform/catalogue`, `platform/shared/ui`, `platform/shared/server`, `platform/runtime/ui`, `platform/runtime/server`). Total found: 121 files. Each file was checked in `dependencies`, `devDependencies` and `peerDependencies` combined.

| Declaration | Files | Versions counted |
| --- | ---: | --- |
| `next` | 71 | `16.4.3` on 70 files; `16.4.6` on 1 file (root `package.json` only) |
| `react` | 69 | `19.3.1` on 69 files |
| `react-dom` | 25 | `19.3.1` on 25 files |
| `next` and `react` together | 53 | — |
| `next` only (no `react`) | 18 | 6 `modules/*/server`, 1 `modules/workflow/ui`, 11 `products/*/ui` (all except `products/apps/ui`) |
| `react` only (no `next`) | 16 | `modules/agent/ui`, `modules/billing/ui`, `modules/commercial/ui`, `modules/customer-360/ui`, `modules/customer-authority/ui`, `modules/field-service/ui`, `modules/identity-access/iam-ui`, `modules/learning/ui`, `modules/marketing/ui`, `modules/operations/ui`, `modules/organization/server`, `modules/platform-administration/ui`, `modules/procurement/ui`, `modules/records/server`, `modules/talent/ui`, `platform/contracts` (all `react 19.3.1`) |
| Neither `next` nor `react` | 34 | 30 under `modules/*` (28 `server` manifests plus `modules/ecommerce/ui`, `modules/maintenance/ui`) plus `platform/catalogue`, `platform/native-sdk`, `platform/runtime/server`, `platform/shared/server` |

Layer counts for `next` (71): `apps/*` 21 of 21, root 1, `modules/*` 32, `platform/*` 5 (`platform/front`, `platform/runtime/ui`, `platform/shared/ui`, `platform/ui`, `platform/workplace`), `products/*/ui` 12 of 12. Layer counts for `react` (69): `apps/*` 21 of 21, root 1, `modules/*` 40, `platform/*` 6 (`platform/contracts`, `platform/front`, `platform/runtime/ui`, `platform/shared/ui`, `platform/ui`, `platform/workplace`), `products/*/ui` 1 (`products/apps/ui` only). `react-dom` (25): `apps/*` 21 of 21, root 1, `modules/collaboration/ui`, `modules/records/ui`, `platform/workplace`.

Every app manifest declares the full trio: all 21 `apps/*/package.json` files (`account`, `admin`, `assets`, `booking`, `finance`, `forms`, `launcher` as `@erpx/app-apps`, `learn`, `legal`, `legal-portal`, `manufacturing`, `people`, `pms`, `portal`, `pos`, `projects`, `recruit`, `sales`, `service`, `supply`, `support`) declare `next 16.4.3`, `react 19.3.1` and `react-dom 19.3.1`. Root `package.json` (`erpx`, `packageManager bun@1.4.3`, `engines node 26.11.1 / bun 1.4.3`) declares `next 16.4.6` — the sole version skew in the tree (§5, gap G8). Removing the runtime therefore touches 71 `next` declarations and 69 `react` declarations, not 21; the 18 `next`-only and 16 `react`-only manifests must be cleared by the same `P05-EXIT-NEXT-RUNTIME` task or the runtime stays installed.

### 3.2 TypeScript business-runtime entry points

The jobs runtime has one registered chain, counted by file read:

1. `scripts/local/dev-jobs.ts` bundles `scripts/local/jobs.ts` with Bun (`target node`, `format esm`, `conditions react-server`, `next/navigation` redirected to the `react-server` build) and spawns it under pinned Node with `ERPX_PROCESS_ROLE=jobs`. It requires a native `erpx-server` binary (`ERPX_NATIVE_SERVER_BIN`, `target/debug/erpx-server` or `/run/erpx-native/bin/erpx-server`).
2. `scripts/local/jobs.ts` (120 lines) spawns the native supervisor as `erpx-server jobs --loop --database-manifest <manifest>` for every ported outbox family and retains only the still-TypeScript drains imported from `@erpx/platform-runtime-server/adapters/runtime/jobs` (`runOne`, `scheduledWork`, `expenseAiWork`, `directoryWork`, `billingWork`, `pmsWork`, `posQueueWork`, `legalWork`, `attachmentWork`, plus holding/slot helpers). Its header comments record five quarantine predicates already retired to native owners (`finance`, `files`, `field-service`, `operations`, `collaboration`, plus `service-count`); the file keeps verbatim copies in lockstep.
3. `platform/runtime/server/src/adapters/runtime/jobs.ts` (307 lines) is the drain implementation: `claimJob` delegates to `runtimeJobEffects` (`@erpx/workflow-server/public/runtime-job-effects`), and the sweep isolates per-drain failures (one named drain failure warns and never aborts the others). Imports name the retained TS drains: identity-access (provisioning, directory operations), people-payroll (lifecycle, expense AI), collaboration (social agent), workflow (job projector), legal (job-health effects, native legal worker), manage-erpx (beta maintenance).

Retained TypeScript surface still present beside Rust, counted under each `modules/*/server/src` (`.ts` files; `.rs` files for scale). Totals: `.ts` 4424, `.rs` 5776 across the 39 owners. Exactly 1 owner has 0 server `.ts` files: `field-service` (0 `.ts`, 93 `.rs`; [p05-service.md](p05-service.md) confirms Rust-only server, TS retained only in UI/transport). Largest retained TS servers: `finance` 523 `.ts` / 615 `.rs`, `people-payroll` 511 / 516, `identity-access` 391 / 367, `collaboration` 313 / 226, `organization` 218 / 142, `commerce` 217 / 190, `files` 175 / 355, `pms` 169 / 218, `work-projection` 169 / 177, `inventory` 157 / 248, `workflow` 149 / 163, `legal` 163 / 242, `operations` 115 / 120, `pos` 114 / 140. Every other owner retains between 13 (`brand`) and 98 (`sales`) server `.ts` files beside its Rust crate; the per-owner counts were taken file-by-file for this map and the full table is reproducible as `modules/*/server/src/**/*.ts`. Shared TS hosts: `platform/runtime/server/src` holds 175 `.ts` / 100 `.rs` (package `@erpx/platform-runtime-server`, no `next`/`react` declaration); `platform/workplace/src` holds 34 `.ts` / 603 `.tsx` / 0 `.rs` (package `@erpx/platform-workplace`, declares `next`, `react` and `react-dom`). `P05-EXIT-NEXT-DEPS` cannot close while these entry points still execute drains or presenters; §4 orders their removal after per-family proof.

### 3.3 Build and deploy requirements

| Requirement | Counted fact |
| --- | --- |
| Root Next config | 1 file, `next.config.ts`, declares `output: "standalone"`, `outputFileTracingRoot`, Turbopack root, `deploymentId`, `distDir` from `ERPX_BUILD_DIR` (default `.next`), and experimental `proxyClientMaxBodySize` 11 MiB |
| App Next configs | 21 files, `apps/*/next.config.mjs`, each a one-line `appNextConfig("<id>")` delegation to `scripts/local/app-next-config.ts`, which spreads the root config and adds per-app `distDir`, `deploymentId`, holding-host `allowedDevOrigins` and (except `account`) `assetPrefix /__erpx/<id>` |
| App proxy entry | 21 files, `apps/*/src/proxy.ts` (148–157 bytes each; `account` 953 bytes) |
| Standalone start | Root `start` script: `node .next/standalone/server.js` |
| Dev entry | Root `dev` script: `prepare-pdf-assets` then `scripts/local/dev.ts` (gateway on 3100, `--app=<id>` prewarm); root `dev:jobs`: `scripts/local/dev-jobs.ts` (§3.2) |
| Build entry | Root `build` / `build:affected`: `scripts/testing/scoped.ts build`; each app `build` script delegates to `scripts/local/app-task.ts build --app=<id>` |
| Release entry | Root `deploy:build`: `prepare-pdf-assets` then `scripts/local/build-release.ts`, which requires pinned Node `v26.11.1`, copies `next.config.ts` (among 15 named inputs) into `.runtime/build/<id>`, clones `node_modules`, and relocates standalone links via `scripts/local/standalone-links.ts` |
| Toolchain pins | `packageManager bun@1.4.3`; `engines.node 26.11.1`, `engines.bun 1.4.3`; `next-env.d.ts` and `postcss.config.mjs` present at root |
| Local scripts | `scripts/local/` holds 73 `.ts` + 2 `.mjs` files at HEAD, including the Next/gateway/dev/build/jobs set named in this section (`app-next-config`, `app-proxy`, `app-task`, `dev`, `dev-gateway`, `dev-jobs`, `dev-native-api`, `build-release`, `isolated-app-build`, `prepare-next-development`, `standalone-links`, `workspace-gateway-runtime`, `workspace-release-gateway`, `workspace-release-jobs`, `holding-gateway`, `compiled-workspace-gateway`) |

`P05-EXIT-NEXT-BUILD` owns removal of the 22 config files (1 root + 21 app), the 21 `proxy.ts` entries, the standalone output/start path and the stale setup instructions that name them. It runs after `P05-EXIT-NEXT-RUNTIME` and `P05-EXIT-NEXT-DEPS` per the queue order (§4); removing configs first would strand the still-running Next apps that §3.1 counts.

## 4. Retirement order and proof required before deletion

Order follows [GOAL.md](../../../../GOAL.md) ("Retire a legacy route only after proving its replacement"; P05 per family: scope, standalone, Shell, correctness, release review) and the queue sequence `P05-EXIT-NEXT-MAP` → `RUNTIME` → `DEPS` → `BUILD` → `VERIFY`. P04 gates entry: `P04-READY` (Certify the shared base) is `planned`, `P04-LOGIN` and `P04-SHELL` are `in_progress`, `P04-LOCAL` is `planned` in the [queue](../queue.json). No `-02` claim below is satisfied at HEAD (§2.1: 72 tasks planned, 0 cases verified).

1. **Assign owners (253 cases).** Every `unassigned_pending_review` case (`core-review` 119, `it` 55, `customer` 26, `platform-composition_pending_review` 24, `account` 17, `platform-runtime_pending_review` 8, `lane_projects` 4) needs a verified owner in [routes.csv](../inventory/routes.csv) `verified_owner` (0 of 1513 filled at HEAD) and a proposed crate verdict in [cases.csv](../trace/cases.csv). The 211 residual cases without a family task (§2.2) need a family assignment in the same step. Nothing in this group may be deleted before assignment; an unassigned surface has no replacement to prove against.
2. **Disposition the 168 background candidates.** Owner review confirms, per row: 151 `candidate_needs_owner_review` split into true jobs/workers vs support files; 14 likely false positives (6 UI support + 4 duplicate route files + 4 page files, §1.3/§1.5) confirmed or restored as routes; 3 contract-only rows accepted as contracts or promoted to jobs. True workers (118 `background_job_or_worker` + 35 `worker_startup` at most) retire only with §4 proof per job; confirmed false positives retire by register correction, not by code deletion.
3. **Per family `-02` standalone, then `-03` Shell.** Each of the 18 families proves its journeys as standalone Dioxus screens (Blitz primary, DOM fallback) and then opens the same screens in ERPX Shell ("Open in ERPX") with company, branch/department and role independent per window. APPS counts first only in the sense that its sample screen exists; its 87 cases still need holding-data proof (sample inbox proves 0). Legacy files retire journey by journey as proof lands, never wholesale per app (§1.2 counts are the retirement denominators: e.g. `finance` 274, `pms` 232, `pos` 153).
4. **Per family `-04` correctness, then `-05` release review.** The proof table below is the `-04` exit test per surface. `-05` records the retained-caller inventory after cutover.
5. **`P05-EXIT-NEXT-RUNTIME`.** Only when steps 1–4 cover all 21 apps: remove `next` from 71 manifests, `react` from 69, `react-dom` from 25 (§3.1), delete the 21 `apps/*/package.json` Next hosts as runnable apps, and confirm 0 remaining consumers of `@erpx/platform-workplace` presenters (603 `.tsx` files) by search.
6. **`P05-EXIT-NEXT-DEPS`, then `P05-EXIT-NEXT-BUILD`, then `P05-EXIT-NEXT-VERIFY`.** Remove the retained TS business runtime (4424 `modules/*/server/src` `.ts` files, 175 `platform/runtime/server/src` `.ts` files, the §3.2 jobs chain) once no drain or presenter executes from TypeScript; remove the 22 Next configs, 21 `proxy.ts` entries, standalone output and deploy script references (§3.3); verify clean Web and macOS builds and installation at the final gate. `VERIFY` is last by queue design and must not be pulled forward to manufacture a green result.

Proof required per surface before its legacy file is deleted (all four rows, every surface):

| Proof | Route pages/handlers/layouts (1513) | Background jobs/workers (168, true-job subset after step 2) |
| --- | --- | --- |
| Permissions | Allowed role succeeds; denied roles fail closed (signed-out, other-holding, wrong-role and scope cases); failure shows error/not-found with no partial data and no writes. Register fields: `expected_allow`, `expected_deny`, `expected_failure` per `case_id` in [cases.csv](../trace/cases.csv); `permission_status` currently `pending_owner_review` on 1681 of 1681 rows and must reach a recorded verdict per case. | Same allow/deny/failure split per job trigger and per holding binding; claim safety (no double-claim) proved for queue jobs. `candidate_disposition` must leave `candidate_needs_owner_review` (151 rows) before proof starts. |
| Links | `canonical_url_path` (0 empty among route cases) resolves to the Dioxus destination; the 990 `is_url_alias=true` rows and 300 `is_parallel_view=true` rows keep their alias/parallel targets working or record a redirect/retirement reason per alias group (998 non-empty `alias_group_id` values, §5 G6). Bookmarks and cross-app links from other surfaces still land. | No URL to preserve (`canonical_url_path` empty on 160 rows); proof is trigger equivalence instead: same schedule/event, same holding scope, same idempotency/lease behaviour, verified by execution, not by path. |
| Data | Create/update through Dioxus, independent re-read (SQL or retained Next read of the same holding), stale-version rejection, and no-write-on-denial checks on PostgreSQL. No mock-only round trip. | Job effect verified by independent re-read of produced rows/events after a real drain; failure leaves no partial writes; replay/retry behaviour matches the legacy drain. |
| Standalone + Shell | Same Dioxus screen serves standalone web/macOS and Shell ("Open in ERPX") with per-window company/branch/role; long forms use the right drawer. A screenshot or scaffold alone does not pass. | Supervisor/lifecycle proved in the shipped host (native jobs loop), including startup, shutdown and failure isolation across holdings. |

## 5. Gaps where the registers disagree

Each gap states both counted values. "Disagreement" includes absence: a blank column on every row is counted, not filled by inference.

- **G1 Baseline skew.** [source.json](../inventory/source.json) `source_sha`, [queue](../queue.json) `baseline` and [mounts/inventory.json](../mounts/inventory.json) `baseline` are `d1f9fee6ee1be2b888a6421271c0c0aa555f23da`; this map's HEAD is `c0a5b0f86d3515ed43a9ae2eaa616629d5074242`. Disk census at HEAD matches the registers per app (§1.2), but mount candidates (§2.4) describe the old baseline only and must be regenerated at HEAD before use as replacement evidence.
- **G2 No verified owner anywhere.** [routes.csv](../inventory/routes.csv) `verified_owner` is empty on 1513 of 1513 rows, and `permission`, `business_outcome`, `target_path`, `test_id`, `evidence`, `reason_if_retired` are each empty on 1513 of 1513 rows. [cases.csv](../trace/cases.csv) carries proposals only: `verification_status=not_verified` 1681/1681, `signoff_status=pending_owner_review` 1681/1681, `permission_status=pending_owner_review` 1681/1681. Retirement `reason_if_retired` therefore has no recorded value to inherit; §4 step 1 must create it.
- **G3 Background register has no owner or app axis.** [background-candidates.csv](../inventory/background-candidates.csv) `owner`, `delivery_guarantee` and `test_id` are empty on 168 of 168 rows, and the file has no `legacy_app` or `file_kind` column. [cases.csv](../trace/cases.csv) supplies the axis (`legacy_app` empty 164, `projects` 4; `review_owner_proposed` 21 distinct background values, §1.3), but the two files cannot be joined on owner — only on `source_id`/`source_path`.
- **G4 Three owner vocabularies.** [owners.csv](../inventory/owners.csv) lists 39 hyphenated folders (`customer-360`, `identity-access`, `people-payroll`, …). [cases.csv](../trace/cases.csv) uses 37 `review_owner_proposed` values, 13 of which are not owner folders (`account`, `apps`, `core-review`, `customer`, `it`, `lane_projects`, `learn`, `people`, `platform-composition_pending_review`, `platform-runtime_pending_review`, `recruit`, `service`, `supply`; see §2.2 for per-value counts). [suite-manifest.json](../../../../tests/catalogue/suite-manifest.json) uses 33 underscored modules (`customer_360`, `field_service`, `identity_access`, `people_payroll`, …). Fifteen [owners.csv](../inventory/owners.csv) folders have 0 cases under their own name (§1.4); 6 of those 15 (`agent`, `brand`, `commerce`, `commercial`, `manage-erpx`, `work-projection`) also have empty `legacy_products_by_normalized_id`, so no register states which legacy app their crates replace.
- **G5 App identity split: `apps` vs `launcher`.** Disk directories and both legacy registers use `launcher` (87 cases); [suite-manifest.json](../../../../tests/catalogue/suite-manifest.json) app lists use `apps` (present in suite values, `launcher` in 0). [source.json](../inventory/source.json) `legacy_product_modules` keys (15: `apps`, `assets`, `finance`, `learn`, `legal`, `manufacturing`, `people`, `pms`, `pos`, `projects`, `recruit`, `sales`, `service`, `supply`, `support`) match neither the 21 disk apps nor the 39 owners; `account`, `admin`, `booking`, `forms`, `legal-portal`, `portal` have no key.
- **G6 Alias flag vs alias group (8 rows).** `is_url_alias=true` on 990 rows; `alias_group_id` non-empty on 998 rows; both on 990, flag-only on 0, group-only on 8 — exactly the mirrored `page.tsx` rows in §1.5. Parallel flags differ similarly: `is_parallel_view=true` 300 and `parallel_slot` non-empty 300, but `mirror_group_id` non-empty 109 (105 without either parallel flag, 4 with both). Link retirement must key on groups, not flags alone (§4 proof table).
- **G7 Queue `-01` lag.** [queue](../queue.json) shows `-01 done` for 10 families and `planned` for 8 (`PEOPLE`, `SALES`, `ASSETS`, `PROJECTS`, `SERVICE`, `LEGAL`, `MANUFACTURING`, `IT`), yet a scope document exists for all 18 (`p05-*.md`, 53–644 lines each; longest [p05-people.md](p05-people.md) at 644 lines while `P05-PEOPLE-01` is `planned`). This map follows the queue for state (§2.1) and the documents for scope facts; the lead must reconcile the 8 before `-02` dispatch. `P05-EXIT-NEXT-MAP` itself is the sole `in_progress` P05 task and names this file as its resource.
- **G8 Next version skew.** Root `package.json` declares `next 16.4.6`; the other 70 declaring manifests declare `16.4.3` (§3.1). `react` (69 files) and `react-dom` (25 files) show no skew (`19.3.1` throughout). Any lockfile-level removal must handle both Next versions.
- **G9 Cargo counts use three scopes.** [source.json](../inventory/source.json) states `cargo_members` 42, `module_directories` 39, `owner_rust_manifests` 39. Root `Cargo.toml` at HEAD lists 47 members, and [crates.csv](crates.csv) lists 47 crates (46 `is_ui=false`, 1 `is_ui=true`; `proposed_action=keep` on 47 of 47) with manifest directories exactly equal to the 47 root members. The 42 vs 47 difference (5 platform/launcher members outside owner manifests) is real but unexplained in [source.json](../inventory/source.json); use 47 for HEAD code census and 39 for owner folders.
- **G10 Legacy registers count hosts, not mirrors.** [routes.csv](../inventory/routes.csv) counts only `apps/*/src/app` files (1513). Owner-UI and product mirrors named in family documents (e.g. presenter and product pages under `modules/*/ui`, `products/*/ui`, `platform/workplace`) are outside that denominator and will outlive their app re-exports if retirement deletes hosts first. §4 step 5 therefore requires a consumer search, not only the 1513-row count.
- **G11 Mount register cannot join to cases.** 1897 `MOUNT-R-*` + 72 `MOUNT-J-*` rows (§2.4) share no key with 1681 `case_id`/`source_id` rows, 61 mount routes lack methods/handlers, and `platform/composition` holds 236 mount routes with no legacy-app counterpart. Any case-to-mount mapping is future `-02`/`-04` work requiring a regenerated mount inventory at the then-HEAD plus per-case evidence; this map asserts none.
- **G12 Hosted-neighbour splits.** `crm` (6 cases, crate `erpx-crm-server`) lives under `legacy_app=sales` (93), and `it` (55) plus `core-review` (119) live under `legacy_app=admin` (174). App-level retirement counts (§1.2) therefore retire mixed-owner hosts; §4 ordering by family (§2.2) must cut across apps, and host deletion waits for the last lane inside it.

## Appendix: reproducibility

Every number above re-derives from these filters at HEAD `c0a5b0f86d3515ed43a9ae2eaa616629d5074242`: [cases.csv](../trace/cases.csv) row count and `source_kind` / `legacy_app` / `file_kind` / `review_owner_proposed` / `rust_crates_proposed` / `semantic_action` / `candidate_disposition` / `verification_status` / `signoff_status` / `permission_status` / `is_url_alias` / `is_parallel_view` counters; [routes.csv](../inventory/routes.csv) `legacy_app` / `file_kind` / `review_lane_hint` / `assessment` counters and empty-column counts; [background-candidates.csv](../inventory/background-candidates.csv) suffix and top-directory counters; [owners.csv](../inventory/owners.csv) folder/crate/manifest counters; [source.json](../inventory/source.json) `entry_files` / `source_app_directories` / `background_candidates` fields; [mounts/inventory.json](../mounts/inventory.json) `counts` and `owner` counters; [queue](../queue.json) `P05-*` and `P04-*` status counters; [suite-manifest.json](../../../../tests/catalogue/suite-manifest.json) suite/`framework`/`lane` counters; manifest search over root `package.json` `workspaces` globs (§3.1 scope); file censuses under `apps/*/src/app`, `modules/*/server/src`, `platform/runtime/server/src`, `platform/workplace/src`, `scripts/local/`; and reads of `next.config.ts`, `scripts/local/app-next-config.ts`, `scripts/local/jobs.ts`, `scripts/local/dev-jobs.ts`, `platform/runtime/server/src/adapters/runtime/jobs.ts`, `platform/ui/src/lib.rs` (sole export `FoundationScreen`), `apps/launcher/src/main.rs`, and [crates.csv](crates.csv). Sibling scope facts come from the 18 family documents linked in §2.2 and [p03.md](p03.md) for the shared-screen limits.

Next command for the lead: reconcile G7 (8 queue `-01` states), then dispatch §4 step 1 owner assignment for the 253 unassigned cases before any `-02` family work claims a surface.




## 6. Retained-journey ledger for the TypeScript holding home (lead decision 2026-12-16, convergence Option C)

The TypeScript holding home stays the gated entry through P04-READY. Its journeys retire one by one under this exit sequence, never wholesale:

| Journey | Lives in TypeScript today | Dioxus replacement owner | Retirement rule |
| --- | --- | --- | --- |
| Context/company/branch/role selection | Workplace presenters + native-edge stamping | P04-SHELL P1/P2 sender (in flight) | Retire presenter stamping only after the Dioxus sender stamps the identical headers in standalone and Shell |
| Role Tiles + urgent-work Inbox | Holding home sections | P04-SHELL G4/P5 (Dioxus) | Retire the TS sections only after role-keyed tiles validate against the work-roles context read |
| Outbound deep links from inbox | Workplace presenters | P04-SHELL G3 (landed) | Retire TS link building after Dioxus anchors prove on both renderers |
| Inbound deep links (`?task=`, `?filter=`, `?q=`) | n/a (TS vocabulary differs) | P04-SHELL G6 (landed for filter/q) | Recorded vocabulary split until the TS home links into Dioxus; no pasted-link promises across surfaces |
| User-choice start page | TS home preference | P04-SHELL G4 via `POST .../workspace-preference` | Retire TS-only choice after the shared preference round-trips |
| Feed / social stream | Oasis/home presenters | Collaboration family (P05) later | Retire only after a proven Dioxus replacement in that family's `-04` |
| Compose / handover | Home presenters | Collaboration family (P05) later | Same rule as feed |
| Calendar / milestones in home | Home presenters | Collaboration/Calendar owner later | Same rule |
| Plugin landing | Home shell branch | Decided per plugin family | Same rule |
| Ezze/Oasis demo views | Demo-gated branches | None | Delete the branch when its demo gate is switched off or its demo holding retired; no replacement required |

`P05-EXIT-NEXT-RUNTIME` precondition, precisely: the runtime deletes only when every row above shows retired and the family `-02..-05` proofs exist for the ported rows.

## 7. Owner assignment addendum (2026-12-17, P05-EXIT-NEXT unblock step 2a)

This addendum records the first register writes for §4 step 1, from the proposals in [p05-exit-owners.md](p05-exit-owners.md) (direct 4, proposed 71, needs-review 178). Only two register columns changed: [routes.csv](../inventory/routes.csv) `verified_owner` (69 route rows) and [cases.csv](../trace/cases.csv) `rust_crates_proposed` (80 cases: the 69 route cases plus 11 background candidates, which have no [routes.csv](../inventory/routes.csv) row). `verified_owner` holds the [owners.csv](../inventory/owners.csv) `owner_folder` value; multi-owner values join with `;`, mirroring the existing multi-crate convention in `rust_crates_proposed`. No status changed: `verification_status=not_verified` on 1681 of 1681 cases, `signoff_status` and `permission_status` still `pending_owner_review` on 1681 of 1681, `assessment` still `pending_owner_review` on 1513 of 1513 routes. Assignment records ownership, not proof (§2.1: proven stays 0 of 1681). Row counts unchanged: routes 1513 + header, cases 1681 + header; a cell-by-cell diff against the pre-edit registers shows 69 changed cells in `verified_owner` and 80 in `rust_crates_proposed`, and no other column value changed. Review lanes (`review_lane_hint`, `review_owner_proposed`) were not rewritten.

Verification applied to every assigned case, not a sample: the proposed crate manifest exists and its Cargo package name matches the register crate (`modules/projects/server`, `modules/identity-access/server`, `modules/organization/server`, `modules/customer-360/server`, `modules/customer-authority/server`, `modules/pms/server`, `modules/legal/server`, `modules/marketing/server`, `platform/runtime/server` = `erpx-platform-runtime-server`), and the legacy app/product page (or its sole presenter entry) imports that owner's server or UI package today. Mount counts in §2.4 were used as supporting evidence only, per [p05-exit-owners.md](p05-exit-owners.md) §1 (a mount `owner` proves where Rust code sits, not which legacy case it replaces).

### 7.1 Assignments written, by disposition (80 cases)

| Disposition in [p05-exit-owners.md](p05-exit-owners.md) | Cases | Assigned | Owner written (`verified_owner` / `rust_crates_proposed`) |
| --- | ---: | ---: | --- |
| direct (`lane_projects`) | 4 | 4 | `projects` / `erpx-projects-server` (background rows; the same 4 `source_path` values already appear as route rows under `projects`) |
| proposed `admin`/`it` | 55 | 55 | `organization` segment (25) → `organization` / `erpx-organization-server`; `settings` (14) + `resources` (8) + `directory` (7) + technology root (1) → `identity-access` / `erpx-identity-access-server` |
| proposed `portal`/`customer` | 8 | 2 | enroll → `customer-authority` / `erpx-customer-authority-server`; portal home → `customer-360;customer-authority` / `erpx-customer-360-server;erpx-customer-authority-server` (home imports `customer-360` verified-portal-account plus `customer-authority` actions) |
| proposed `platform-runtime_pending_review` | 8 | 7 | host files → `erpx-platform-runtime-server` in [cases.csv](../trace/cases.csv) only (background rows; no `owners.csv` folder exists for the runtime host) |
| needs-review, decisive (see §7.3) | 178 | 12 | `booking` business pages (3) → `pms`; `legal-portal` home (1) → `legal`; `forms` form page (1) → `marketing`; `account` launch/activate/my-access/my-profile/security/device-return (6) → `identity-access`, `account` legal-portal/continue (1) → `legal` |
| **Total** | **253** | **80** | routes `verified_owner` filled 69 of 1513; cases `rust_crates_proposed=unassigned_pending_review` now 173 of 1681 |

### 7.2 Proposed assignments rejected, with reasons (7 cases)

- `portal` tickets (1 case, `/customer-portal/[holdingSlug]/tickets`): the product page imports the native ticket-portal adapter (`@erpx/support-server/public/ticket-portal`) behind `customer-authority` UI, so backend owner (`support`) and surface owner (`customer-authority`) split across families. [p05-exit-owners.md](p05-exit-owners.md) §3.4 already requires the Support boundary decision before `-02` claims it. Left unassigned.
- `portal` workplace shells (5 cases: layout, root page, `/login`, `/product-entry`, `/public/launch` handler): each app file delegates to a `platform-workplace` entry and imports no `customer-360` or `customer-authority` package, so the proposed crate pair does not own these routes today. Left unassigned; they need the same shell-owner decision as the other apps' roots (§7.4).
- `platform-runtime` native legal worker (1 case, `platform/runtime/server/src/adapters/runtime/native-legal-worker.ts`): the file sits in the runtime host but exists to spawn the native legal worker, and [p05-exit-owners.md](p05-exit-owners.md) §3.9 flags `legal` as a candidate for this single case. Host path and business function disagree, so neither was written. Left unassigned.

### 7.3 Needs-review: 12 assigned on decisive code evidence, 166 left flagged

Assigned only where the app/product file itself (depth one, no presenter hop) imports exactly one business owner's server package, or that owner's domain-specific UI with no competing business server import, and the owner is the candidate the proposal names for the group: booking catalog/property/manage pages import `@erpx/pms-server/public/pms-booking` and `@erpx/pms-ui` guest/booking components; the legal-portal home imports `@erpx/legal-ui` portal snapshot components; the forms page imports `@erpx/marketing-server/public/presentation-queries`; the six account pages import `@erpx/identity-access-server` account/session/security packages; the account legal-portal continue handler imports `@erpx/legal-server/public/enrollment-continuation` only.

Left flagged (166): `core-review` (119) — its segment evidence sits one presenter hop below the page (each billing `/_entry` imports `billing-server`/`billing-ui`, each iam `/_entry` imports `identity-access` IAM sections, brand `/_screen` files import `brand-ui`, approvals `/_screen` files import `workflow-ui` approval-administration, the agents presenter imports `agent-server` governance, usage presenters import `billing-ui` usage-console; all presenter files were read, not sampled). That evidence is recorded here for the lead's segment split, but segment assignment through presenters, generic record-shell detail pages (`records-ui`), and `DestinationIndex`-only index pages is exactly the human split decision [p05-exit-owners.md](p05-exit-owners.md) §6 reserves, so no `core-review` case was written this step. `platform-composition_pending_review` (24) — per-file Rust imports name several business owners plus the runtime/shared hosts (for example `legal_destruction_worker.rs` and `executive_generation_worker.rs`), so host and business owner are not separated by any single registration. `account` remainder (10) — five auth-form pages (`signup`, `join`, `forgot-password`, `reset-password`, `verify-email`) import the shared `collaboration` auth form with no identity-server import, four shells delegate to workplace, and `legal-portal/enroll` reaches `legal-ui` only through the workplace enroll page. Shells in `booking` (4), `legal-portal` (5 + enroll hop), `forms` (3) and `portal` (§7.2) delegate to `platform-workplace` entries with no business-owner import in the app/product file.

### 7.4 Remaining unassigned and next steps

[Cases.csv](../trace/cases.csv) `rust_crates_proposed=unassigned_pending_review` now counts **173** cases: `core-review` 119, `platform-composition_pending_review` 24, `account` 10, `portal`/`customer` 6, `legal-portal`/`customer` 6, `booking`/`customer` 4, `forms`/`customer` 3, `platform-runtime_pending_review` 1. Next steps, in order:

1. Lead segment split for `core-review` (119) using the presenter evidence in §7.3, including the `agents` conflict resolution (`agent` presenter imports over the `platform-administration` mount candidate) and the entry/shell/other remainder (20) plus executive/records (2), which no presenter assigns singly.
2. Per-file business-owner decision for the 24 platform-composition workers (or a recorded platform-host exception), the 1 runtime legal bridge, the 10 remaining `account` cases, and the shared workplace shells (`portal` 6 incl. tickets, `legal-portal` 6, `booking` 4, `forms` 3).
3. Family assignment for the 211 residual cases without a family task (§2.2) — unchanged by this step: crate assignment above does not create a family task, and the queue was not touched. The 211 overlap this step's groups (`core-review` 119, platform-composition 24, `account` 17, platform-runtime 8, `lane_projects` 4); the other 43 (`workflow` 17, `identity-access` 9, `billing` 8, `organization` 4, `files` 3, `platform-administration` 1, `records` 1, all background rows) were not touched.
4. Disposition of the 168 background candidates (§4 step 2) — unchanged here: `background-candidates.csv` `owner` is still empty on 168 of 168 rows (outside this step's allowed paths), and the 11 background assignments above live only in [cases.csv](../trace/cases.csv) `rust_crates_proposed` until that register gains its owner column values.

Register-generator follow-up owed by the lead: `python3 scripts/docs/foundation-trace.py --check` passed before these edits (`trace check ok: 1681 cases, 427 alias groups`) and now reports `Out of date: cases.csv, summary.json`, because the generator derives `rust_crates_proposed` from review lanes and [owners.csv](../inventory/owners.csv) folders and ignores `verified_owner` (and `summary.json` digests [routes.csv](../inventory/routes.csv)). Teach the generator to consume `verified_owner`, then regenerate; do not regenerate with the current generator, which would revert all 80 assignments. `python3 scripts/docs/foundation-progress.py` still passes verbatim: `141 tasks, handoff and collision checks passed`.
