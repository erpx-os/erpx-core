# Next.js Exit Obligation Map

Evidence for P05-EXIT-NEXT-MAP, generated 2026-12-17 by lane MAP-NEXT-EXIT-01 (read-only census, lead-integrated).

**Basis.** HEAD `ce6e6cb7189f31ddf65dd23197f66e64df080f20` on `codex/erpx-dioxus-foundation`, working tree included (dirty files are in `modules/crm`, `modules/files`, `products/{finance,sales}/ui`, and `apps/launcher/src/app/globals.css`; no route file is dirty). Sources: [GOAL.md](/Users/fluke/Desktop/Work/erpx/GOAL.md:91), [AGENTS.md](/Users/fluke/Desktop/Work/erpx/AGENTS.md:1), [queue.json](/Users/fluke/Desktop/Work/erpx/docs/status/foundation/queue.json) (`P05-EXIT-NEXT-MAP` in progress; `RUNTIME`/`DEPS`/`BUILD`/`VERIFY` planned; all 18 families `-01` done, `-02`–`-05` review), [cases.csv](/Users/fluke/Desktop/Work/erpx/docs/status/foundation/trace/cases.csv) (1,681 cases), [routes.csv](/Users/fluke/Desktop/Work/erpx/docs/status/foundation/inventory/routes.csv) (1,513 rows), [background-candidates.csv](/Users/fluke/Desktop/Work/erpx/docs/status/foundation/inventory/background-candidates.csv) (168 rows), and a fresh disk census. State definitions: **verified** = `verification_status=verified` and signoff complete; **retired** = legacy file absent from disk; **replaced** = replacement exists and per-obligation equivalence evidence exists (`test_id`/`evidence` non-empty); **mapped** = stable ID, owner, and proposed crate/path named, not proven; **unknown** = unassigned crate or no register entry. Every Dioxus product crate below has only 3–9 `src/*.rs` files (`lib.rs`/`port.rs`/`screens.rs`, plus extras for apps/customer/it) beside hundreds of legacy routes, and [routes.csv](/Users/fluke/Desktop/Work/erpx/docs/status/foundation/inventory/routes.csv) has `test_id`, `evidence`, `permission`, `business_outcome`, `target_path`, and `reason_if_retired` empty on 1,513 of 1,513 rows. So no obligation is replaced, verified, or retired.

**Counts per retirement state** (units differ by category: cases, route files, manifests, owner trees, files):

| Category | mapped | replaced | verified | retired | unknown |
| --- | ---: | ---: | ---: | ---: | ---: |
| App routes (register) | 1,481 | 0 | 0 | 0 | 32 |
| Workplace routes | 0 | 0 | 0 | 0 | 168 |
| Launcher disk-only route | 0 | 0 | 0 | 0 | 1 |
| Background candidates | 168 | 0 | 0 | 0 | 0 |
| `next`/`react` manifests | 87 | 0 | 0 | 0 | 0 |
| TS server trees (owners) | 40 | 0 | 0 | 0 | 0 |
| TS platform UI trees | 5 | 0 | 0 | 0 | 0 |
| Build/deploy files | 89 | 0 | 0 | 0 | 0 |
| **Total (mixed units)** | **1,870** | **0** | **0** | **0** | **201** |

## 1. App routes under `apps/<app>/src/app` — 1,513 registered + 1 disk-only

Stable IDs per file are `source_id` (`L-*`) in [routes.csv](/Users/fluke/Desktop/Work/erpx/docs/status/foundation/inventory/routes.csv) and `case_id`/`source_id` (`T-*`/`L-*`) in [cases.csv](/Users/fluke/Desktop/Work/erpx/docs/status/foundation/trace/cases.csv), filtered by `legacy_app`. Disk census matches the register in all 21 apps except `launcher` (88 on disk vs 87 registered). Consumers for every row: the `:3100` dev gateway and Holding hosts, workplace presenters, and `modules/*/ui` canonical routes re-exported by the app.

| Obligation | Path (files) | Owner product | Replacement | Consumers | State |
| --- | --- | --- | --- | --- | --- |
| NEXT-ROUTE-account | `apps/account/src/app/**` (17: 13p/3h/1l) | account | `products/account/ui`; identity-access 12, legal 2 | gateway; account presenters | mapped 14, unknown 3 |
| NEXT-ROUTE-admin | `apps/admin/src/app/**` (174: 169/2/3) | core-review 119 + it 55 | `products/admin/ui-dioxus`; identity-access 58, billing 31, organization 25, agent 22, brand 12, commercial 6, platform-admin 3, work-projection 1, collaboration/pms/pos 1 ea. | gateway; Shell admin | mapped 161, unknown 13 |
| NEXT-ROUTE-assets | `apps/assets/src/app/**` (28: 24/2/2) | assets | `products/assets/ui`; `erpx-assets-server` | gateway; presenters | mapped 28 |
| NEXT-ROUTE-booking | `apps/booking/src/app/**` (7: 5/0/2) | customer | `products/booking/ui`; `erpx-pms-server` 4 | gateway; public booking | mapped 4, unknown 3 |
| NEXT-ROUTE-finance | `apps/finance/src/app/**` (274: 270/2/2) | finance | `products/finance/ui`; `erpx-finance-server` | gateway; `modules/finance/ui` (265 routes) | mapped 274 |
| NEXT-ROUTE-forms | `apps/forms/src/app/**` (4: 3/0/1) | customer | `products/forms/ui`; marketing 1 | gateway; public forms | mapped 1, unknown 3 |
| NEXT-ROUTE-launcher | `apps/launcher/src/app/**` (87: 83/2/2) | apps | `products/apps/ui-dioxus`; collaboration+operations | gateway; `apps/launcher/src/main.rs` Shell | mapped 87 |
| NEXT-ROUTE-launcher-sso | `apps/launcher/src/app/sso/start/route.ts` (1) | apps (unregistered) | none in register | SSO start | **unknown 1** |
| NEXT-ROUTE-learn | `apps/learn/src/app/**` (25: 21/2/2) | learn | `products/learn/ui-dioxus`; `erpx-learning-server` | gateway; presenters | mapped 25 |
| NEXT-ROUTE-legal | `apps/legal/src/app/**` (78: 74/2/2) | legal | `products/legal/ui`; `erpx-legal-server` | gateway; presenters | mapped 78 |
| NEXT-ROUTE-legal-portal | `apps/legal-portal/src/app/**` (7: 5/1/1) | customer | `products/legal-portal/ui-dioxus`; legal 2 | gateway; public enroll | mapped 2, unknown 5 |
| NEXT-ROUTE-manufacturing | `apps/manufacturing/src/app/**` (31: 27/2/2) | manufacturing | `products/manufacturing/ui` | gateway; presenters | mapped 31 |
| NEXT-ROUTE-people | `apps/people/src/app/**` (111: 107/2/2) | people | `products/people/ui-dioxus`; benefits+people-payroll | gateway; presenters | mapped 111 |
| NEXT-ROUTE-pms | `apps/pms/src/app/**` (232: 221/8/3) | pms | `products/pms/ui`; `erpx-pms-server` | gateway; front-desk presenters | mapped 232 |
| NEXT-ROUTE-portal | `apps/portal/src/app/**` (8: 6/1/1) | customer | `products/portal/ui-dioxus`; customer-authority 2, customer-360+authority 1, support 1 | gateway; portal presenters | mapped 3, unknown 5 |
| NEXT-ROUTE-pos | `apps/pos/src/app/**` (153: 142/8/3) | pos | `products/pos/ui`; `erpx-pos-server` | gateway; front-desk presenters | mapped 153 |
| NEXT-ROUTE-projects | `apps/projects/src/app/**` (21: 17/2/2) | projects | `products/projects/ui`; `erpx-projects-server` | gateway; presenters | mapped 21 |
| NEXT-ROUTE-recruit | `apps/recruit/src/app/**` (23: 19/2/2) | recruit | `products/recruit/ui-dioxus`; `erpx-talent-server` | gateway; presenters | mapped 23 |
| NEXT-ROUTE-sales | `apps/sales/src/app/**` (93: 89/2/2) | sales 87 + crm 6 | `products/sales/ui`; sales+crm servers | gateway; `modules/{sales,crm}/ui` | mapped 93 |
| NEXT-ROUTE-service | `apps/service/src/app/**` (24: 20/2/2) | service | `products/service/ui-dioxus`; `erpx-field-service-server` | gateway; presenters | mapped 24 |
| NEXT-ROUTE-supply | `apps/supply/src/app/**` (81: 77/2/2) | supply | `products/supply/ui-dioxus`; inventory+procurement+quality | gateway; presenters | mapped 81 |
| NEXT-ROUTE-support | `apps/support/src/app/**` (35: 31/2/2) | support | `products/support/ui`; `erpx-support-server` | gateway; presenters | mapped 35 |

Surface split (all 1,513): detail 933, list/index 425, settings 59, API handler 49, layout 41, create 6. `verified_owner` is now populated on only 69 rows (identity-access 36, organization 25, pms 3, legal 2, marketing 1, customer-authority variants 3); `assessment` is still `pending_owner_review` on all 1,513.

## 2. API handlers — 59 `route.ts` files on disk

| Obligation | Path | Owner | Replacement | Consumers | State |
| --- | --- | --- | --- | --- | --- |
| NEXT-API-launch/continue | `apps/{account,admin,assets,finance,launcher,learn,legal,manufacturing,people,pms,pos,projects,recruit,sales,service,supply,support}/src/app/{launch,account/continue}/route.ts` (34) | per app (register `api_route_handler`) | Rust gateway launch/continue in `platform/composition` (no per-file join) | every app sign-in/launch flow | mapped (in §1 counts) |
| NEXT-API-public-launch | `apps/legal-portal/src/app/public/launch/route.ts`, `apps/portal/src/app/public/launch/route.ts`, `platform/workplace/src/routes/public/launch/route.ts` (3) | customer / workplace | none registered | public entry | mapped 2, unknown 1 |
| NEXT-API-account-extra | `apps/account/src/app/account/device-return/route.ts`, `apps/account/src/app/legal-portal/continue/route.ts` (2) | account | identity-access/legal crates (proposed) | account flows | mapped |
| NEXT-API-front-icons | `apps/{pms,pos}/src/app/front-access/icon/[size]/route.ts`, `.../front-access/manifest.webmanifest/route.ts`, `.../front/[holdingSlug]/[companySlug]/[app]/{apple-icon.png,icon/[size],logo,manifest.webmanifest}/route.ts` (12) | pms, pos | same 6 patterns in workplace (below) | front-desk PWA/icon resolution | mapped |
| NEXT-API-workplace | `platform/workplace/src/routes/launch/route.ts`, `sso/start/route.ts`, `front-access/{icon/[size],manifest.webmanifest}/route.ts`, `front/[holdingSlug]/[companySlug]/[app]/{apple-icon.png,icon/[size],logo,manifest.webmanifest}/route.ts` (9) | platform-workplace | `apps/launcher/src/main.rs` Shell (candidate, unmapped per file) | Holding shell, SSO, front desk | unknown |

## 3. Routes under `platform/workplace` — 168 files, 0 in the case register

No `cases.csv` row has a `platform/workplace` source path. IDs below are assigned by this inventory. Consumers: 2,028 files import `@erpx/platform-workplace`; app routes delegate layouts/presenters here (e.g. holdings layout, `_presenters/<owner>/screen.tsx`).

| Obligation | Path | Owner | Replacement | Consumers | State |
| --- | --- | --- | --- | --- | --- |
| WP-ROOT | `platform/workplace/src/routes/{page,layout,login,access,choose-work-role,work-role,product-entry,onboarding,marketing,dev/ui,legal-portal/enroll}/page.tsx`, `book/[holdingSlug]/layout.tsx`, `launch/route.ts`, `sso/start/route.ts` (15) | platform-workplace | `platform/ui` + launcher Shell (partial, unmapped) | gateway entry, SSO, role choice | unknown 15 |
| WP-FRONT-ACCESS | `platform/workplace/src/routes/front-access/{layout,page,login,forgot-password,reset-password,verify-email}/…`, `front-access/icon/[size]/route.ts`, `front-access/manifest.webmanifest/route.ts` (8) | platform-workplace | none registered | front-desk sign-in | unknown 8 |
| WP-FRONT | `platform/workplace/src/routes/front/[holdingSlug]/[companySlug]/[app]/**` (118: 114 pages incl. 32 `records/…/page.tsx`, 4 handlers) — sections cashier, sale, housekeeping, today, reservations, history, night-audit, rooms, kitchen, shifts, guest-accounts, notifications, holding, front-desk across app/holding/branch/department scopes | platform-workplace / pms+pos front | `products/{pms,pos}/ui` (candidate only) | PMS/POS front desk in every Holding | unknown 118 |
| WP-HOLDINGS | `platform/workplace/src/routes/holdings/[holdingSlug]/**` (27: 23 pages, 4 layouts) — `@record/{[...path],overtime/…,tasks/…,customers-sales/…}`, `collaboration`, `customers-sales`, `hospitality`, `insights`, `people-organization`, `posts`, `profiles`, `record-details`, `services`, `tasks`, `overtime`, `erpx-management` layout, `_presenters/{pms,manage-erpx}/layout` | platform-workplace | `platform/ui` FoundationScreen (sample only) | Holding frames for all apps | unknown 27 |

## 4. Background jobs — 168 candidates (`J-*`/`T-*` in registers)

Suffixes: `.rs` 82, `.ts` 75, `.tsx` 11. Dispositions: `owner_reviewed_job` 70, `still_needs_review` 72, `contract_only` 12, `likely_false_positive` 14 (incl. the 8 mirrored `page.tsx` files under `apps/projects` + `modules/projects/ui`). Every row now has a proposed crate; none is verified. Consumers: the TS jobs chain in §6 and `platform/composition` cycles (separate mount register: 72 job lines at old baseline `d1f9fee6`, no join key).

| Obligation | Owner (count, disposition split) | Proposed crate → replacement path | State |
| --- | --- | --- | --- |
| NEXT-JOB-people-payroll | people-payroll (55: 46 needs-review, 7 reviewed, 2 contract) | `erpx-people-payroll-server` → `modules/people-payroll/server` | mapped 55 |
| NEXT-JOB-platform-composition | platform-composition (24: 23 reviewed, 1 needs-review) | `erpx-platform-composition` → `platform/composition` | mapped 24 |
| NEXT-JOB-workflow | workflow (17: 13/2/2) | `erpx-workflow-server` → `modules/workflow/server` | mapped 17 |
| NEXT-JOB-identity-access | identity-access (9: 5/4) | `erpx-identity-access-server` | mapped 9 |
| NEXT-JOB-projects | projects (9: 2 needs-review, 7 false-positive) + lane_projects (4 false-positive) | `erpx-projects-server` | mapped 13 |
| NEXT-JOB-billing | billing (8: 3/5) | `erpx-billing-server` | mapped 8 |
| NEXT-JOB-platform-runtime | platform-runtime (8: 6 reviewed, 2 contract) | `erpx-platform-runtime-server` → `platform/runtime/server` | mapped 8 |
| NEXT-JOB-collaboration | collaboration (7: 2/4/1) | `erpx-collaboration-server` | mapped 7 |
| NEXT-JOB-legal | legal (7: 5/2) | `erpx-legal-server` | mapped 7 |
| NEXT-JOB-organization | organization (4: 2/2) | `erpx-organization-server` | mapped 4 |
| NEXT-JOB-files / operations | files (3: 2/1), operations (3: 2 reviewed, 1 contract) | files/operations servers | mapped 6 |
| NEXT-JOB-learning / talent | learning (2 false-positive), talent (2 needs-review) | learning/talent servers | mapped 4 |
| NEXT-JOB-singletons | field-service, finance, inventory, platform-administration (false-positive), pms, records (1 ea.) | respective `erpx-*-server` crates | mapped 6 |

## 5. `next` / `react` declarations — 87 of 121 manifests searched

`next` in 71 files (70 × `16.4.3`, root only `16.4.6`), `react` in 69 (all `19.3.1`), `react-dom` in 25. No manifest is removable today; each is an obligation of `P05-EXIT-NEXT-RUNTIME` (runtime) or `P05-EXIT-NEXT-DEPS` (business TS). State for every manifest below: **mapped**.

| Obligation | Manifests |
| --- | --- |
| NEXT-DEPS-trio (25) | `package.json`, `platform/workplace/package.json`, `modules/{collaboration,records}/ui/package.json`, `apps/{account,admin,assets,booking,finance,forms,launcher,learn,legal,legal-portal,legal,manufacturing,people,pms,portal,pos,projects,recruit,sales,service,supply,support}/package.json` (21) |
| NEXT-DEPS-next+react (28) | `modules/{assets,benefits,brand,commerce,crm,files,finance,inventory,legal,manufacturing,organization,people-payroll,pms,pos,projects,quality,records,sales,support,work-projection}/ui/package.json`, `modules/{identity-access,people-payroll,work-projection}/server/package.json`, `modules/identity-access/ui/package.json`, `platform/{front,runtime/ui,shared/ui,ui}/package.json`, `products/apps/ui/package.json` |
| NEXT-DEPS-next-only (18) | `modules/{billing,finance,projects,quality,sales,talent}/server/package.json`, `modules/workflow/ui/package.json`, `products/{account,admin,booking,forms,learn,legal-portal,people,portal,recruit,service,supply}/ui/package.json` |
| NEXT-DEPS-react-only (16) | `modules/{agent,billing,commercial,customer-360,customer-authority,field-service,learning,marketing,operations,platform-administration,procurement,talent}/ui/package.json`, `modules/identity-access/iam-ui/package.json`, `modules/{organization,records}/server/package.json`, `platform/contracts/package.json` |

The remaining 34 manifests declare neither. Consumers of the 87: Bun workspace installs (`workspaces` globs in root `package.json`) and every `next build`/`dev` run.

## 6. TypeScript business-runtime entry points

| Obligation | Path | Owner | Replacement | Consumers | State |
| --- | --- | --- | --- | --- | --- |
| NEXT-TS-jobs-chain | `scripts/local/dev-jobs.ts` → `scripts/local/jobs.ts` (120 lines, retains TS drains) → `platform/runtime/server/src/adapters/runtime/jobs.ts` (307 lines) | platform-runtime | native `erpx-server jobs` families in `platform/composition` + owner Rs jobs | root `dev:jobs` script; outbox drains | mapped |
| NEXT-TS-servers | `modules/<owner>/server/src/**/*.ts` — 4,424 `.ts` beside 5,842 `.rs` across 39 owners; largest finance 523, people-payroll 511, identity-access 391, collaboration 313, organization 218, commerce 217, files 175, pms/work-projection 169, legal 163, inventory 157, workflow 149, operations 115, pos 114; every other owner 13–98; only field-service has 0 `.ts` (93 `.rs`) | each module owner | sibling `erpx-*-server` Rust crate (`modules/<owner>/server/Cargo.toml`, all 39 in [owners.csv](/Users/fluke/Desktop/Work/erpx/docs/status/foundation/inventory/owners.csv)) | presenters via `@erpx/*-server/public/*` (public `.ts` counts 0–183/owner), jobs chain | mapped 39 trees |
| NEXT-TS-platform-runtime | `platform/runtime/server/src` (175 `.ts`, 100 `.rs`) | platform-runtime | `platform/runtime/server` Rust | workplace routes, jobs chain, gateway | mapped |
| NEXT-TS-workplace | `platform/workplace/src` (604 `.tsx`, 39 `.ts`, 0 `.rs`) incl. presenters/screens | platform-workplace | `platform/ui` Dioxus (4 `.rs`) + launcher | all app routes (2,028 importer files) | mapped |
| NEXT-TS-platform-ui | `platform/front/src` (6 `.tsx`), `platform/ui/src` (30 `.tsx`, 5 `.ts` beside 4 `.rs`), `platform/contracts/src` (36 `.ts`), `platform/shared/ui/src` (56), `platform/shared/server/src` (6 `.ts`, 13 `.rs`) | platform | Dioxus `platform/ui`; Rust shared server | front desk, contracts consumed by routes | mapped 5 trees |

1,433 files contain a `from "next…"` import (448 double-quoted, 985 single-quoted patterns, counted separately).

## 7. Legacy build and deployment scripts/config

| Obligation | Path | Replacement | Consumers | State |
| --- | --- | --- | --- | --- |
| NEXT-BUILD-root | `next.config.ts`, `turbo.json`, `tsconfig.json`, `tsconfig.base.json`, root `package.json` scripts `dev`, `build`, `start` (= `node .next/standalone/server.js`), `preview`, `deploy:build`, `dev:jobs` | Dioxus web/macOS builds (EXIT-VERIFY, planned) | dev gateway `:3100`, production `3101` | mapped |
| NEXT-BUILD-apps | `apps/*/next.config.mjs` (21), `apps/*/src/proxy.ts` (21), `apps/*/package.json` `dev`/`build`/`typecheck`/`lint` via `scripts/local/app-task.ts` | per-product Dioxus crates in §1 | every app dev/build | mapped |
| NEXT-BUILD-dev-boot | `scripts/local/{dev,dev-gateway,holding-gateway,workspace-gateway-runtime,compiled-workspace-gateway,prepare-next-development,app-task,app-next-config,app-proxy}.ts`, `scripts/local/prewarm-apps.mjs` (10) | Rust gateway/dev-container flow | `bun run dev` | mapped |
| NEXT-BUILD-release | `scripts/local/{build-release,isolated-app-build,build-cache,dev-cache,app-artifact-cache,copy-release-artifact,prepare-workspace-release,workspace-release-gateway,workspace-release-jobs,workspace-release-manifest,contributor-webpack-cache}.ts` (11) | Dioxus release builds | `deploy:build`, release installs | mapped |
| NEXT-BUILD-ci | `.github/workflows/nextjs.yml` (sole workflow) | final-CI gate workflow (deferred to P08) | push/PR/acceptance CI | mapped |
| NEXT-DEPLOY-macos | `ops/macos/{install,install-staging,upgrade-front-staging}.py`, `ops/macos/{install-local-api,migrate-dev-tunnel}.sh`, `ops/macos/{upgrade,package,verify}-launcher-preview.sh` + docs (`holding-development.md`, `product-development.md`, `staging.md`, `front-apps.md`); 20 files under `ops/macos` contain `next`/`standalone`/`:3100`/`:3101` references | macOS Dioxus install (EXIT-VERIFY) | staging/prod installs, tunnels | mapped |
| NEXT-OPS | `ops/observability/nextjs-alerts.yml`, `ops/runbooks/nextjs-{incident,recovery}.md` (3) | Rust-service alerts/runbooks | operations | mapped |

No `wrangler*`, `open-next*`, or `vercel.json` file exists at depth ≤ 3 outside `node_modules`/`target`.

## Critical blockers to P05-EXIT-NEXT-RUNTIME

- **Nothing is proven.** All 1,681 cases are `not_verified` / `pending_owner_review`; routes evidence columns are empty on 1,513/1,513 rows; queue `-02`–`-05` are `review`, never `done`. Removing the runtime now would delete the only working surfaces (GOAL.md: a scaffold cannot close a product).
- **Workplace is unmapped.** 168 route files (Holding shell, front desk, SSO/launch) plus 604 `.tsx` presenters have no register IDs, owners per file, or replacement join, yet 2,028 files depend on the package.
- **Dependencies are spread wider than the apps.** 71 `next` / 69 `react` declarations across modules, products, and platform — including 18 next-only and 16 react-only manifests — keep the runtime installed even if all 21 apps were deleted.
- **The TS jobs runtime is still live.** `scripts/local/jobs.ts` retains TS drains through `platform/runtime/server`; 72 background candidates still need review, 46 of them in people-payroll alone.
- **TS servers run beside Rust in every owner but one.** 4,424 `.ts` files in `modules/*/server/src` (field-service is the sole Rust-only server) feed presenters through `public/` barrels.
- **Handlers are duplicated per app.** Launch/continue/icon/manifest handlers repeat in `apps/pms`, `apps/pos`, and `platform/workplace`; 32 registered routes (account 3, admin 13, booking 3, forms 3, legal-portal 5, portal 5) have no proposed crate at all.
- **Build/deploy still assumes Next standalone output.** Root `start`, 21× `next.config.mjs` + `proxy.ts`, the dev gateway, release scripts, the sole CI workflow, and macOS installers all reference it; clean Web/macOS Dioxus installation is `P05-EXIT-NEXT-VERIFY` still planned.
- **Registers are stale against disk.** One disk-only handler (`apps/launcher/src/app/sso/start/route.ts`), mounts baseline `d1f9fee6` with 1,897 route / 72 job lines and no join key to cases, and root `next 16.4.6` vs `16.4.3` elsewhere. The map must re-baseline before any retirement claim.
