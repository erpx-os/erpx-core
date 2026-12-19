# Next.js Exit Obligation Map

Evidence for P05-EXIT-NEXT-MAP, refreshed 2026-12-18 by lane NEXT-EXIT-AUDIT-02 (read-only census, no Cargo run). Previous census 2026-12-17 by MAP-NEXT-EXIT-01.

**Basis.** HEAD `d46e41bcebe64deb8da9415fc12ee826abd6c062` on `codex/erpx-dioxus-foundation`. Prior basis `ce6e6cb7189f31ddf65dd23197f66e64df080f20` (43 commits behind HEAD). Committed counts below are HEAD-only (`git ls-tree`/`git show HEAD:…`/`git grep HEAD`); the working tree is not counted as committed. Working tree at census: 1,054 dirty entries (1,017 modified, 1 deleted, 36 untracked), including `modules/sessions/` (untracked new owner, 9 `.rs`, absent from HEAD and [owners.csv](owners.csv)) and `platform/ui/src/front_access.rs` (untracked). No legacy route file is added or deleted in the working tree: disk census equals HEAD (1,514 app route files). Sources: [GOAL.md:91](../../../../GOAL.md), [AGENTS.md:1](../../../../AGENTS.md), [queue.json](../queue.json) (`P05-EXIT-NEXT-MAP` in_progress; `RUNTIME`/`DEPS`/`BUILD`/`VERIFY` planned; all 18 families `-01` done, `-02`/`-03`/`-05` review, `-04` done for CUSTOMER/FINANCE/IT/LEGAL/MANUFACTURING/PEOPLE), [cases.csv](../trace/cases.csv) (1,681 cases), [routes.csv](routes.csv) (1,513 rows), [background-candidates.csv](background-candidates.csv) (168 rows), [owners.csv](owners.csv) (40 rows: 39 module servers + platform-runtime), and a fresh HEAD census. Registers [routes.csv](routes.csv), [cases.csv](../trace/cases.csv), [background-candidates.csv](background-candidates.csv), and [owners.csv](owners.csv) have zero diff `ce6e6cb718..HEAD`. State definitions unchanged: **verified** = `verification_status=verified` and signoff complete; **retired** = legacy file absent at HEAD; **replaced** = replacement exists and per-obligation equivalence evidence exists (`test_id`/`evidence` non-empty in the register); **mapped** = stable ID, owner, and proposed crate/path named, not proven; **unknown** = unassigned crate or no register entry. Queue `-04` done (below) is slice-level acceptance recorded in delivery docs; it does not meet the per-route `replaced` definition, so replaced remains 0. Test pass counts cited from delivery docs were not re-run in this lane (no Cargo).

**Result (before 2026-12-17 → after HEAD `d46e41bceb`, committed).** Legacy surface is unchanged: 1,513 registered app routes, 1,514 app route files on disk (1,423 `page.tsx` / 50 `route.ts` / 41 `layout.tsx`), 168 workplace route files, 62 `route.ts` handlers in total, 168 background candidates, and 87 `next`/`react` manifests (71 `next`, 69 `react`, 87 either) — all identical before/after. Rust replacement code grew inside the same files: products UI 115,622 → 121,589 HEAD lines (+5,967, same 85 `src/*.rs` files in 24 crates), module servers 5,838 → 5,841 `.rs` (+3; working tree 5,871 uncommitted), `platform/ui` 4 → 5 `.rs` (+`tokens.rs`). Queue verification advanced outside the registers: `-04` done 0 → 6 families. Retired/replaced/verified by the register definitions remain 0 in every category. Two prior-map accounting errors are corrected: handlers are 62, not 59 (the 3 `products/*/ui` duplicates were omitted), and [owners.csv](owners.csv) has 40 rows, not 39 (39 module servers + platform-runtime; 40 already at the prior basis).

| Census (committed HEAD) | Before (2026-12-17) | After (`d46e41bceb`) | Delta |
| --- | ---: | ---: | ---: |
| Registered app routes ([routes.csv](routes.csv)) | 1,513 | 1,513 | 0 |
| App route files on disk (`page.tsx`/`route.ts`/`layout.tsx`) | 1,514 (1,423/50/41) | 1,514 (1,423/50/41) | 0 |
| Workplace route files (`platform/workplace/src/routes`) | 168 (152/9/7) | 168 (152/9/7) | 0 |
| `route.ts` handlers, all trees | 59 claimed (62 actual) | 62 (apps 50, workplace 9, products 3) | 0 files; +3 accounted |
| Background candidates | 168 | 168 | 0 |
| Cases ([cases.csv](../trace/cases.csv)) | 1,681 | 1,681 | 0 |
| `next`/`react` manifests (of 121) | 87 (71/69) | 87 (71/69) | 0 |
| Module server `.ts` files (39 owners) | 4,424 | 4,424 | 0 |
| Module server `.rs` files (committed) | 5,838 at basis HEAD | 5,841 | +3 |
| Products UI `src/*.rs` files / HEAD lines (24 crates) | 85 / 115,622 | 85 / 121,589 | 0 / +5,967 |
| `platform/ui` `.rs` beside TS | 4 | 5 | +1 |
| Files importing `next` (`from "next…"`/`from 'next…'`, union) | 1,433 claimed | 1,449 (456 double + 997 single, overlap 4) | +16 files |
| Auth-consumer TS files (import `@erpx/identity-access*`) | not counted | 2,378 | new census |
| TS files importing `next/headers` | not counted | 350 | new census |
| Queue `-04` done families | 0 | 6 | +6 |
| Retired / replaced / verified (register definitions) | 0 / 0 / 0 | 0 / 0 / 0 | 0 |

**Counts per retirement state** (units differ by category: cases, route files, manifests, owner trees, files):

| Category | mapped | replaced | verified | retired | unknown |
| --- | ---: | ---: | ---: | ---: | ---: |
| App routes (register) | 1,481 | 0 | 0 | 0 | 32 |
| Workplace routes | 0 | 0 | 0 | 0 | 168 |
| Launcher disk-only route | 0 | 0 | 0 | 0 | 1 |
| Background candidates | 168 | 0 | 0 | 0 | 0 |
| `next`/`react` manifests | 87 | 0 | 0 | 0 | 0 |
| TS server trees (owners incl. platform-runtime) | 40 | 0 | 0 | 0 | 0 |
| TS platform UI trees | 5 | 0 | 0 | 0 | 0 |
| Build/deploy files | 88 | 0 | 0 | 0 | 0 |
| **Total (prior categories, mixed units)** | **1,869** | **0** | **0** | **0** | **201** |
| Memo: auth-consumer TS files (new census, not in total) | 2,378 | 0 | 0 | 0 | 0 |

Build/deploy moved 89 → 88 only because the `ops/macos` reference-file count is now reproducible (19 by case-insensitive `next`/`standalone`/`:3100`/`:3101` at HEAD; the prior 20 stated no method — bare `3100`/`3101` gives 23, `next` alone gives 15). Every other build/deploy file is identical at HEAD.

## 1. App routes under `apps/<app>/src/app` — 1,513 registered + 1 disk-only

Stable IDs per file are `source_id` (`L-*`) in [routes.csv](routes.csv) and `case_id`/`source_id` (`T-*`/`L-*`) in [cases.csv](../trace/cases.csv), filtered by `legacy_app`. HEAD census matches the register in all 21 apps except `launcher` (88 on disk vs 87 registered); per-app counts are byte-identical before/after. `git diff ce6e6cb718..HEAD -- apps/` touches only `apps/launcher/src/assets.rs` (Rust). Consumers for every row: the `:3100` dev gateway and Holding hosts, workplace presenters, and `modules/*/ui` canonical routes re-exported by the app (618 `page.tsx` under `modules/*/ui/src/routes` at HEAD in 10 owners: finance 265, pms 97, sales 85, legal 70, support 27, assets 20, manufacturing 22, pos 18, projects 13, inventory 1). Replacement column gives the committed Dioxus crate (`products/*/ui` or `ui-dioxus`, HEAD `src` lines) and launcher Shell mount (`apps/launcher/src/<product>.rs` + `main.rs` product match at HEAD, 21 `.rs` files / 4,295 lines). Line counts prove code exists, not per-route equivalence: [routes.csv](routes.csv) still has `test_id`, `evidence`, `permission`, `business_outcome`, `target_path`, and `reason_if_retired` empty on 1,513 of 1,513 rows, `assessment` is `pending_owner_review` on all 1,513, and all 1,681 cases remain `not_verified`/`pending_owner_review`.

| Obligation | Path (files) | Owner product | Replacement (committed HEAD) | Consumers | State |
| --- | --- | --- | --- | --- | --- |
| NEXT-ROUTE-account | `apps/account/src/app/**` (17: 13p/3h/1l) | account | `products/account/ui` (3 `src/*.rs`, 1,332 lines); identity-access 12, legal 2 | gateway; account presenters | mapped 14, unknown 3 |
| NEXT-ROUTE-admin | `apps/admin/src/app/**` (174: 169/2/3) | core-review 119 + it 55 | `products/admin/ui-dioxus` (3, 813 lines); identity-access 58, billing 31, organization 25, agent 22, brand 12, commercial 6, platform-admin 3, work-projection 1, collaboration/pms/pos 1 ea. | gateway; Shell admin | mapped 161, unknown 13 |
| NEXT-ROUTE-assets | `apps/assets/src/app/**` (28: 24/2/2) | assets | `products/assets/ui` (3, 3,712 lines); `erpx-assets-server` | gateway; presenters | mapped 28 |
| NEXT-ROUTE-booking | `apps/booking/src/app/**` (7: 5/0/2) | customer | `products/booking/ui` (3, 3,719 lines) + `products/customer/ui/src/booking.rs`; `erpx-pms-server` 4 | gateway; public booking | mapped 4, unknown 3 |
| NEXT-ROUTE-finance | `apps/finance/src/app/**` (274: 270/2/2) | finance | `products/finance/ui` (3, 8,901 lines); `erpx-finance-server`; queue FINANCE-04 done (slice, §8) | gateway; `modules/finance/ui` (265 routes) | mapped 274 |
| NEXT-ROUTE-forms | `apps/forms/src/app/**` (4: 3/0/1) | customer | `products/forms/ui` (3, 953 lines) + `products/customer/ui/src/forms.rs`; marketing 1 | gateway; public forms | mapped 1, unknown 3 |
| NEXT-ROUTE-launcher | `apps/launcher/src/app/**` (87: 83/2/2) | apps | `products/apps/ui-dioxus` (5, 7,565 lines); collaboration+operations | gateway; `apps/launcher/src/main.rs` Shell | mapped 87 |
| NEXT-ROUTE-launcher-sso | `apps/launcher/src/app/sso/start/route.ts` (1) | apps (unregistered) | none in register | SSO start | **unknown 1** |
| NEXT-ROUTE-learn | `apps/learn/src/app/**` (25: 21/2/2) | learn | `products/learn/ui-dioxus` (3, 5,331 lines); `erpx-learning-server` | gateway; presenters | mapped 25 |
| NEXT-ROUTE-legal | `apps/legal/src/app/**` (78: 74/2/2) | legal | `products/legal/ui` (3, 3,094 lines); `erpx-legal-server`; queue LEGAL-04 done (slice) | gateway; presenters | mapped 78 |
| NEXT-ROUTE-legal-portal | `apps/legal-portal/src/app/**` (7: 5/1/1) | customer | `products/legal-portal/ui-dioxus` (3, 1,052 lines) + `products/customer/ui/src/legal_portal.rs`; legal 2 | gateway; public enroll | mapped 2, unknown 5 |
| NEXT-ROUTE-manufacturing | `apps/manufacturing/src/app/**` (31: 27/2/2) | manufacturing | `products/manufacturing/ui` (3, 4,197 lines); queue MANUFACTURING-04 done (slice) | gateway; presenters | mapped 31 |
| NEXT-ROUTE-people | `apps/people/src/app/**` (111: 107/2/2) | people | `products/people/ui-dioxus` (3, 3,451 lines); benefits+people-payroll; queue PEOPLE-04 done (slice) | gateway; presenters | mapped 111 |
| NEXT-ROUTE-pms | `apps/pms/src/app/**` (232: 221/8/3) | pms | `products/pms/ui` (3, 3,073 lines); `erpx-pms-server` | gateway; front-desk presenters | mapped 232 |
| NEXT-ROUTE-portal | `apps/portal/src/app/**` (8: 6/1/1) | customer | `products/portal/ui-dioxus` (3, 2,385 lines) + `products/customer/ui/src/public_route.rs`; customer-authority 2, customer-360+authority 1, support 1 | gateway; portal presenters | mapped 3, unknown 5 |
| NEXT-ROUTE-pos | `apps/pos/src/app/**` (153: 142/8/3) | pos | `products/pos/ui` (3, 2,883 lines); `erpx-pos-server` | gateway; front-desk presenters | mapped 153 |
| NEXT-ROUTE-projects | `apps/projects/src/app/**` (21: 17/2/2) | projects | `products/projects/ui` (3, 4,907 lines); `erpx-projects-server` | gateway; presenters | mapped 21 |
| NEXT-ROUTE-recruit | `apps/recruit/src/app/**` (23: 19/2/2) | recruit | `products/recruit/ui-dioxus` (3, 6,050 lines); `erpx-talent-server` | gateway; presenters | mapped 23 |
| NEXT-ROUTE-sales | `apps/sales/src/app/**` (93: 89/2/2) | sales 87 + crm 6 | `products/sales/ui` (3, 3,764 lines) + `products/crm/ui` (3, 3,849 lines); sales+crm servers | gateway; `modules/{sales,crm}/ui` | mapped 93 |
| NEXT-ROUTE-service | `apps/service/src/app/**` (24: 20/2/2) | service | `products/service/ui-dioxus` (3, 6,642 lines); `erpx-field-service-server` | gateway; presenters | mapped 24 |
| NEXT-ROUTE-supply | `apps/supply/src/app/**` (81: 77/2/2) | supply | `products/supply/ui-dioxus` (3, 6,005 lines); inventory+procurement+quality | gateway; presenters | mapped 81 |
| NEXT-ROUTE-support | `apps/support/src/app/**` (35: 31/2/2) | support | `products/support/ui` (3, 8,028 lines); `erpx-support-server` | gateway; presenters | mapped 35 |

Additional committed replacement crates with no dedicated app row: `products/customer/ui` (8 `src/*.rs`, 11,447 lines; queue CUSTOMER-04 done slice) and `products/it/ui` (9, 18,436 lines — largest product crate; queue IT-04 done slice). Surface split (all 1,513): detail 933, list/index 425, settings 59, API handler 49, layout 41, create 6. `verified_owner` is populated on only 69 rows (identity-access 36, organization 25, pms 3, legal 2, marketing 1, customer-authority variants 3); `rust_crates_proposed` is non-empty on all 1,681 cases, so the 32 unknown above remain the prior owner-join gaps (account 3, admin 13, booking 3, forms 3, legal-portal 5, portal 5), not empty proposed-crate cells. TS siblings still beside 8 Dioxus crates at HEAD: `products/account/ui` (11 `.ts`/`.tsx` incl. the 2 handlers in §2), `products/booking/ui` (3), `products/forms/ui` (1); TS-only UI siblings remain for admin (166), supply (75), apps (78), people (104), learn (17), recruit (15), service (17), portal (5), legal-portal (1).

## 2. API handlers — 62 `route.ts` files at HEAD (apps 50 + workplace 9 + products 3)

Non-overlapping partition of all 62 (sums exactly; the prior rows overlapped and omitted products):

| Obligation | Path (files) | Owner | Replacement | Consumers | State |
| --- | --- | --- | --- | --- | --- |
| NEXT-API-launch/continue | `apps/{account,admin,assets,finance,launcher,learn,legal,manufacturing,people,pms,pos,projects,recruit,sales,service,supply,support}/src/app/{launch,account/launch,admin/launch,account/continue}/route.ts` (33) | per app (register `api_route_handler`) | Rust gateway launch/continue in `platform/composition` (501 `.rs` at HEAD; no per-file join) + launcher Shell mounts | every app sign-in/launch flow | mapped (in §1 counts) |
| NEXT-API-front-icons | `apps/{pms,pos}/src/app/front-access/icon/[size]/route.ts`, `.../front-access/manifest.webmanifest/route.ts`, `.../front/[holdingSlug]/[companySlug]/[app]/{apple-icon.png,icon/[size],logo,manifest.webmanifest}/route.ts` (12) | pms, pos | same 6 patterns in workplace (below); candidate single Rust handler (§8) | front-desk PWA/icon resolution | mapped |
| NEXT-API-workplace | `platform/workplace/src/routes/launch/route.ts`, `public/launch/route.ts`, `sso/start/route.ts`, `front-access/{icon/[size],manifest.webmanifest}/route.ts`, `front/[holdingSlug]/[companySlug]/[app]/{apple-icon.png,icon/[size],logo,manifest.webmanifest}/route.ts` (9) | platform-workplace | `apps/launcher/src/main.rs` Shell (candidate, unmapped per file) | Holding shell, SSO, front desk | unknown |
| NEXT-API-products-duplicates | `products/account/ui/src/routes/account/launch/route.ts`, `products/account/ui/src/routes/legal-portal/continue/route.ts`, `products/admin/ui/src/routes/admin/launch/route.ts` (3) | account, admin | `products/account/ui` Rust + `products/admin/ui-dioxus` Rust (§8) | product-assembly route trees | mapped |
| NEXT-API-account-extra | `apps/account/src/app/account/device-return/route.ts`, `apps/account/src/app/legal-portal/continue/route.ts` (2) | account | identity-access/legal crates (proposed) | account flows | mapped |
| NEXT-API-public-launch | `apps/legal-portal/src/app/public/launch/route.ts`, `apps/portal/src/app/public/launch/route.ts` (2) | customer | `products/customer/ui/src/public_route.rs` + launcher `customer.rs` mount (§8) | public entry | mapped 2, unknown 1 (workplace twin in workplace row) |
| NEXT-API-launcher-sso | `apps/launcher/src/app/sso/start/route.ts` (1) | apps (unregistered) | workplace `sso/start` twin only | SSO start | **unknown 1** |

Auth surface (new explicit census): the 44 auth-ish handlers are launch/continue 33 + account-extra 2 + apps public-launch 2 + apps sso 1 + workplace launch/public/sso 3 + products duplicates 3. TS auth consumers at HEAD: 2,378 `.ts`/`.tsx` files import `@erpx/identity-access*` (2,472 all tracked files; dominant imports are `WorkContext`/`requireWorkContext`/`publicScope` from `@erpx/identity-access-server/public/authorization` and `hasPermission`/`requirePermission` checks), and 350 `.ts`/`.tsx` files import `next/headers`. The Rust replacement owner exists (`modules/identity-access/server`, HEAD 373 `.rs` beside 391 `.ts`) but every TS consumer still resolves authorization through the TS public barrels, so no auth consumer is retired.

## 3. Routes under `platform/workplace` — 168 files, 0 in the case register

Unchanged before/after (exact-basename census at HEAD: 152 `page.tsx`, 9 `route.ts`, 7 `layout.tsx`). No `cases.csv` row has a `platform/workplace` source path (0 of 1,681). IDs below are assigned by this inventory. Consumers at HEAD: 2,025 `.ts`/`.tsx` files import `@erpx/platform-workplace` (2,124 all tracked files; prior map claimed 2,028 without stating the file filter). App routes delegate layouts/presenters here (e.g. holdings layout, `_presenters/<owner>/screen.tsx`); `platform/workplace/src` holds 604 `.tsx` + 39 `.ts` + 0 `.rs` at HEAD.

| Obligation | Path | Owner | Replacement | Consumers | State |
| --- | --- | --- | --- | --- | --- |
| WP-ROOT | `platform/workplace/src/routes/{page,layout,login,access,choose-work-role,work-role,product-entry,onboarding,marketing,dev/ui,legal-portal/enroll}/page.tsx`, `book/[holdingSlug]/layout.tsx`, `launch/route.ts`, `public/launch/route.ts`, `sso/start/route.ts` (15) | platform-workplace | `platform/ui` + launcher Shell (partial, unmapped) | gateway entry, SSO, role choice | unknown 15 |
| WP-FRONT-ACCESS | `platform/workplace/src/routes/front-access/{layout,page,login,forgot-password,reset-password,verify-email}/…`, `front-access/icon/[size]/route.ts`, `front-access/manifest.webmanifest/route.ts` (8) | platform-workplace | none registered | front-desk sign-in | unknown 8 |
| WP-FRONT | `platform/workplace/src/routes/front/[holdingSlug]/[companySlug]/[app]/**` (118: 114 pages incl. 32 `records/…/page.tsx`, 4 handlers) — sections cashier, sale, housekeeping, today, reservations, history, night-audit, rooms, kitchen, shifts, guest-accounts, notifications, holding, front-desk across app/holding/branch/department scopes | platform-workplace / pms+pos front | `products/{pms,pos}/ui` (candidate only) | PMS/POS front desk in every Holding | unknown 118 |
| WP-HOLDINGS | `platform/workplace/src/routes/holdings/[holdingSlug]/**` (27: 23 pages, 4 layouts) — `@record/{[...path],overtime/…,tasks/…,customers-sales/…}`, `collaboration`, `customers-sales`, `hospitality`, `insights`, `people-organization`, `posts`, `profiles`, `record-details`, `services`, `tasks`, `overtime`, `erpx-management` layout, `_presenters/{pms,manage-erpx}/layout` | platform-workplace | `platform/ui` FoundationScreen (sample only) | Holding frames for all apps | unknown 27 |

`platform/ui/src` at HEAD: 5 `.rs` (10,534 lines: `account_recovery`, `aurora`, `foundation`, `lib`, `tokens` — `tokens.rs` added since the prior basis) beside 30 `.tsx` + 5 `.ts`. The untracked working-tree `front_access.rs` would make 6 `.rs` on disk; it is not committed and not counted above.

## 4. Background jobs — 168 candidates (`J-*`/`T-*` in registers)

Register byte-identical before/after. Suffixes: `.rs` 82, `.ts` 75, `.tsx` 11. Dispositions: `owner_reviewed_job` 70, `still_needs_review` 72, `contract_only` 12, `likely_false_positive` 14 (incl. the 8 mirrored `page.tsx` files under `apps/projects` + `modules/projects/ui`). Every row has a proposed crate; `test_id` is empty on 168 of 168 rows; none is verified. Owner below is derived from `source_path` (the `owner` column is populated on only 52 rows). Consumers: the TS jobs chain in §6 and `platform/composition` cycles (separate mount register: 72 job lines at baseline `d1f9fee6`, no join key; [mounts/inventory.json](../mounts/inventory.json) unchanged, 1,897 route lines + 72 job lines). Committed Rust job code exists at scale (`platform/composition/src`: 501 `.rs` at HEAD; owner `.rs` workers among the 82 `.rs` candidates) but the live drain is still TS (§6), so no candidate is replaced.

| Obligation | Owner (count, disposition split) | Proposed crate → replacement path | State |
| --- | --- | --- | --- |
| NEXT-JOB-people-payroll | people-payroll (55: 46 needs-review, 7 reviewed, 2 contract) | `erpx-people-payroll-server` → `modules/people-payroll/server` (HEAD 516 `.rs` / 511 `.ts`) | mapped 55 |
| NEXT-JOB-platform-composition | platform-composition (24: 23 reviewed, 1 needs-review) | `erpx-platform-composition` → `platform/composition` | mapped 24 |
| NEXT-JOB-workflow | workflow (17: 13/2/2) | `erpx-workflow-server` → `modules/workflow/server` (167/149) | mapped 17 |
| NEXT-JOB-identity-access | identity-access (9: 5/4) | `erpx-identity-access-server` (373/391) | mapped 9 |
| NEXT-JOB-projects | projects (9: 2 needs-review, 7 false-positive) + lane_projects (4 false-positive) | `erpx-projects-server` (105/70) | mapped 13 |
| NEXT-JOB-billing | billing (8: 3/5) | `erpx-billing-server` (138/45) | mapped 8 |
| NEXT-JOB-platform-runtime | platform-runtime (8: 6 reviewed, 2 contract) | `erpx-platform-runtime-server` → `platform/runtime/server` | mapped 8 |
| NEXT-JOB-collaboration | collaboration (7: 2/4/1) | `erpx-collaboration-server` (227/313) | mapped 7 |
| NEXT-JOB-legal | legal (7: 5/2) | `erpx-legal-server` (242/163) | mapped 7 |
| NEXT-JOB-organization | organization (4: 2/2) | `erpx-organization-server` (144/218) | mapped 4 |
| NEXT-JOB-files / operations | files (3: 2/1), operations (3: 2 reviewed, 1 contract) | files/operations servers (355/175, 120/115) | mapped 6 |
| NEXT-JOB-learning / talent | learning (2 false-positive), talent (2 needs-review) | learning/talent servers (34/34, 70/26) | mapped 4 |
| NEXT-JOB-singletons | field-service, finance, inventory, platform-administration (false-positive), pms, records (1 ea.) | respective `erpx-*-server` crates | mapped 6 |

## 5. `next` / `react` declarations — 87 of 121 manifests (HEAD)

Zero manifest diff `ce6e6cb718..HEAD`. `next` in 71 files (70 × `16.4.3`, root only `16.4.6`), `react` in 69 (all `19.3.1`), `react-dom` in 25. No manifest is removable today; each is an obligation of `P05-EXIT-NEXT-RUNTIME` (runtime) or `P05-EXIT-NEXT-DEPS` (business TS). State for every manifest below: **mapped**.

| Obligation | Manifests |
| --- | --- |
| NEXT-DEPS-trio (25) | `package.json`, `platform/workplace/package.json`, `modules/{collaboration,records}/ui/package.json`, `apps/{account,admin,assets,booking,finance,forms,launcher,learn,legal,legal-portal,legal,manufacturing,people,pms,portal,pos,projects,recruit,sales,service,supply,support}/package.json` (21) |
| NEXT-DEPS-next+react (28) | `modules/{assets,benefits,brand,commerce,crm,files,finance,inventory,legal,manufacturing,organization,people-payroll,pms,pos,projects,quality,records,sales,support,work-projection}/ui/package.json`, `modules/{identity-access,people-payroll,work-projection}/server/package.json`, `modules/identity-access/ui/package.json`, `platform/{front,runtime/ui,shared/ui,ui}/package.json`, `products/apps/ui/package.json` |
| NEXT-DEPS-next-only (18) | `modules/{billing,finance,projects,quality,sales,talent}/server/package.json`, `modules/workflow/ui/package.json`, `products/{account,admin,booking,forms,learn,legal-portal,people,portal,recruit,service,supply}/ui/package.json` |
| NEXT-DEPS-react-only (16) | `modules/{agent,billing,commercial,customer-360,customer-authority,field-service,learning,marketing,operations,platform-administration,procurement,talent}/ui/package.json`, `modules/identity-access/iam-ui/package.json`, `modules/{organization,records}/server/package.json`, `platform/contracts/package.json` |

The remaining 34 manifests declare neither. Consumers of the 87: Bun workspace installs (`workspaces` globs in root `package.json`) and every `next build`/`dev` run. Note the split-brain crates: `products/{account,booking,forms}/ui` declare `next` (above) while also carrying a committed Dioxus `Cargo.toml` — both stacks are live in the same package directory.

## 6. TypeScript business-runtime entry points

| Obligation | Path | Owner | Replacement | Consumers | State |
| --- | --- | --- | --- | --- | --- |
| NEXT-TS-jobs-chain | `scripts/local/dev-jobs.ts` (47 lines) → `scripts/local/jobs.ts` (120 lines, retains TS drains) → `platform/runtime/server/src/adapters/runtime/jobs.ts` (307 lines) | platform-runtime | native `erpx-server jobs` families in `platform/composition` + owner Rs jobs | root `dev:jobs` script; outbox drains | mapped |
| NEXT-TS-servers | `modules/<owner>/server/src/**/*.ts` — HEAD 4,424 `.ts` beside 5,841 `.rs` across 39 module owners (disk working tree 5,871 `.rs` uncommitted, +30 net); largest `.ts`: finance 523, people-payroll 511, identity-access 391, collaboration 313, organization 218, commerce 217, files 175, pms 169, work-projection 169, legal 163, inventory 157, workflow 149, operations 115, pos 114; smallest: brand 13, customer-360 19, assets 24, benefits 25, maintenance 26, planning 26, platform-administration 36, customer-authority 37; only field-service has 0 `.ts` (93 `.rs`) | each module owner | sibling `erpx-*-server` Rust crate (`modules/<owner>/server/Cargo.toml`, all 39 module owners in [owners.csv](owners.csv) + platform-runtime row = 40 rows) | presenters via `@erpx/*-server/public/*` (public `.ts` counts 0–183/owner), jobs chain | mapped 39 trees (+platform-runtime) |
| NEXT-TS-platform-runtime | `platform/runtime/server/src` (HEAD 175 `.ts`, 100 `.rs`) | platform-runtime | `platform/runtime/server` Rust | workplace routes, jobs chain, gateway | mapped |
| NEXT-TS-workplace | `platform/workplace/src` (604 `.tsx`, 39 `.ts`, 0 `.rs`) incl. presenters/screens | platform-workplace | `platform/ui` Dioxus (HEAD 5 `.rs`) + launcher | all app routes (2,025 importer `.ts`/`.tsx` files) | mapped |
| NEXT-TS-platform-ui | `platform/front/src` (6 `.tsx`), `platform/ui/src` (30 `.tsx`, 5 `.ts` beside HEAD 5 `.rs`), `platform/contracts/src` (36 `.ts`), `platform/shared/ui/src` (56 `.ts`/`.tsx`), `platform/shared/server/src` (6 `.ts`, 13 `.rs`) | platform | Dioxus `platform/ui`; Rust shared server | front desk, contracts consumed by routes | mapped 5 trees |

1,449 `.ts`/`.tsx` files contain a `from "next…"`/`from 'next…'` import at HEAD (456 double-quoted files + 997 single-quoted files, overlap 4; prior claim 1,433 = 448 + 985 counted separately with no overlap stated). HEAD per-owner server counts (`.rs`/`.ts`): finance 617/523, people-payroll 516/511, identity-access 373/391, files 355/175, inventory 253/157, legal 242/163, collaboration 227/313, pms 218/169, commerce 190/217, work-projection 177/169, workflow 167/149, organization 144/218, billing 138/45, records 133/73, crm 129/49, operations 120/115, pos 140/114, support 110/73, platform-administration 107/36, projects 105/70, sales 98/50, customer-authority 94/37, field-service 93/0, agent 91/49, ecommerce 91/24, manufacturing 91/51, procurement 90/72, assets 53/24, benefits 46/25, brand 46/13, commercial 83/57, customer-360 68/19, learning 34/34, maintenance 65/26, manage-erpx 69/47, marketing 86/67, planning 46/26, quality 66/47, talent 70/26. Every module owner has a committed Rust server crate and a committed TS server tree (39/39 package.json + Cargo.toml pairs at HEAD); exactly 1 of 39 (field-service) is Rust-only in `src`.

## 7. Legacy build and deployment scripts/config

All files below exist at HEAD with identical counts before/after (only the `ops/macos` reference count changed method, §7 row NEXT-DEPLOY-macos).

| Obligation | Path | Replacement | Consumers | State |
| --- | --- | --- | --- | --- |
| NEXT-BUILD-root | `next.config.ts`, `turbo.json`, `tsconfig.json`, `tsconfig.base.json`, root `package.json` scripts `dev` (`bun scripts/assets/prepare-pdf-assets.ts && bun scripts/local/dev.ts`), `build`, `start` (= `node .next/standalone/server.js`), `preview`, `deploy:build`, `dev:jobs` | Dioxus web/macOS builds (EXIT-VERIFY, planned) | dev gateway `:3100`, production `3101` | mapped |
| NEXT-BUILD-apps | `apps/*/next.config.mjs` (21), `apps/*/src/proxy.ts` (21), `apps/*/package.json` `dev`/`build`/`typecheck`/`lint` via `scripts/local/app-task.ts` | per-product Dioxus crates in §1 | every app dev/build | mapped |
| NEXT-BUILD-dev-boot | `scripts/local/{dev,dev-gateway,holding-gateway,workspace-gateway-runtime,compiled-workspace-gateway,prepare-next-development,app-task,app-next-config,app-proxy}.ts`, `scripts/local/prewarm-apps.mjs` (10) | Rust gateway/dev-container flow | `bun run dev` | mapped |
| NEXT-BUILD-release | `scripts/local/{build-release,isolated-app-build,build-cache,dev-cache,app-artifact-cache,copy-release-artifact,prepare-workspace-release,workspace-release-gateway,workspace-release-jobs,workspace-release-manifest,contributor-webpack-cache}.ts` (11) | Dioxus release builds | `deploy:build`, release installs | mapped |
| NEXT-BUILD-ci | `.github/workflows/nextjs.yml` (sole workflow) | final-CI gate workflow (deferred to P08) | push/PR/acceptance CI | mapped |
| NEXT-DEPLOY-macos | `ops/macos/{install,install-staging,upgrade-front-staging}.py`, `ops/macos/{install-local-api,migrate-dev-tunnel}.sh`, `ops/macos/{upgrade,package,verify}-launcher-preview.sh` + docs (`holding-development.md`, `product-development.md`, `staging.md`, `front-apps.md`); 19 of 39 files under `ops/macos` contain `next`/`standalone`/`:3100`/`:3101` (case-insensitive) at HEAD | macOS Dioxus install (EXIT-VERIFY) | staging/prod installs, tunnels | mapped |
| NEXT-OPS | `ops/observability/nextjs-alerts.yml`, `ops/runbooks/nextjs-{incident,recovery}.md` (3) | Rust-service alerts/runbooks | operations | mapped |

No `wrangler*`, `open-next*`, or `vercel.json` file exists at depth ≤ 3 at HEAD outside `node_modules`/`target`.

## 8. Next 10 retirement candidates (ranked; evidence is committed HEAD code)

Ranking: smallest live legacy surface first where the committed Rust replacement is already complete or one-to-one, then queue `-04`-done slices by documented test counts and HEAD lines. “Evidence” means committed Rust paths at HEAD `d46e41bceb` (not working-tree WIP). Every candidate still needs its listed gate before deletion; none is retired by this map. Test counts are as recorded in the cited delivery docs (lead acceptance updates, 2026-12-17); this lane ran no Cargo.

| Rank | Candidate (files) | Committed Rust replacement evidence | Remaining gate |
| ---: | --- | --- | --- |
| 1 | `modules/field-service/server/package.json` TS declaration (1 manifest; `src` already 0 `.ts`) | Only Rust-only module server at HEAD: `erpx-field-service-server` 93 `.rs` / 0 `.ts` in `modules/field-service/server/src`; `products/service/ui-dioxus` 6,642 HEAD lines + launcher `service.rs` mount | Importer audit for any `@erpx/field-service-server` TS entry; SERVICE `-02`–`-05` still review |
| 2 | Products TS handler duplicates (3 files): `products/account/ui/src/routes/account/launch/route.ts`, `products/account/ui/src/routes/legal-portal/continue/route.ts`, `products/admin/ui/src/routes/admin/launch/route.ts` | `products/account/ui` Rust (3 `src/*.rs`, 1,332 lines, `tests/screen_tests.rs` at HEAD) and `products/admin/ui-dioxus` (3, 813 lines) sit in the same package dirs; apps twins remain as fallback | Prove launcher account/admin mounts cover launch/continue, then delete the 3 TS files (keep apps handlers until §2 launch/continue retires) |
| 3 | Front icon/manifest handlers (18 files: 6 patterns × `apps/pms` + `apps/pos` + `platform/workplace`) | Three identical trees at HEAD (12 app + 6 workplace handlers listed in §2); `products/pms/ui` 3,073 lines + `products/pos/ui` 2,883 lines; launcher Shell (`apps/launcher/src/main.rs` product match, `pms.rs`/`pos.rs`) | One Rust gateway/launcher handler for all 6 patterns + PWA/manifest cache check in PMS and POS Shells |
| 4 | `apps/launcher/src/app/sso/start/route.ts` (1 file, unregistered) | Workplace twin `platform/workplace/src/routes/sso/start/route.ts` at HEAD; launcher Shell SSO entry via `apps/launcher/src/main.rs` | Register the file first ([routes.csv](routes.csv) 1,513 excludes it), then retire both copies together |
| 5 | `apps/booking` app (7 files: 5 pages, 0 handlers, 2 layouts) | `products/booking/ui` (3 `src/*.rs`, 3,719 lines + tests at HEAD) and `products/customer/ui/src/booking.rs` (2,279 lines); quote-to-reserve wiring committed `7070d39dc7` in HEAD history; launcher `customer.rs`/`catalog.rs` mounts | Live reserve round trip (screen → PMS server → PostgreSQL → re-read) with allowed/denied roles; CUSTOMER delivery still lists booking catalog as absent remainder |
| 6 | `apps/forms` app (4 files: 3 pages, 0 handlers, 1 layout) | `products/forms/ui` (3, 953 lines) + `products/customer/ui/src/forms.rs` (1,206 lines); smallest app surface in the register | Form-submission write round trip (currently read-pattern only); delete the 1 remaining `products/forms/ui` TS page in the same change |
| 7 | `apps/legal-portal` + `apps/portal` public surfaces (15 files: 11 pages, 2 handlers, 2 layouts) | `products/customer/ui/src/public_route.rs` (864 lines) + `legal_portal.rs` (1,509 lines); launcher `apps/launcher/src/customer.rs` parses/scopes `PublicRoute` at HEAD; `products/legal-portal/ui-dioxus` 1,052 lines + `products/portal/ui-dioxus` 2,385 lines | Enroll/portal write journeys + ticket surfaces absent per CUSTOMER delivery blockers; live guest/denied cases owed |
| 8 | Projects worker-page mirrors (8 `page.tsx` mirrored under `apps/projects` + `modules/projects/ui`; 13 background rows incl. 11 false-positives) | `products/projects/ui` (3 `src/*.rs`, 4,907 lines + tests at HEAD); canonical TS pages `modules/projects/ui` (13) already counted in §1 | Choose canonical tree, delete mirror copies, and clean the 14 `likely_false_positive` register rows (no runtime risk; register hygiene + 8 fewer legacy files) |
| 9 | Finance journal/invoice slice (J09 journals + J10 invoices list/record files under `apps/finance` + `modules/finance/ui` subset of 265 canonical pages) | `products/finance/ui` (3 `src/*.rs`, 8,901 lines); [p05-finance.md](../delivery/p05-finance.md) lead acceptance: 88 unit + 28 integration passed (documented, not re-run here); queue FINANCE-04 done | Live gateway/PostgreSQL round trip (incl. writes — slice is read-only); missing `GET /finance/invoices/{id}`; secondary-book list/detail mismatch; 401/403 copy conflation |
| 10 | Customer directory/document slice (directory list/timeline + portal document list/open implemented in `products/customer/ui`) | `products/customer/ui` (8 `src/*.rs`, 11,447 lines); [p05-customer.md](../delivery/p05-customer.md) lead acceptance: 53 unit + 23 integration passed (documented); queue CUSTOMER-04 done; launcher `customer.rs` mount at HEAD | Cursor/coverage field drops (`TimelinePage` discards `coverage`/`limitations`), missing portal document-detail route, all write commands absent, live round trip owed |

Immediately below the cut, same evidence class as ranks 9–10 (queue `-04` done slices, documented tests, live trip owed): IT entries/assignments (`products/it/ui` 18,436 lines; 66 unit + 24 integration documented), People directory/payroll-runs (`products/people/ui-dioxus` 3,451 lines; 44 documented), Manufacturing specifications/scenarios (4,197 lines; 33 documented), Legal requests/contracts (3,094 lines; 27 documented). Ranks 1–4 and 8 need no live-trip proof to start (manifest/handler/register hygiene); ranks 5–7 are whole-app retirements gated on one live write/read trip each; ranks 9–10 are slice retirements gated on the live trips their delivery docs already list.

## Critical blockers to P05-EXIT-NEXT-RUNTIME

- **Nothing is proven per route.** All 1,681 cases are `not_verified` / `pending_owner_review`; routes evidence columns are empty on 1,513/1,513 rows; the four registers have zero diff since `ce6e6cb718`. Six `-04` slices are done in [queue.json](../queue.json) (CUSTOMER, FINANCE, IT, LEGAL, MANUFACTURING, PEOPLE) with delivery-doc test evidence at fake/recorded transports — the prior map’s “`-02`–`-05` are review, never done” is stale for `-04` only; every `-04` acceptance tail states NO-GO for route retirement pending a live round trip. Removing the runtime now would delete the only working surfaces (GOAL.md: a scaffold cannot close a product).
- **Workplace is unmapped.** 168 route files (Holding shell, front desk, SSO/launch) plus 604 `.tsx` presenters have no register IDs, owners per file, or replacement join, yet 2,025 `.ts`/`.tsx` files import the package.
- **Dependencies are spread wider than the apps.** 71 `next` / 69 `react` declarations across modules, products, and platform — including 18 next-only and 16 react-only manifests — keep the runtime installed even if all 21 apps were deleted. Three Dioxus crates (`products/{account,booking,forms}/ui`) are split-brain: committed Rust and `next` manifests in the same directory.
- **Auth is still TS.** 2,378 `.ts`/`.tsx` files import `@erpx/identity-access*` and 350 import `next/headers`; 44 launch/continue/SSO handlers remain. The Rust identity-access server (373 `.rs`) exists beside 391 `.ts`, but authorization still resolves through TS public barrels.
- **The TS jobs runtime is still live.** `scripts/local/dev-jobs.ts` (47 lines) → `jobs.ts` (120) → `platform/runtime/server/.../jobs.ts` (307) still drains; 72 background candidates still need review, 46 of them in people-payroll alone.
- **TS servers run beside Rust in every owner but one.** HEAD 4,424 `.ts` files in `modules/*/server/src` (field-service is the sole Rust-only server, 93 `.rs`/0 `.ts`) feed presenters through `public/` barrels. Working tree adds 30 net `.rs` files uncommitted (5,871 on disk) plus an untracked `modules/sessions` owner — none of it counts until committed.
- **Handlers are duplicated per app.** Launch/continue/icon/manifest handlers repeat in `apps/pms`, `apps/pos`, `platform/workplace`, and `products/account|admin/ui` (62 files, §2 partition); 32 registered routes (account 3, admin 13, booking 3, forms 3, legal-portal 5, portal 5) have no owner-join crate at all.
- **Build/deploy still assumes Next standalone output.** Root `start`, 21× `next.config.mjs` + `proxy.ts`, the dev gateway, release scripts, the sole CI workflow, and macOS installers all reference it; clean Web/macOS Dioxus installation is `P05-EXIT-NEXT-VERIFY` still planned.
- **Registers are stale against disk and against the queue.** One disk-only handler (`apps/launcher/src/app/sso/start/route.ts`), mounts baseline `d1f9fee6` with 1,897 route / 72 job lines and no join key to cases, root `next 16.4.6` vs `16.4.3` elsewhere, [routes.csv](routes.csv)/[cases.csv](../trace/cases.csv) unchanged while the queue recorded six `-04` acceptances the registers never reflected. The map must re-baseline the registers before any retirement claim.
