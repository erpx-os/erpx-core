# P05-EXIT-NEXT-MAP follow-up: every case still without a verified owner

Task `P05-EXIT-NEXT-MAP` (owner follow-up). This document supersedes the previous version of this file, which proposed owners for 253 `unassigned_pending_review` cases at HEAD `8665a490d58383cb0fd32e37e0ae4b3b5bce3080`. It changes no register, queue state or code, and it assigns nothing: every crate below is the register value in [cases.csv](../trace/cases.csv) `rust_crates_proposed`, copied verbatim, and every retirement still needs the proof in §3.

Checkout HEAD for every count below is `6777bc0fd500ca4a67e1f903b378ca71992503be` (container `git rev-parse HEAD` and host agree). Counts were taken in the Foundation container (`DOCKER_CONTEXT=colima-erpx-foundation`, `ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1`, `docker-compose -f .devcontainer/foundation/compose.yaml exec -T workspace`, workdir `/workspace/erpx`); no cargo ran in this docs-only lane. Sources: [p05-exit-next.md](p05-exit-next.md), [cases.csv](../trace/cases.csv), and, only for the recorded-owner joins stated beside each count, [routes.csv](../inventory/routes.csv) `verified_owner` (1513 route rows, joined on `source_id` 1513 of 1513) and [background-candidates.csv](../inventory/background-candidates.csv) `owner` (168 rows, joined on `source_id` 168 of 168). Reading rule, as in the exit map: only counted numbers are stated; no route equivalence is inferred from a similar name, a shared prefix or a proposed crate.

## 1. Headline counts: proven 0, recorded owner 121, proposed crate 1649

Definitions, applied uniformly. **Proven** means [cases.csv](../trace/cases.csv) `verification_status=verified` and `signoff_status=signed_off` (exit map §2.1): 0 of 1681 cases. **Recorded owner** means a non-empty owner cell: [routes.csv](../inventory/routes.csv) `verified_owner` for route cases, [background-candidates.csv](../inventory/background-candidates.csv) `owner` for background cases. [cases.csv](../trace/cases.csv) has no verified-owner column; its `rust_crates_proposed` is a proposal. **Proposed crate assigned** means `rust_crates_proposed` is not `unassigned_pending_review`.

| Query ([cases.csv](../trace/cases.csv) unless stated) | Count |
| --- | ---: |
| Cases total | 1681 (route 1513 + background_candidate 168) |
| `verification_status=not_verified` | 1681 of 1681 |
| `signoff_status=pending_owner_review` | 1681 of 1681 |
| `permission_status=pending_owner_review` | 1681 of 1681 |
| Proven (verified + signed off) | 0 of 1681 |
| `rust_crates_proposed=unassigned_pending_review` | 32 (all `source_kind=route`) |
| Multi-crate proposals (`;` in `rust_crates_proposed`) | 280: `people` 111, `apps` 87, `supply` 81, `customer` 1 |
| Single-crate proposals | 1369 |
| Proposed crate assigned (1369 + 280) | 1649 of 1681 |
| [routes.csv](../inventory/routes.csv) `verified_owner` filled | 69 of 1513 (`it` 55, `account` 7, `customer` 7); empty 1444 |
| [background-candidates.csv](../inventory/background-candidates.csv) `owner` filled | 52 of 168; empty 116 |
| Recorded owner present (69 + 52) | 121 of 1681 — still 0 proven |
| Without recorded owner (1444 + 116) | 1560 of 1681 |
| Routes with proposed crate but no `verified_owner` | 1412 (= 1444 empty − 32 unassigned) |

Totals by disposition (`candidate_disposition`, §2 partitions every row):

| `candidate_disposition` | Cases | Source kind | Proposed crate unassigned | Recorded owner filled | Proof (§3) |
| --- | ---: | --- | ---: | ---: | --- |
| `route_pending_owner_review` | 1513 | route | 32 | 69 (routes) | P-ROUTE |
| `likely_false_positive` | 14 | background_candidate | 0 | 4 | P-FP |
| `contract_only` | 12 | background_candidate | 0 | 2 | P-CONTRACT |
| `owner_reviewed_job` | 70 | background_candidate | 0 | 46 | P-JOB-TS / P-JOB-RS |
| `still_needs_review` | 72 | background_candidate | 0 | 0 | P-STILL |
| **Total** | **1681** | 1513 + 168 | **32** | **121** | — |

Arithmetic: 1513 + 14 + 12 + 70 + 72 = 1681; 32 + 280 + 1369 = 1681; 121 + 1560 = 1681. Scope of this file: all 1681 cases are partitioned in §2 because none is proven; the 1560 without a recorded owner are the retirement-blocking set, and the 121 with a recorded owner are marked in §2 so the partition sums visibly. Route surface kinds (counted, unchanged from exit-map §1.2): `detail_view` 933, `list_or_index_view` 425, `settings_view` 59, `api_route_handler` 49, `layout_shell` 41, `create_view` 6 = 1513.

## 2. Exhaustive partition: disposition × review lane (56 groups, sums to 1681)

Query per row: [cases.csv](../trace/cases.csv) grouped by `candidate_disposition` × `review_owner_proposed`; crate column is `rust_crates_proposed` verbatim with per-value counts where a group holds more than one; owner column is the recorded-owner join defined in §1. Replacement status is uniform per disposition (§3 states it exactly): every group below is **not proven, not signed off, and not retirable** until its proof block completes and the lead wires per-case evidence (G11). `unassigned_pending_review` in a crate cell means no crate is proposed for those cases (§4 lists them case by case).

### 2.1 Routes: `route_pending_owner_review` (1513 cases, 20 review lanes)

| Review lane | Cases | Proposed Rust crate(s) ([cases.csv](../trace/cases.csv)) | `verified_owner` filled | Status / proof |
| --- | ---: | --- | ---: | --- |
| `finance` | 274 | `erpx-finance-server` (274) | 0 | unproven / P-ROUTE |
| `pms` | 232 | `erpx-pms-server` (232) | 0 | unproven / P-ROUTE |
| `pos` | 153 | `erpx-pos-server` (153) | 0 | unproven / P-ROUTE |
| `core-review` | 119 | `erpx-billing-server` (31), `erpx-identity-access-server` (28), `erpx-agent-server` (22), `erpx-brand-server` (12), `erpx-commercial-server` (6), `erpx-platform-administration-server` (3), `erpx-collaboration-server` (1), `erpx-pms-server` (1), `erpx-pos-server` (1), `erpx-work-projection-server` (1), `unassigned_pending_review` (13) | 0 | unproven / P-ROUTE (+ §4 for 13) |
| `people` | 111 | `erpx-benefits-server;erpx-people-payroll-server` (111) | 0 | unproven / P-ROUTE |
| `apps` | 87 | `erpx-collaboration-server;erpx-operations-server` (87) | 0 | unproven / P-ROUTE |
| `sales` | 87 | `erpx-sales-server` (87) | 0 | unproven / P-ROUTE |
| `legal` | 78 | `erpx-legal-server` (78) | 0 | unproven / P-ROUTE |
| `supply` | 81 | `erpx-inventory-server;erpx-procurement-server;erpx-quality-server` (81) | 0 | unproven / P-ROUTE |
| `it` | 55 | `erpx-identity-access-server` (30), `erpx-organization-server` (25) | 55 | owner recorded, unproven / P-ROUTE |
| `support` | 35 | `erpx-support-server` (35) | 0 | unproven / P-ROUTE |
| `manufacturing` | 31 | `erpx-manufacturing-server` (31) | 0 | unproven / P-ROUTE |
| `assets` | 28 | `erpx-assets-server` (28) | 0 | unproven / P-ROUTE |
| `customer` | 26 | `unassigned_pending_review` (16), `erpx-pms-server` (4), `erpx-legal-server` (2), `erpx-customer-360-server;erpx-customer-authority-server` (1), `erpx-customer-authority-server` (1), `erpx-marketing-server` (1), `erpx-support-server` (1) | 7 | mixed / P-ROUTE (+ §4 for 16) |
| `learn` | 25 | `erpx-learning-server` (25) | 0 | unproven / P-ROUTE |
| `service` | 24 | `erpx-field-service-server` (24) | 0 | unproven / P-ROUTE |
| `recruit` | 23 | `erpx-talent-server` (23) | 0 | unproven / P-ROUTE |
| `projects` | 21 | `erpx-projects-server` (21) | 0 | unproven / P-ROUTE |
| `account` | 17 | `erpx-identity-access-server` (12), `erpx-legal-server` (2), `unassigned_pending_review` (3) | 7 | mixed / P-ROUTE (+ §4 for 3) |
| `crm` | 6 | `erpx-crm-server` (6) | 0 | unproven / P-ROUTE |
| **Route total** | **1513** | unassigned 32 (13 + 16 + 3) | **69** | proven 0 |

### 2.2 Background candidates (168 cases, 36 disposition × lane groups)

| Disposition | Review lane | Cases | Proposed Rust crate | `owner` filled | Status / proof |
| --- | --- | ---: | --- | ---: | --- |
| `likely_false_positive` | `lane_projects` | 4 | `erpx-projects-server` | 4 | confirmed duplicate / P-FP |
| `likely_false_positive` | `projects` | 7 | `erpx-projects-server` | 0 | confirmed / P-FP |
| `likely_false_positive` | `learning` | 2 | `erpx-learning-server` | 0 | confirmed / P-FP |
| `likely_false_positive` | `platform-administration` | 1 | `erpx-platform-administration-server` | 0 | confirmed / P-FP |
| `contract_only` | `people-payroll` | 2 | `erpx-people-payroll-server` | 0 | contract-only / P-CONTRACT |
| `contract_only` | `workflow` | 2 | `erpx-workflow-server` | 0 | contract-only / P-CONTRACT |
| `contract_only` | `platform-runtime_pending_review` | 2 | `erpx-platform-runtime-server` | 2 | contract-only / P-CONTRACT |
| `contract_only` | `collaboration` | 1 | `erpx-collaboration-server` | 0 | contract-only / P-CONTRACT |
| `contract_only` | `field-service` | 1 | `erpx-field-service-server` | 0 | contract-only / P-CONTRACT |
| `contract_only` | `files` | 1 | `erpx-files-server` | 0 | contract-only / P-CONTRACT |
| `contract_only` | `finance` | 1 | `erpx-finance-server` | 0 | contract-only / P-CONTRACT |
| `contract_only` | `inventory` | 1 | `erpx-inventory-server` | 0 | contract-only / P-CONTRACT |
| `contract_only` | `operations` | 1 | `erpx-operations-server` | 0 | contract-only / P-CONTRACT |
| `owner_reviewed_job` | `workflow` | 13 | `erpx-workflow-server` | 13 | RS 5 + TS 8 / P-JOB-RS + P-JOB-TS |
| `owner_reviewed_job` | `people-payroll` | 7 | `erpx-people-payroll-server` | 7 | TS 7 / P-JOB-TS |
| `owner_reviewed_job` | `platform-composition_pending_review` | 23 | `erpx-platform-composition` | 0 | RS 23, host only / P-JOB-RS |
| `owner_reviewed_job` | `platform-runtime_pending_review` | 6 | `erpx-platform-runtime-server` | 5 | RS 4 + TS 2 / P-JOB-RS + P-JOB-TS |
| `owner_reviewed_job` | `identity-access` | 5 | `erpx-identity-access-server` | 5 | TS 5 / P-JOB-TS |
| `owner_reviewed_job` | `legal` | 5 | `erpx-legal-server` | 5 | TS 5 / P-JOB-TS |
| `owner_reviewed_job` | `billing` | 3 | `erpx-billing-server` | 3 | TS 3 / P-JOB-TS |
| `owner_reviewed_job` | `collaboration` | 2 | `erpx-collaboration-server` | 2 | RS 2 / P-JOB-RS |
| `owner_reviewed_job` | `operations` | 2 | `erpx-operations-server` | 2 | TS 2 / P-JOB-TS |
| `owner_reviewed_job` | `organization` | 2 | `erpx-organization-server` | 2 | TS 2 / P-JOB-TS |
| `owner_reviewed_job` | `pms` | 1 | `erpx-pms-server` | 1 | RS 1 / P-JOB-RS |
| `owner_reviewed_job` | `records` | 1 | `erpx-records-server` | 1 | RS 1 / P-JOB-RS |
| `still_needs_review` | `people-payroll` | 46 | `erpx-people-payroll-server` | 0 | undecided / P-STILL |
| `still_needs_review` | `billing` | 5 | `erpx-billing-server` | 0 | undecided / P-STILL |
| `still_needs_review` | `collaboration` | 4 | `erpx-collaboration-server` | 0 | undecided / P-STILL |
| `still_needs_review` | `identity-access` | 4 | `erpx-identity-access-server` | 0 | undecided / P-STILL |
| `still_needs_review` | `files` | 2 | `erpx-files-server` | 0 | undecided / P-STILL |
| `still_needs_review` | `legal` | 2 | `erpx-legal-server` | 0 | undecided / P-STILL |
| `still_needs_review` | `organization` | 2 | `erpx-organization-server` | 0 | undecided / P-STILL |
| `still_needs_review` | `projects` | 2 | `erpx-projects-server` | 0 | undecided / P-STILL |
| `still_needs_review` | `talent` | 2 | `erpx-talent-server` | 0 | undecided / P-STILL |
| `still_needs_review` | `workflow` | 2 | `erpx-workflow-server` | 0 | undecided / P-STILL |
| `still_needs_review` | `platform-composition_pending_review` | 1 | `erpx-platform-composition` | 0 | undecided / P-STILL |
| **Background total** | 21 lanes | **168** | unassigned 0 | **52** | proven 0 |

Suffix split, counted by `source_path` ending: `owner_reviewed_job` RS 36 + TS 34 = 70 (exit-map §8.4 agrees); `still_needs_review` RS 38 + TS/TSX 34 = 72; `contract_only` RS 8 + TS/TSX 4 = 12; `likely_false_positive` TS/TSX 14 = 14. Partition check: §2.1 (1513) + §2.2 (168) = 1681; 36 background rows (4 + 9 + 12 + 11 per disposition) + 20 route rows = 56 groups.

## 3. Exact proof still required before retirement, by disposition

No case retires on a proposed crate, a recorded owner, a mount line or a family adapter proof. The exit map's per-surface proof table (its §4) is the contract; below it is restated as the exact outstanding legs per disposition at this HEAD. The final leg is shared: the lead wires per-case `test_id` evidence and flips `verification_status`/`signoff_status` through the generator (gap G11) — every step-4 section (§9–§26) states that its lane flipped no case, and the counts in §1 confirm 0 flips.

### P-ROUTE — `route_pending_owner_review`, 1513 cases (§2.1)

Replacement status: proposal only. Step-4 adapter-level read proofs exist per family (§5), but gateway HTTP proof and per-case wiring are owed for every case, and 1412 cases additionally lack a recorded `verified_owner`.

1. **Owner recorded.** Write [routes.csv](../inventory/routes.csv) `verified_owner` for the 1444 empty rows (32 of them first need a proposed crate, §4). Until then the crate in §2.1 does not own the case.
2. **Permissions.** Per `case_id`, live allowed/denied/failure legs against the register's `expected_allow`/`expected_deny`/`expected_failure`: allowed role succeeds; signed-out, other-holding, wrong-role and scope-denied actors fail closed with no partial data and no writes. `permission_status` must leave `pending_owner_review` (1681 of 1681 today) with a recorded verdict per case.
3. **Links.** `canonical_url_path` (non-empty on all 1513 route rows) resolves to the Dioxus destination in standalone and Shell. Alias/parallel groups keep working or record a redirect/retirement reason per group — counted at this HEAD: `is_url_alias=true` 990, `alias_group_id` non-empty 998, `is_parallel_view=true` 300, `parallel_slot` non-empty 300, `mirror_group_id` non-empty 109 (gap G6: key on groups, not flags).
4. **Data.** Create/update through Dioxus, independent re-read of the same holding (SQL or retained Next read), stale-version rejection, and no-write-on-denial on PostgreSQL. No mock-only round trip.
5. **Standalone + Shell.** The same Dioxus screen serves standalone web/macOS (Blitz primary, DOM fallback) and Shell ("Open in ERPX") with per-window company/branch/role; long forms use the right drawer. A screenshot or scaffold alone does not pass (the APPS sample screen proves 0 cases).

### P-FP — `likely_false_positive`, 14 cases (§2.2)

Replacement status: confirmed false positive in exit-map §8.2 (duplicate route files 4, mirrored page files 4, UI support 6), not a missing implementation. Proof owed is register confirmation, not replacement code: the lead confirms the marking per file, fills or explicitly waives the 10 empty `owner` cells (only `lane_projects` 4 are filled), and confirms the 4 duplicate `source_path` values stay owned by their route rows, then retires these rows by register correction. No code deletion is justified by this disposition alone, and no case here may be counted as replaced.

### P-CONTRACT — `contract_only`, 12 cases (§2.2)

Replacement status: confirmed contract-only in exit-map §8.3 (3 prior type-only re-exports + 9 predicate/constant definitions). Proof owed: per-file confirmation that the file defines no claim, drain or run entrypoint (headers state read-only purpose where §8.3 cites them); track the types' implementations under their domain files, which carry their own job proof if they execute. The lead fills or waives the 10 empty `owner` cells (`platform-runtime_pending_review` 2 filled). No job tracking attaches to the barrel itself.

### P-JOB-TS — `owner_reviewed_job` TypeScript rows, 34 of 70 (§2.2)

Replacement status: the drain/effects still execute from TypeScript and need a native replacement (exit-map §8.4: billing 3, identity-access 5, legal 5, operations 2, organization 2, people-payroll 7, workflow TS 8, platform-runtime TS 2). By lane, TS counts are in §2.2. Proof owed, per file cluster and then per case:

1. **Native replacement exists and is loop-called.** The owning crate in §2.2 (`erpx-billing-server`, `erpx-identity-access-server`, `erpx-legal-server`, `erpx-operations-server`, `erpx-organization-server`, `erpx-people-payroll-server`, `erpx-platform-runtime-server`, `erpx-workflow-server`) defines the drain entrypoint the shipped native loop (`platform/composition` cycle / runtime supervisor) actually calls; the retained TS drain in `platform/runtime/server/src/adapters/runtime/jobs.ts` and `scripts/local/jobs.ts` (exit-map §3.2) no longer executes that cluster.
2. **Permissions and claim safety.** Same allow/deny/failure split per job trigger and per holding binding as P-ROUTE, plus no double-claim proved for queue jobs.
3. **Data.** Job effect verified by independent re-read of produced rows/events after a real drain; failure leaves no partial writes; replay/retry and lease behaviour match the legacy drain.
4. **Lifecycle.** Startup, shutdown and per-holding failure isolation proved in the shipped host, not only at adapter level.

### P-JOB-RS — `owner_reviewed_job` Rust rows, 36 of 70 (§2.2)

Replacement status: already in native code; the owed work is proof, not a new implementation (exit-map §8.4: collaboration 2, pms 1, records 1, workflow RS 5, platform-runtime RS 4, platform-composition 23). Legs 2–4 of P-JOB-TS apply unchanged. One additional leg applies to the 23 composition rows below plus the TS runtime bridge (24 cases; the bridge is counted in P-JOB-TS):

5. **Business owner decided (24 cases).** The 23 `platform-composition_pending_review` rows carry proposed crate `erpx-platform-composition` (the host) with `owner` empty on 23 of 23, and the runtime TS bridge `native-legal-worker.ts` (1 of the 6 runtime rows, `owner` empty on that row; runtime filled 5 of 6) splits host path from `legal` function. Per exit-map §7.3/§8.4 the lead must assign each file to its business owner or record a platform-host exception before proof can be claimed per case. A mount line or the host crate name alone does not decide this.

### P-STILL — `still_needs_review`, 72 cases (§2.2)

Replacement status: undecided. No row has a recorded `owner` (0 of 72 filled) and no proof tier can start until the lead records the missing decision per exit-map §8.5 group: worker-startup request-handler cluster 54 (route-surface reclassification vs background-register drop); legal job-health bridges 4 (collaboration host vs legal subject — no decisive owner); billing retry command 5 (background job vs synchronous route handler); synchronous authorization/reference helpers 9 (job vs request-time helper tracking). After the decision, the row takes P-ROUTE proof if reclassified as a route surface or the applicable P-JOB proof if retained as a job; neither outcome is asserted here. Counted suffixes for the 72: RS 38, TS/TSX 34 (§2.2).

## 4. The 32 cases with no proposed crate (all route cases, all owner-empty)

Query: [cases.csv](../trace/cases.csv) `rust_crates_proposed=unassigned_pending_review` (32 rows). All 32 carry `candidate_disposition=route_pending_owner_review`, `verification_status=not_verified`, and empty [routes.csv](../inventory/routes.csv) `verified_owner` (32 of 32). By `semantic_action`: `list_or_index_view` 22, `layout_shell` 8, `api_route_handler` 2; by `file_kind`: `page.tsx` 22, `layout.tsx` 8, `route.ts` 2. No crate is proposed for them in this document; the decision owed is the shell/entry owner (app root, layout, login/product-entry and launch surfaces vs a business owner), recorded per group below as `case_id` + `canonical_url_path`.

- `admin` / `core-review` (13): `T-65495081e52c` `/`; `T-d9bec43bd656` `/` (layout); `T-ffaa38afbad2` `/holdings/[holdingSlug]` (layout); `T-075f5b4b0a3c` `/holdings/[holdingSlug]/[...path]`; `T-3ed7485f2e4a` `/holdings/[holdingSlug]/administration`; `T-121306802b15` `/holdings/[holdingSlug]/administration/approvals`; `T-698de904927c` `/holdings/[holdingSlug]/administration/approvals/history`; `T-92a0b420e2f9` `/holdings/[holdingSlug]/administration/approvals/issues`; `T-0082d3727e2a` `/holdings/[holdingSlug]/administration/approvals/templates`; `T-a1847f4e4cc5` `/holdings/[holdingSlug]/administration/business-readiness`; `T-169f9e42fb02` `/holdings/[holdingSlug]/erpx-management` (layout); `T-4bdde462e138` `/login`; `T-f42e491869a3` `/product-entry`. The 106 sibling `core-review` cases now carry segment crates in [cases.csv](../trace/cases.csv) (§2.1) but still have `verified_owner` empty on 119 of 119.
- `portal` / `customer` (5): `T-0ff7f30fa2bc` `/` (layout); `T-988651010b8c` `/`; `T-e457bd1c3690` `/login`; `T-92ee9c443eea` `/product-entry`; `T-77d3d1206f75` `/public/launch` (handler). Sibling tickets/shell split is recorded in exit-map §7.2 (rejected, left unassigned at that step).
- `legal-portal` / `customer` (5): `T-35c641fcbe58` `/` (layout); `T-6eb0ad5d213b` `/`; `T-1b796968c4de` `/login`; `T-8eeb563c300e` `/product-entry`; `T-b9efe70890cd` `/public/launch` (handler).
- `booking` / `customer` (3): `T-23d2252f1bf2` `/` (layout); `T-9f96cfdbdff3` `/`; `T-34a680a4c677` `/product-entry`. The 3 booking business pages and 1 legal-portal home assigned in exit-map §7.3 (`pms`, `legal`) are not in this set.
- `forms` / `customer` (3): `T-916d45f91855` `/`; `T-cf545db9689d` `/` (layout); `T-e8e07121d931` `/product-entry`. The forms business page assigned to `marketing` in §7.3 is not in this set.
- `account` / `account` (3): `T-5ce38a350364` `/`; `T-9e3157d22597` `/` (layout); `T-54b8f949e0a9` `/product-entry`. The other 14 `account` cases carry `erpx-identity-access-server` (12) or `erpx-legal-server` (2) in §2.1, with `verified_owner` filled on 7 of 17.

Groups sum: 13 + 5 + 5 + 3 + 3 + 3 = 32. Until the lead records a crate and a `verified_owner` for each group, P-ROUTE leg 1 is blocked for these 32 and no other leg can be claimed.

## 5. Replacement-status standing and the counted divergence

Family step-4 standing is documented in exit-map §27 (counted at its HEAD `70f30863dc4801a700a0d11fe44b29b7dacb2876`) and is not restated as proof here: 11 families clean-live by verbatim run block (POS, FINANCE, SALES, PEOPLE, SUPPLY, SUPPORT, LEGAL, MANUFACTURING, SERVICE, RECRUIT, PMS), 2 live-after-fix by lead prose only (CRM §11.6, PROJECTS §18.6 — verbatim re-run blocks still owed), 5 compile-proven with live runs pending (APPS, ASSETS, CUSTOMER, IT, LEARN). Exit-map §27.2 records People/Apps exit proofs 4/4 and Projects exit 4/4 by lane receipt at base `728d0c5818` without restating the §27 rows; this file keeps both statements as documented states. Every family remains adapter-level only: no gateway HTTP proof, no per-case `test_id` wiring, 0 of 1681 verified (§27, unchanged by §27.2).

Residual non-family review lanes (exit-map §2.2/§27 lists; counts re-verified at this HEAD, sum 221): `core-review` 119, `platform-composition_pending_review` 24, `account` 17, `workflow` 17, `identity-access` 9, `billing` 8, `platform-runtime_pending_review` 8, `collaboration` 7, `organization` 4, `files` 3, `operations` 3, `platform-administration` 1, `records` 1. Family-owned cases are the complementary 1460 (1681 − 221). Crate assignment in §2 does not create a family task; the queue was not touched by this lane.

Counted divergence the lead must reconcile: [cases.csv](../trace/cases.csv) `unassigned_pending_review` fell from 173 at the §27 HEAD (exit-map §7 assigned 80 cases from the original 253 at HEAD `8665a490…`, leaving 173; §27 re-counted 173) to 32 at this HEAD, while [routes.csv](../inventory/routes.csv) `verified_owner` filled stayed at 69 (exit-map §7.1) and [background-candidates.csv](../inventory/background-candidates.csv) `owner` filled stayed at 52 (exit-map §8.4). The proposal column moved; the recorded-owner columns did not. Exit-map §7.4 recorded the generator follow-up behind that divergence. At this HEAD `python3 scripts/docs/foundation-trace.py --check` passes (`trace check ok: 1681 cases, 427 alias groups`, container run this lane), so the registers are generator-consistent now; the remaining gap is semantic, not syntactic: 1412 route cases carry a proposed crate with no recorded owner (§1). Step-5 retirement verdict (exit-map §27.1, unchanged by §27.2): NOT executable — 0 verified, 55 `@erpx/platform-workplace` consumers, and the §3 proofs outstanding.

## 6. Reproduction commands and next step

Run in the Foundation container at HEAD `6777bc0fd500ca4a67e1f903b378ca71992503be`. If a reader runs cargo, use the same route with `ERPX_BUN_BIN=/usr/local/bin/bun` and `CARGO_BUILD_JOBS=2` set; never run cargo on the host. This lane ran no cargo (docs-only).

C1 — disposition totals, unassigned groups, partition size (§1, §2, §4):

```bash
export DOCKER_CONTEXT=colima-erpx-foundation ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1
docker-compose -f .devcontainer/foundation/compose.yaml exec -T workspace python3 - <<'PY'
import csv, collections
rows = list(csv.DictReader(open('docs/status/foundation/trace/cases.csv')))
print('cases', len(rows))
print('verification', collections.Counter(r['verification_status'] for r in rows))
print('disposition', sorted(collections.Counter(r['candidate_disposition'] for r in rows).items()))
un = [r for r in rows if r['rust_crates_proposed'] == 'unassigned_pending_review']
print('unassigned', len(un), sorted(collections.Counter((r['legacy_app'], r['review_owner_proposed']) for r in un).items()))
print('by disposition x review groups', len(set((r['candidate_disposition'], r['review_owner_proposed']) for r in rows)))
PY
```

C2 — recorded-owner joins (§1, §2 owner columns):

```bash
docker-compose -f .devcontainer/foundation/compose.yaml exec -T workspace python3 - <<'PY'
import csv
rows = list(csv.DictReader(open('docs/status/foundation/trace/cases.csv')))
rts = {r['source_id']: r for r in csv.DictReader(open('docs/status/foundation/inventory/routes.csv'))}
bgs = {r['source_id']: r for r in csv.DictReader(open('docs/status/foundation/inventory/background-candidates.csv'))}
def filled(r):
    src = rts if r['source_kind'] == 'route' else bgs
    col = 'verified_owner' if r['source_kind'] == 'route' else 'owner'
    x = src.get(r['source_id'])
    return bool(x and x.get(col, '').strip())
print('route joined', sum(1 for r in rows if r['source_kind'] == 'route' and r['source_id'] in rts),
      'filled', sum(1 for r in rows if r['source_kind'] == 'route' and filled(r)))
print('bg joined', sum(1 for r in rows if r['source_kind'] == 'background_candidate' and r['source_id'] in bgs),
      'filled', sum(1 for r in rows if r['source_kind'] == 'background_candidate' and filled(r)))
PY
```

Next step for the lead, in order: (1) record crates + `verified_owner` for the 32 in §4; (2) decide the 23 composition rows plus the runtime bridge (P-JOB-RS leg 5) and the 72 P-STILL groups; (3) run the §3 proof legs per family and wire per-case `test_id` evidence. Nothing in this file retires, deletes or assigns anything by itself.
