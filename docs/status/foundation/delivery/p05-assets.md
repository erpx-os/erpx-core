# P05-ASSETS scope definition

The [queue](../queue.json) tracks `P05-ASSETS-01` through `P05-ASSETS-05`, all `planned` at the time of writing. This document defines the ASSETS family for `P05-ASSETS-01` only. It changes no code, queue state or Cargo file. The [P05 row](../../../../GOAL.md) in `GOAL.md` requires each family to trace real user journeys to legacy intent, test allowed and denied roles, and verify data round trips. A scaffold or screenshot alone cannot close a product.

Sources read for this definition: the delivery-sequence table in `GOAL.md`, the Foundation pointers and stream S06 row in `docs/production-plan.md`, every `assets` row in `docs/status/foundation/intents/sales.csv` and every asset row in `docs/status/foundation/intents/finance.csv`, `docs/status/foundation/delivery/p03.md` for style, and the current tree under `apps/assets/`, `modules/assets/`, `modules/maintenance/`, `modules/finance/` (fixed-asset boundary only), `platform/workplace/`, `platform/composition/` and `modules/work-projection/ui/`.

Three source gaps are recorded up front because they bound what this scope can claim:

- There is no dedicated P05 section in `docs/production-plan.md`. That file is the Rust migration plan. Its Foundation section points to `GOAL.md` and the queue, and its stream table places `assets` and `maintenance` together in stream S06 ("Assets and preventive work"). The P05 five-task shape therefore comes from `GOAL.md` and the queue, not from a P05 chapter in the plan.
- There is no `contracts/next/` directory in this tree. `contracts/` holds `contracts/modules/backend-modules.json`, `contracts/modules/ui-modules.json` and `contracts/plugins/`. Next.js behaviour for this family is evidenced by the routes and presenters cited below, not by a contracts-next document. No behaviour claim in this scope rests on a contracts-next file.
- The intent maps record reads only. All 28 `assets` rows in `docs/status/foundation/intents/sales.csv` are GET list, detail or requested-section loads, plus entry and shell rows. There are no intent rows for any write journey (register, place, condition, link-finance, retirement, maintenance transitions, preventive actions, accounting commands), and no rows owned by `maintenance` in any file under `docs/status/foundation/intents/`. Write journeys below are therefore traced to the console components and the Rust domain actions that implement them today, and are marked as code-traced, not intent-traced. A `-02` acceptance pass must not present them as intent-verified.

## 1. Family-to-owner mapping

Stream S06 in `docs/production-plan.md` assigns owners `assets` and `maintenance` to this family: finish the Assets financial register, placement, condition and retirement paths and independent approval, remove retained asset writers, and migrate preventive-plan POST and scheduled generation plus shared Maintenance exports. There are two asset concepts in the tree, and this family owns the first:

- The operational asset register (`operational_assets`): physical equipment in a branch and department, with placement, custodian, condition and lifecycle. Owned by `modules/assets/server/` with maintenance work owned by `modules/maintenance/server/`.
- The Finance fixed asset: the capitalised financial record with acquisition journal, depreciation and disposal journals. Owned by `modules/finance/` and delivered under P05-FINANCE. The two meet at the `link-finance` action and at journal-evidence links from the Assets accounting surface. Monthly depreciation posting and depreciation policies live on the Finance side; the Assets accounting console states explicitly that it does not grant monthly depreciation.

There is no `products/assets/` assembly package. `apps/assets/` re-exports owner UI routes from `modules/assets/ui/` directly, and shared screens live in `platform/workplace/`. No product package under `products/` contains an assets surface (verified in `products/service/ui/` and `products/supply/ui/`: no assets routes).

| Part | Path | Role today |
| --- | --- | --- |
| App (host) | `apps/assets/` (`@erpx/app-assets`) | Next host. App-owned entries re-export `@erpx/assets-ui` routes; layout, launch and account-continue re-export `@erpx/platform-workplace` payloads. Depends on `@erpx/assets-ui`, `@erpx/platform-workplace`, `@erpx/work-projection-server`, `@erpx/platform-contracts` (`apps/assets/package.json`). No `api/` tree of its own; only `launch/route.ts` and `account/continue/route.ts` are route handlers. |
| Owner UI routes | `modules/assets/ui/src/routes/` (`@erpx/assets-ui`) | Holding pages for the workspace index, register, accounting, maintenance and plans lists and details, each also under `@record/` parallel routes for the record pane. List pages for register, maintenance and plans delegate to `platform/workplace/` `_screen.tsx` files with a fixed `view`; the accounting pages render `AssetAccounting` directly after `requireWorkContext`; the workspace index renders `DestinationIndex` with `path="services/assets"`. |
| Owner UI components | `modules/assets/ui/src/components/` | `asset-maintenance-console.tsx` (`AssetConsole` for the register, `MaintenanceConsole` for work orders), `asset-accounting.tsx` (financial recognition and disposal), `asset-editor.tsx` and `use-asset-command.ts` (draft retention, uncertain-outcome retry). `modules/maintenance/ui/src/components/maintenance-preventive-console.tsx` renders preventive plans. |
| Owner UI transport | `modules/assets/ui/src/lib/`, `modules/assets/ui/src/adapters/server/` | `command.ts` (attempt identity, purchase gating, receipt validation), `accounting-command.ts` (financial command shapes and view validators), `asset-view.ts` / `maintenance-view.ts` (native row types), native read adapters (`native-assets.ts`, `native-maintenance*.ts`, `native-financial-assets.ts`) that call the Rust readers and fail closed when unavailable. |
| Workplace presenters | `platform/workplace/src/routes/holdings/[holdingSlug]/` | Shared screens behind the owner routes: `services/assets/register/_screen.tsx`, `services/assets/maintenance/_screen.tsx`, `services/assets/plans/_screen.tsx`, `_presenters/assets/screen.tsx` and `_presenters/assets/[id]/screen.tsx` (register detail, attachments panel, Finance card, Support issue link, maintenance history), `_presenters/maintenance/[id]/screen.tsx` (work detail, issued spare costs, files, history), `_presenters/maintenance/plans/[id]/screen.tsx` (plan detail, generated work, history). Finance fixed-asset screens sit separately under `_presenters/finance/assets/`. |
| Assets server owner | `modules/assets/server/` (`@erpx/assets-server`, crate `erpx-assets-server`) | Rust domain, application and adapters for the register (`domain/asset.rs`: register, `place`, `condition`, `link-finance`, `retire-request`, `retire-approve`), financial-asset reads and accounting commands (`financial_assets_http.rs`, `asset_accounting_http.rs`), native read plans (`native_read_http.rs`), metrics, record sources and purchase facts. Retained TypeScript adapters sit beside the Rust sources under `src/adapters/*.ts` and `src/public/*.ts` (section 4). |
| Maintenance server owner | `modules/maintenance/server/` (`@erpx/maintenance-server`, crate `erpx-maintenance-server`) | Rust domain for work orders (`domain/work.rs`, `work_input.rs`: schedule, start, block, resume, complete, issue-part, cancel), preventive plans (`domain/preventive_plan.rs`, `preventive_input.rs`: activate, pause, cancel, generate; `domain/recurrence.rs` wall-clock recurrence) and downtime evidence. Depends on the assets crate per `contracts/modules/backend-modules.json`. Retained TypeScript sits beside it under `src/adapters/*.ts` and `src/public/*.ts`. |
| Finance fixed assets (boundary) | `modules/finance/server/`, `modules/finance/ui/` | Capitalised fixed assets, depreciation policies and runs, monthly depreciation and disposal posting (`finance-asset-console.tsx`, `finance-assets` public adapter, `assets-financial-workflow.ts`, `assets-posting-prerequisites.ts`). Owned by P05-FINANCE; this family links into it and reads its recognised assets as link candidates. |
| Rust composition | `platform/composition/src/asset_http.rs`, `assets_read.rs`, `maintenance.rs`, `private_development_api.rs` | Mounts the owner routers behind the private development API: `asset_router`, `financial_assets_router`, `asset_accounting_router`, `native_assets_read_router` and `maintenance_router`, each registered per exact `(host, holding_slug)` target and rejecting empty or duplicate targets at construction. |
| Navigation | `modules/work-projection/ui/src/lib/section-workspaces.ts`, `destination-registry.ts` | Section topics `register`, `maintenance`, `plans` under destination `services/assets` with views `register`, `accounting`, `maintenance`, `plans`. Legacy destinations `assets`, `maintenance` and `maintenance/plans` canonicalise into `services/assets/register`, `services/assets/maintenance` and `services/assets/plans`. |
| Module contracts | `contracts/modules/backend-modules.json`, `contracts/modules/ui-modules.json` | Backend contract lists `erpx-server-assets` (provides `erpx-server-assets::public`) and `erpx-server-maintenance`, the latter requiring the assets, identity-access, runtime, shared and workflow public contracts. The UI contract holds one module in total and no assets or maintenance entry. |
| Intent maps | `docs/status/foundation/intents/sales.csv` (28 `assets` rows), `docs/status/foundation/intents/finance.csv` (14 asset rows) | The assets rows give every holding-scoped read the same permission: "signed-in member of the target holding authorised for assets and maintenance". The finance rows own asset policies, policy runs and the Finance-side asset record reads. No other intent file has an `assets` or `maintenance` owner. |

Native HTTP surface registered today (all paths under `/api/v1/holdings/{holding_slug}`):

- `GET` and `POST .../assets` — register workspace, detail and commands (`asset_router` in `modules/assets/server/src/adapters/asset_http.rs`).
- `GET` and `POST .../maintenance`, `GET` and `POST .../maintenance/plans`, `GET .../maintenance/downtime-evidence`, `POST .../maintenance/command-plan` (`maintenance_router` in `modules/maintenance/server/src/adapters/http.rs`).
- `GET .../assets/financial-assets` and `POST .../assets/financial-assets/{*path}` — financial workspace, prerequisites and accounting commands (`financial_assets_router`, `asset_accounting_router`).
- `POST .../assets/read-plan`, `.../guard-plan`, `.../lock-plan`, `.../predicate-plan` — internal plan ports that return owner statements for retained TypeScript callers to execute inside their own transaction (`native_assets_read_router`). These are a migration seam, not a user surface, and their retention is covered in section 4.

## 2. User-journey inventory

Read journeys trace to `assets` intent rows in `docs/status/foundation/intents/sales.csv` and to route files verified present in `apps/assets/` and `modules/assets/ui/`. App pages are one-line re-exports of the owner UI routes; register, maintenance and plans list pages delegate to the workplace `_screen.tsx` files named in section 1, and detail pages delegate to the workplace presenters. Write journeys are code-traced to `AssetConsole`, `MaintenanceConsole`, `MaintenancePreventiveConsole` and `AssetAccounting` and to the Rust domain actions behind them; the intent map has no rows for them (gap recorded in the introduction).

All holding-scoped read journeys share one intent permission: "signed-in member of the target holding authorised for assets and maintenance". The allow case is that the authorised member views the target holding's data. The deny case is that a signed-out or other-holding actor sees none of that data. The failure case is an error state with no partial data, or not-found without exposing the record. Code draws finer lines that the intent map does not: every section screen requires `records.read` plus the section module (`assets` for register, `maintenance` for maintenance work and plans, via `assetTopicsFor` in `modules/work-projection/ui/src/lib/section-workspaces.ts`), and each write additionally requires its purchase capability (section 3). Entry journeys have their own permissions, stated per row.

| Journey | Intent source | Current Next implementation |
| --- | --- | --- |
| App shell and sign-in | Root layout shell (renders chrome only); anonymous sign-in page | `apps/assets/src/app/layout.tsx` re-exports `@erpx/platform-workplace/routes/layout`; `apps/assets/src/app/login/page.tsx` is present in the app tree. The shell exposes no holding data to signed-out visitors. |
| Holding shell | Holding layout shell frames all holding pages for the target holding only | `apps/assets/src/app/holdings/[holdingSlug]/layout.tsx` re-exports the workplace holding layout. Signed-out or other-holding actors cannot reach holding pages through it. |
| Workspace entry and launch | App-root workspace entry; product-entry workspace entry; GET/POST launch handler | `apps/assets/src/app/page.tsx` and `apps/assets/src/app/product-entry/page.tsx` re-export `@erpx/platform-workplace/entries/workspace`; `apps/assets/src/app/launch/route.ts` re-exports the workplace launch route (`GET`, `POST`). Signed-out visitors are sent to sign-in; entry failure opens no workspace. |
| Work-role picker | Signed-in GET work-role picker | `apps/assets/src/app/choose-work-role/page.tsx` is present in the app tree. Signed-out visitors see no roles; lookup failure grants no surface. |
| Account continuation | GET account-continue handler | `apps/assets/src/app/account/continue/route.ts` is present in the app tree. Expired or cross-holding continuation is rejected without entering the workspace or changing the signed-in context. |
| Workspace index | Assets workspace list (1 row) | `modules/assets/ui/src/routes/holdings/[holdingSlug]/services/assets/page.tsx` renders `DestinationIndex` with `path="services/assets"`. |
| Register list | Asset register list (1 row) | Owner page delegates to `platform/workplace/.../services/assets/register/_screen.tsx` with `view=register`; that screen loads `ownedAssetWorkspace` and fails closed with `NATIVE_ASSETS_UNAVAILABLE` when the native reader is unavailable. Search, org-unit, category and status filters apply in the actor's branch and department scope. |
| Register detail and sections | Detail, requested-section, each also in the record pane (4 rows) | Owner detail page delegates to `_presenters/assets/[id]/screen.tsx`, which loads `nativeAssetDetail` and shows lifecycle, condition, placement, custodian, the linked Finance recognition card, maintenance history and immutable history. The `@record` twin delegates to the same presenter inside `RecordDetailBoundary` and rejects unknown sections with `notFound()`. |
| Asset photos and documents | No `assets` intent row (code-traced) | The register detail presenter renders `RecordDocumentPanel` for target type `asset` with purposes nameplate photo, acquisition document, acceptance, handover, warranty, manual, condition photo, disposal document and data-wipe evidence. Editable only when the actor can create and holds `assets.register` settle-existing purchase. |
| Report an asset issue | No `assets` intent row (code-traced) | The register detail presenter links to Support with `sourceKind=asset`, `sourceId` and `sourceVersion` when the actor has Support module access. Support case creation itself is P05-SUPPORT scope. |
| Register an asset | No intent row (code-traced) | `AssetConsole` "Register asset" form in `asset-maintenance-console.tsx`: branch (branch or headquarters node), optional department, code, name, category, currency, acquisition cost, optional recognised Finance asset, acquired date, warranty end. Posts the create command to `POST .../assets` (`asset.create`, capability `assets.register`). |
| Place into service (custody) | No intent row (code-traced) | `AssetConsole` action `place` with placement text and custodian, available while lifecycle is `registered` or `in_service`. Capability `assets.custody`, purpose new-work (`domain/asset.rs` `AssetAction::Place`). |
| Record condition | No intent row (code-traced) | `AssetConsole` action `condition` with `good`, `degraded` or `unsafe`, available until `retired`. Capability `assets.register`, purpose settle-existing. |
| Link a recognised Finance asset | No intent row (code-traced) | `AssetConsole` action `link-finance` with the Finance asset id and its current version, available only while no Finance asset is linked and `canLinkFinance` holds. Requires `records.write` and `finance.write`. Registering with a Finance asset already selected performs the same link at create time. |
| Request retirement, then independent approval | No intent row (code-traced) | `retire-request` requires a reason and evidence and is available from `registered` or `in_service`; while `retirement_pending`, only the original requester may renew the request after reviewing the current asset and linked Finance source. `retire-approve` requires `can_review` and a different authorised reviewer (`require_independent_retirement_review` in `domain/asset.rs`). Both actions require `records.write`; approval also requires `records.review`. Retirement never posts a disposal journal by itself: the accounting console states disposal must be posted before physical retirement is approved. |
| Accounting workspace and prerequisites | Read side covered by Finance asset rows in `finance.csv`; Assets accounting list and detail rows (4 rows) in `sales.csv` | `AssetAccounting` in `asset-accounting.tsx` loads `nativeFinancialAssetsView` (workspace plus posting prerequisites) and renders charts, accounts, periods and manual rates panels. Reason strings `authority-required` and `purchase-required` fail closed with empty lists when Company Finance authority or the Assets purchase is absent. Capabilities `finance.asset-recognition` and `finance.asset-disposal`, plus the included Assets recognition and disposal purchase. |
| Prepare a financial asset, edit or cancel the draft | No intent row (code-traced) | Accounting console kinds `create` and `edit` (unrecognised drafts only; edit requires the current version and a reason) and `cancel`. Inputs: asset number, name, cost, depreciation and expense accounts, currency, cost, residual, useful life in whole months, in-service date. |
| Independently recognise acquisition | No intent row (code-traced) | Accounting kind `recognize`: a different current authorised Finance approver recognises the draft into an open period with entry date, offset account, dimensions and evidence reference, producing the acquisition journal linked from the asset detail. The console blocks self-recognition (`canRecognize` false for the preparer). |
| Prepare disposal, then independently post it | No intent row (code-traced) | Kinds `disposals` (prepare: period, entry date, proceeds, gain and loss accounts, evidence) then `disposal-post` by a different approver, or `disposal-cancel` by the preparer. Posted disposals link their journal. Retained depreciation history is read-only here and links each journal. |
| Maintenance list | Asset maintenance list (1 row) | Owner page delegates to `platform/workplace/.../services/assets/maintenance/_screen.tsx` with `view=maintenance`; loads `ownedMaintenanceWorkspace`, failing closed with `NATIVE_MAINTENANCE_UNAVAILABLE`. |
| Open a work order | No intent row (code-traced) | `MaintenanceConsole` "Open work order": asset (with its current version), title, priority, owner, optional schedule, reason. Posts `POST .../maintenance` create. Capability `assets.maintenance`, purpose new-work. |
| Schedule or reassign work | No intent row (code-traced) | Action `schedule` with owner id and scheduled instant, available while `open` or `scheduled`. |
| Start, block and resume work | No intent row (code-traced) | Actions `start` (from `open` or `scheduled`), `block` (from `in_progress`, with reason), `resume` (from `blocked`). Downtime is derived from these transitions and exposed through the downtime-evidence read. |
| Issue spare parts | No intent row (code-traced) | While `in_progress`, `ServiceSpareForm` issues stock lots against the work order (`issue-part`: warehouse, product, quantity, entry date, lot allocations with balance versions). Capability `assets.parts-costs`. The work detail presenter lists issued spare costs with currency amounts and, only for `finance.read` holders, a link to the accounting journal. |
| Complete work | No intent row (code-traced) | Action `complete` from `in_progress` requires completion evidence and records the resulting asset condition (`good`, `degraded`, `unsafe`), which feeds the register condition. |
| Cancel work | No intent row (code-traced) | Action `cancel` available before `completed` or `cancelled`, with reason. |
| Work detail and sections | Detail, requested-section, each also in the record pane (4 rows) | `_presenters/maintenance/[id]/screen.tsx` loads `ownedMaintenanceDetail`, renders `MaintenanceConsole` actions, issued spare costs, a `RecordDocumentPanel` for target type `maintenance_work` (fault photo, vendor quote, service report, checklist, agreement, SLA, warranty, completion photo) and immutable work history. The `@record` twin delegates to the same presenter. |
| Preventive plans list | Asset plans list (1 row) | Owner page delegates to `platform/workplace/.../services/assets/plans/_screen.tsx` with `view=plans`; loads `ownedMaintenancePlans`, failing closed with `NATIVE_MAINTENANCE_UNAVAILABLE`. |
| Create and revise a preventive plan | No intent row (code-traced) | `MaintenancePreventiveConsole` creates a plan on an asset: title, priority, assigned owner, repeat interval in days (1 to 3650), first due local time, IANA time zone, planning lead days (0 to 60), reason. Revision is allowed in `draft` or `paused` by the creator or a reviewer, against the plan version and the source asset version. Capability `assets.preventive`. |
| Independently activate a plan | No intent row (code-traced) | Action `activate` requires a reviewer different from the editor (`edited_by` must differ from the actor) while the plan is `draft` or `paused`. |
| Generate due work | No intent row (code-traced) | Action `generate` is available only on `active` plans and only to the assigned owner or a reviewer. Generation materialises due occurrences as work orders inside the planning window and advances the next due local time. No automatic scheduler was found in `platform/runtime/server/src/adapters/runtime/jobs.ts` or `platform/composition/src/maintenance.rs`; generation today is this manual action. See the gap in section 5. |
| Pause or cancel future occurrences | No intent row (code-traced) | Actions `pause` (active plans, reviewer only, then revisable) and `cancel` (reviewer only, cancels future occurrences). Pause and cancel settle against an existing purchase rather than new work. |
| Plan detail and generated work | Detail, requested-section, each also in the record pane (4 rows) | `_presenters/maintenance/plans/[id]/screen.tsx` loads `ownedMaintenancePlanDetail`, renders the preventive console, generated work orders linked to work detail, and plan history. The `@record` twin delegates to the same presenter. |
| Finance fixed assets, depreciation and policies (boundary) | 14 `finance` rows in `finance.csv`: asset list and record (full page and drawer), asset policy list and record, policy run list and record, each with holding-scoped allow and deny | Renders under the Finance app, not `apps/assets`: `platform/workplace/.../_presenters/finance/assets/screen.tsx` and `[id]/screen.tsx` load `assetPage`, `assetDetail` and `assetOptions` from `@erpx/finance-server`, gate on `finance.write` and `finance.approve`, and render `FinanceAssetConsole` (prepare, edit, recognise, post monthly depreciation, prepare and decide disposal) with purchase controls `finance.accounting`, `finance.asset-recognition` and `finance.asset-disposal`. This journey set is owned by P05-FINANCE; ASSETS depends on its recognised assets and journals but does not reimplement it. |
| Command safety across all writes | No intent row (code-traced) | Every write carries `expectedVersion` (optimistic concurrency), an `Idempotency-Key` and a workspace-context fingerprint. `AssetEditor` retains the original draft, owner and form contents through refresh, context switches and uncertain outcomes; `use-asset-command.ts` and `validAssetReceipt` in `lib/command.ts` accept only the exact next version, or the deterministic create id at version 1, and offer retry of the original request only. Accounting commands mirror this with context keys per kind in `accounting-command.ts`. |

Two intent-to-code mismatches are recorded rather than resolved here. First, the intent permission "authorised for assets and maintenance" does not distinguish the register from preventive work, while `assetTopicsFor` hides the plans topic without the `maintenance` module and every screen requires `records.read`. Second, the Finance fixed-asset reads appear both as `finance` intent rows and as Assets accounting rows; the code keeps one Finance record behind both doors (the accounting console links to `finance/accounting/journals/{id}` evidence and to the physical register), so `-02` must treat Finance reads as a Finance-owned dependency, not as ASSETS-owned scope.

## 3. Dioxus scope for `-02` through `-05`

No Dioxus assets screen or crate exists today. The only Dioxus surfaces in the tree are the shared UI logic in `platform/ui/` and the launcher in `apps/launcher/` (see `docs/status/foundation/delivery/p03.md`); neither renders an assets journey. The Rust owner routers, domain rules and composition mounts named in section 1 already execute the business commands, so `-02` is a presentation and transport task over proven backends, not a backend rewrite. Each task below keeps the Next implementation working until its replacement is proven (section 4).

### `-02` Standalone use

Deliver one Dioxus business UI for ASSETS that runs standalone (own window or browser tab, own sign-in) with the same surfaces as section 2:

- Workspace index and the four views: register, accounting, maintenance, plans (`services/assets` destination with `view` variants, matching `destination-registry.ts`).
- Register: scoped list with search, org-unit, category and status filters; detail with lifecycle, condition, placement and custodian; create, place, condition, link-finance, retire-request (including renewal while pending) and retire-approve forms. Long forms open in the form drawer pattern already used by `AssetEditor`, retaining drafts across refresh and context switches.
- Maintenance: scoped list; work detail with schedule, start, block, resume, complete, cancel and issue-spare-parts forms; issued spare costs with journal links only for `finance.read` holders.
- Preventive plans: scoped list; plan detail with create, revise, activate, generate, pause and cancel; generated work links; local-time recurrence display using the actor's time-zone preference.
- Accounting: prerequisites panels (charts, accounts, periods, manual rates), financial asset list and detail, prepare, edit, cancel, recognise, prepare disposal, post disposal and cancel disposal, with journal-evidence links and read-only depreciation history. Monthly depreciation posting and policies stay out of this surface; they remain Finance-owned.
- Attachments: asset and work document panels with the purpose sets from section 2, bound to the record version, through the Files owner ports rather than a local store.
- Data round trips: every command posts to the mounted owner routers (`.../assets`, `.../maintenance`, `.../maintenance/plans`, `.../assets/financial-assets`) with `expectedVersion`, `Idempotency-Key` and the workspace-context fingerprint, then reads back the authoritative state. Uncertain outcomes offer retry of the original request only, matching `validAssetReceipt` today. Reads fail closed: an unavailable native reader shows `NATIVE_ASSETS_UNAVAILABLE` or `NATIVE_MAINTENANCE_UNAVAILABLE` and no partial data, matching the current presenters.
- Allowed and denied role cases to exercise before `-02` closes: signed-out visitor (sign-in only, no data); other-holding actor (denied, sees none of the target holding's data); holding member without `records.read` (no topics); member with the `assets` module but not `maintenance` (register and accounting only, no maintenance or plans topics); actor without the purchase capability for the action (form unavailable, command refused server-side, including the settled-existing history exception); preparer attempting self-recognition, self-disposal-post, self-retirement-approval or self-plan-activation (refused; a different authorised reviewer succeeds); stale version after a concurrent change (conflict, draft retained); replayed command key (original receipt, no duplicate write).

### `-03` Shell integration ("Open in ERPX")

Open the same Dioxus ASSETS UI inside the ERPX Shell and launcher without a second implementation:

- Register the four views as Shell destinations under `services/assets` with the `register`, `accounting`, `maintenance` and `plans` view keys, reachable from role-specific Tiles and Inbox entries and from deep links, including the record-pane (drawer) variant of register, maintenance and plan details over the current page.
- Preserve per-window context: company, branch, department and role are independent per window; switching context retains or explicitly discards drafts exactly as `AssetEditor` does today, and a role without the section module sees no topic rather than an empty page.
- Keep legacy destinations working: `assets`, `maintenance` and `maintenance/plans` canonicalise into the `services/assets` views, and Finance-side links (`finance/assets/{id}`, journal evidence) keep resolving to the Finance-owned surfaces.
- Prove the standalone and Shell builds render one shared screen implementation (the P03 launcher pattern: Blitz primary, DOM fallback) at narrow, medium and wide sizes with keyboard focus, reduced motion and loading, empty, error and offline states.

### `-04` Correctness

Verify, journey by journey from section 2, that the Dioxus surfaces preserve outcomes, permissions, links and data:

- Allowed and denied roles for every journey in section 2, reusing the `-02` role matrix plus Shell window isolation (a second window opened under a different company or role must not leak the first window's drafts, lists or grants).
- Data round trips against PostgreSQL: register create then read-back; place and condition history entries; link-finance against a recognised Finance asset and its refusal after linking; retirement request, renewal and independent approval with history; accounting prerequisite creation, draft lifecycle, independent recognition and disposal with journal postings and balanced amounts; work lifecycle transitions with downtime evidence; spare-part issues against lot balances with journal linkage; plan create, revision, independent activation, generation (occurrence and work-order identity, next-due advance, DST-gap resolution), pause and cancel; attachment bind and read-back per purpose.
- Failure paths: stale expected versions, replayed idempotency keys, uncertain-outcome retry, purchase-required and authority-required refusals, unknown record sections returning not-found, and native-reader unavailability failing closed with no partial data.
- Regression suites already in the tree stay authoritative oracles where they exist: `tests/unit/assets/`, `tests/integration/assets/`, `tests/unit/maintenance/` and `tests/integration/maintenance/` (Rust policy, wire, recurrence, HTTP and PostgreSQL suites listed in the owners' `Cargo.toml` test targets), plus TypeScript transport suites under `tests/unit/assets/` and `tests/unit/maintenance/`.

### `-05` Release review

Submit the family for release review with evidence, not screenshots:

- Per-journey closure matrix mapping section 2 journeys to `-02` standalone proof, `-03` Shell proof and `-04` round-trip results, with the denied-role cases named.
- Retained TypeScript consumer inventory after cutover (section 4) with the retirement criteria met or explicitly deferred per consumer; no legacy route deleted without its proven replacement, and no route-count claim without the deleted paths named.
- Known limitations carried openly: manual-only preventive generation unless a scheduler is separately accepted (section 5), Finance-owned monthly depreciation and policies, and any intent-map gaps that remain (write journeys verified against code rather than intent rows).
- Readiness evidence recorded separately from approval, per `GOAL.md`: `-05` records readiness and approval status; it does not infer release authorisation.

## 4. Retained TS consumers and retirement criteria

The Rust owners execute the user-facing commands today, but TypeScript consumers remain on read, purchase, record-source, attachment, metric and executive paths. They must keep working until each is proven replaced. "Retire only after proving replacement" (`GOAL.md`) applies per consumer: a consumer retires only when a Dioxus or native replacement demonstrably covers the same journey, the same permissions and the same data, the affected suites pass against the replacement, and remaining callers are shown empty by search over the tree.

Retained consumers found at discovery time:

| Consumer | Where | What it still does |
| --- | --- | --- |
| Assets purchase controls | `modules/assets/server/src/adapters/purchases.ts`, `record-purchases.ts`, `attachment-purchases.ts`, `metric-purchases.ts` and `public/` barrels | Decides `newWork`, `settleExisting` and `history` access for capabilities `assets.register`, `assets.custody`, `assets.maintenance`, `assets.downtime`, `assets.preventive` and `assets.parts-costs`, including shadow-mode reads. The Dioxus UI reads the same control facts; it must not mint its own. |
| Assets record and attachment sources | `modules/assets/server/src/adapters/attachment-read.ts`, `attachments-policy-facts.ts`, `attachments-service-facts.ts`, `attachments-operational-facts.ts` | Supplies owner-source facts for Records exists checks and Files attachment policy on `asset` targets. |
| Assets metrics and obligations | `modules/assets/server/src/adapters/executive-metric-projections.ts`, `package-obligations.ts`, `financial-workflow-sources.ts`, mirrored under `modules/maintenance/server/src/adapters/` | Executive metric definitions (active assets, condition and location, retirements, open and blocked work, downtime) and package-obligation facts. |
| Native read transport and caller-unit plans | `modules/assets/server/src/adapters/native-assets-read.ts`, `native-caller-unit.ts`; `modules/maintenance/server/src/adapters/native-preventive-read.ts`, `work.ts`, `native-org-nodes.ts` | Calls the Rust readers from retained Next pages and executes owner read/guard/lock/predicate plans inside caller transactions. This is the seam that keeps workplace presenters working; it retires only when no presenter or cross-owner caller executes plans. |
| Maintenance purchase, calendar, finance and settlement sources | `modules/maintenance/server/src/adapters/purchase-sources.ts`, `calendar-maintenance-facts.ts`, `finance-record-sources.ts`, `asset-settlement-refs.ts`, `attachment-read-sources.ts`, `attachments-*-facts.ts` | Work-source, calendar, finance-record and settlement facts for retained consumers. |
| Cross-owner importers | `modules/collaboration/server/src/adapters/staff-notifications.ts`, `modules/commercial/server/src/adapters/owner-package-obligations.ts`, `modules/work-projection/server/src/adapters/calendar/maintenance.ts` and `work-items.ts`, `modules/files/server/src/adapters/attachments/policy.ts`, `service.ts`, `hospitality-purchases.ts`, `modules/finance/server/src/adapters/attachment-purchases.ts`, `document-purchases.ts`, `assets-package-obligations.ts`, `platform/runtime/server/src/adapters/executive/evidence.ts` and `metrics.ts` (verified by import search at discovery) | Notifications, package obligations, calendar and work items, attachment policy, Finance document purchases and executive evidence that still consume assets or maintenance facts. |
| Workplace presenters and owner UI routes | `platform/workplace/src/routes/holdings/[holdingSlug]/services/assets/`, `_presenters/assets/`, `_presenters/maintenance/`; `modules/assets/ui/` routes, components, lib and server adapters; `apps/assets/` re-exports | The current user-facing Next implementation of every section 2 journey. These stay authoritative until `-02` and `-03` prove their replacements journey by journey. |
| Finance fixed-asset TypeScript | `modules/finance/server/src/public/finance-assets.ts` (re-exporting `adapters/finance-assets`), `assets-financial-workflow.ts`, `assets-posting-prerequisites.ts`; `modules/finance/ui/src/components/finance-asset-console.tsx` | Finance-owned prepare, recognise, depreciate, dispose, policy and policy-run behaviour behind the Finance app surfaces. Retirement here belongs to P05-FINANCE, but ASSETS `-02` depends on its recognised-asset and journal reads, so replacement proof must cover the link and evidence paths even while Finance keeps its own writers. |

Retirement criteria, applied in order per consumer:

1. Replacement proven: the Dioxus surface (and Shell integration, for user-facing consumers) completes the same journeys with the same allow and deny outcomes and the same persisted data, verified by the `-04` round trips.
2. Callers empty: a tree-wide search shows no remaining importer of the consumer outside the replacement and its tests; test oracles that keep a writer tree reachable are deleted or moved in the same step, not left as a reason to retain production code.
3. Suites green on the replacement: the owner Rust suites and the transport suites named in section 3 pass without the retired consumer in the path.
4. Route and file deletions recorded exactly: each retired Next route or presenter lists its deleted paths and the replacement path that now serves the journey; partial cutovers record a zero route-file delta rather than a projected saving.

The internal plan ports (`read-plan`, `guard-plan`, `lock-plan`, `predicate-plan`, `command-plan`) are retained consumers, not user surfaces. Each retires under the same four criteria when its last caller executes plans natively; until then they stay mounted and fail closed for unregistered targets.

## 5. Entry criteria for `-02`, blockers and risks

`-02` dispatch requires all of the following:

- [ ] **P04-READY gate passed.** `GOAL.md` P04 requires reviewed P04-READY evidence before dispatching product implementation: first-administrator bootstrap, branch and organization login, offline expiry, role-specific Tiles and Inbox, deep links, isolated window contexts, and macOS Local, Server and free LAN modes. In `docs/status/foundation/queue.json`, `P04-READY` ("Certify the shared base for per-app teams") is `planned`, as are `P04-LOGIN`, `P04-SHELL` and `P04-LOCAL`. This `-01` scope document is the only ASSETS task permitted before the gate; `-02` product implementation must not start on it alone.
- [ ] This scope definition (`-01`) reviewed: family boundary (operational register plus maintenance versus Finance fixed assets), journey inventory with its intent gaps, and the retained-consumer list accepted as the `-02` checklist.
- [ ] Finance boundary confirmed with P05-FINANCE: recognised-asset candidates, journal-evidence links and prerequisite reads (charts, accounts, periods, rates) available to the standalone Dioxus surface with the same authority refusals.
- [ ] Files and Records target authorisation for `asset`, `maintenance_work` and `maintenance_plan` confirmed for the attachment panels, including settle-existing purchase gating.

Blockers and gaps at discovery time:

- P04-READY remains `planned` (above). ASSETS standalone work depends on login, role start pages and window isolation that P04 owns.
- No Dioxus assets crate, screen or Shell destination exists yet; `-02` starts from the shared `platform/ui/` logic and launcher patterns proven in P03, not from an assets-specific shell.
- No automatic preventive-plan scheduler was found. Stream S06 speaks of "preventive-plan POST/scheduled generation", but the only generation path in the tree is the manual `generate` action gated to the plan owner or a reviewer (`preventive_plan.rs` `require_action`), and no interval job for due-plan generation exists in `platform/runtime/server/src/adapters/runtime/jobs.ts` or `platform/composition/src/maintenance.rs`. `-02` must therefore scope generation as manual unless a scheduler task is separately accepted; claiming scheduled generation without a job would fabricate behaviour.
- The intent map has no write-journey rows and no `maintenance` owner rows (section 2). `-02` acceptance for writes rests on code-traced journeys and `-04` round trips, and the gap stays recorded until intent rows are added.

Risks:

- Dual asset concepts drifting apart: the operational register and the Finance fixed asset share codes, names and costs by convention only. A broken `link-finance` or a stale linked version silently disconnects physical custody from capitalised value; `-04` must round-trip the link in both directions (register to Finance card, accounting to physical links).
- Independent-approval erosion: retirement approval, acquisition recognition, disposal posting and plan activation each require a different authorised person. A UI that merely hides the button without the server refusal would pass screenshots and fail audits; every case needs a denied-actor attempt in `-04`.
- Dual writers during cutover: retained TypeScript plan execution and the native routers can both write register, work and plan state. Until section 4 criteria are met per consumer, version conflicts are the only guard; `-02` must keep `expectedVersion` and idempotency discipline rather than adding a client-side merge.
- Purchase enforcement drift: shadow, disabled and enforced modes (`assetsPackageEnforcementMode`) change whether capability checks refuse or merely observe. Dioxus controls must render from the same purchase facts the server enforces, or denied roles will see actionable forms that the server refuses late.
- Recurrence and time zones: preventive plans keep local wall-clock times across DST transitions (`domain/recurrence.rs` resolves gaps forward, bounded search). Off-by-one occurrence or next-due results surface as duplicate or missing work orders; recurrence is exercised by the existing Rust suites and must be re-proven, not re-derived, in `-04`.
- Spare-part coupling: `issue-part` writes lot consumptions and journal-linked costs across Inventory and Finance. A Dioxus form that posts without the lot balance versions or that hides the journal link from `finance.read` holders would break the costing trail the work detail presenter shows today.

## 6. Evidence commands

A reviewer can rerun each command from the checkout root to confirm today's claims. Expected results are stated for the discovery HEAD `032d25f17f` on branch `codex/erpx-dioxus-foundation`; any mismatch falsifies the corresponding claim and must be reconciled before `-02`.

```bash
# Queue state: P04-READY and P05-ASSETS-01..05 all planned
python3 -c "import json; q=json.load(open('docs/status/foundation/queue.json')); print(q['branch'], q['baseline']); [print(t) for t in q['tasks'] if t['id']=='P04-READY' or t['id'].startswith('P05-ASSETS')]"

# Intent coverage: 28 assets rows in sales.csv, 14 finance asset rows in finance.csv, no maintenance-owner rows anywhere
grep -c ",assets," docs/status/foundation/intents/sales.csv
grep -ci "asset" docs/status/foundation/intents/finance.csv
grep -c ",maintenance," docs/status/foundation/intents/*.csv

# No contracts/next tree; backend contract lists both owners, UI contract lists neither
ls contracts/
python3 -c "import json; d=json.load(open('contracts/modules/backend-modules.json')); print([m['id'] for m in d['modules'] if 'asset' in m['id'] or 'maintenance' in m['id']])"
python3 -c "import json; d=json.load(open('contracts/modules/ui-modules.json')); print([m['id'] for m in d['modules'] if 'asset' in m['id'] or 'maintenance' in m['id']])"

# App and owner layout: assets app re-exports owner UI; no products/assets assembly
ls apps/assets/src/app/holdings/
cat "apps/assets/src/app/holdings/[holdingSlug]/services/assets/register/page.tsx"
ls products/

# Native routers and their paths
grep -n "route(" modules/assets/server/src/adapters/asset_http.rs modules/assets/server/src/adapters/financial_assets_http.rs modules/assets/server/src/adapters/asset_accounting_http.rs modules/assets/server/src/adapters/native_read_http.rs modules/maintenance/server/src/adapters/http.rs

# Domain actions behind the write journeys
grep -n "pub enum AssetAction" -A 8 modules/assets/server/src/domain/asset.rs
grep -n "pub enum MaintenanceChangeAction" -A 12 modules/maintenance/server/src/domain/work_input.rs
grep -n "pub enum MaintenancePreventiveAction" -A 8 modules/maintenance/server/src/domain/preventive_input.rs

# Consoles implementing today's write journeys
grep -n "Register asset\|link-finance\|retire-request\|retire-approve" modules/assets/ui/src/components/asset-maintenance-console.tsx
grep -n "Open work order\|issue-part\|Complete work" modules/assets/ui/src/components/asset-maintenance-console.tsx
grep -n "Generate due work\|Review and activate" modules/maintenance/ui/src/components/maintenance-preventive-console.tsx

# No automatic preventive scheduler in the runtime jobs or composition maintenance wiring
grep -n "preventive" platform/runtime/server/src/adapters/runtime/jobs.ts
grep -n "interval\|tokio::spawn" platform/composition/src/maintenance.rs

# Retained TypeScript consumers still present beside the Rust owners
ls modules/assets/server/src/adapters/*.ts modules/maintenance/server/src/adapters/*.ts

# Existing oracle suites for -04
ls tests/unit/assets/ tests/integration/assets/ tests/unit/maintenance/ tests/integration/maintenance/
```

Expected results at discovery HEAD `032d25f17f`: the queue printout shows `P04-READY` and all five `P05-ASSETS-*` tasks `planned`; intent counts print `28`, `14` and all-zero maintenance counts; `ls contracts/` shows `modules` and `plugins` only; the backend-contract query prints `['erpx-server-assets', 'erpx-server-maintenance']` and the UI-contract query prints `[]`; the app register page is a one-line re-export of the `@erpx/assets-ui` route; `ls products/` has no `assets` entry; router greps print the five paths in section 1; the scheduler greps print no generation job; the adapter listings print the retained TypeScript files named in section 4.

## 7. Release review submission (P05-ASSETS-05)

Refreshed for `P05-ASSETS-05` ("Submit for release review") on branch `codex/erpx-dioxus-foundation` at HEAD `6777bc0fd5`, against the bind-mounted working tree as inspected (uncommitted lane work is present under `products/assets/ui/`, `apps/launcher/` and `platform/ui/`; evidence below describes that tree, not only committed code). This rewrite supersedes the previous §7 submission text, which described a four-method read-only slice at `20a10fff30`; that shape no longer exists. §§1–6 above are retained unchanged and are not re-judged here. Submission for review is not certification and not release authorization (see §3 `-05`): anything marked unproven or absent below must be treated as unproven by the reviewer, and no journey without allowed+denied evidence — and no write without a round-trip witness — is waived.

The crate is `erpx-assets-product-ui` (`products/assets/ui/`). `AssetsPort` (`src/port.rs`) now has 42 methods: 4 required (`list_assets`, `get_asset`, `list_work`, `get_work`) and 38 defaulted, all 42 implemented by `HttpAssetsPort` over `erpx_client::Transport` (GET reads plus POST commands with `expectedVersion` and `Idempotency-Key`). Coverage added since the previous submission: asset detail/workspace reads and create/place/condition/link-finance/retire-request/retire-approve commands; work workspace/detail reads and create/schedule/start/block/resume/complete/cancel/issue-part commands; preventive-plan list/detail reads and create/revise/activate/generate/pause/cancel commands; financial-asset list/detail reads, create/edit/cancel/recognize commands, prepare/decide-disposal commands, and chart/account/period/rate setup commands. Public screens (`src/screens.rs`) are `AssetsHome`, `AssetList`, `AssetRecord`, `WorkList`, `WorkRecord`, `PlanList`, `PlanRecord`, `FinancialList` and `FinancialRecord`; record screens render their write panels (custody/condition/link/retire for assets, lifecycle/spares for work, actions for plans and financial assets) and refresh on save. The crate also exports a stacked-lists `AssetsStandalone` (Home + the five lists) which no consumer uses.

Consumers as they exist now: standalone `apps/launcher/src/assets.rs` (`AssetsStandalone`, selected by `ERPX_STANDALONE_PRODUCT=assets` via `apps/launcher/src/main.rs`) is a 9-tab navigator (Home, Assets, Asset, Work, Work record, Plans, Plan, Financial assets, Financial asset) wired to all five lists and all four record screens; records open through a typed number/ID lookup in the launcher, not from list-row selection. The Shell panel in `platform/ui/src/foundation.rs` (`AssetsPanel`, gated by `assets_active`: assets area plus a server section or permission tile) still renders only `AssetsHome` + `AssetList` + `WorkList` stacked — no record, plan or financial screen is reachable inside the Shell. Test evidence is in `products/assets/ui/tests/screen_tests.rs` over three in-process fakes (`Rec` read transport, `CmdRec` command transport, `Mock` port): port-level request/parse/command tests plus pure helper/blocker/input tests. The Dioxus components themselves have no rendered-DOM tests (no `VirtualDom`/SSR rendering in the suite; the nearest test, `financial_fixture_rows_render_deterministically`, asserts row-helper output only).

Verbatim crate test result, run in the Foundation container (Docker context `colima-erpx-foundation`, key `checkout-arch-rust1.99.1`, service `workspace`, `/workspace/erpx`, `ERPX_BUN_BIN=/usr/local/bin/bun`, `CARGO_BUILD_JOBS=1`) with `cargo test --locked -p erpx-assets-product-ui --test screen_tests`. The build emitted 14 Dioxus deprecation warnings (keys only allowed on the first node in a block, in record/list screens); tests then ran as follows:

```text
     Running tests/screen_tests.rs (target/debug/deps/screen_tests-ea4f99fa87f969a6)

running 102 tests
test empty_pages_have_no_rows ... ok
test css_consumes_tokens_and_reduced_motion ... ok
test create_work_blocker_gates_on_options ... ok
test error_lines_and_retry_flags ... ok
test financial_action_blockers_gate_independent_roles ... ok
test financial_create_blocker_gates_roles ... ok
test financial_fixture_rows_render_deterministically ... ok
test financial_intents_retain_original_request_only ... ok
test financial_key_pick_helpers_and_minor_decimal ... ok
test financial_recognize_and_disposal_input_errors_gate_roles ... ok
test financial_setup_blockers_gate_each_kind ... ok
test financial_setup_input_errors_cover_each_kind ... ok
test financial_asset_input_errors_cover_each_field ... ok
test http_condition_and_link_finance_post_real_commands ... ok
test http_command_errors_map_by_status ... ok
test http_by_id_denied_and_down_are_errors_not_none ... ok
test http_context_headers_carry_full_selection_and_strip_stale ... ok
test http_create_asset_validation_and_receipt_mismatch_fail_locally ... ok
test http_create_asset_posts_real_registration ... ok
test http_create_financial_posts_real_command_and_receipt ... ok
test http_create_financial_validation_and_receipt_fail_locally ... ok
test http_create_work_posts_open_and_scheduled ... ok
test http_create_plan_posts_real_command_and_receipt ... ok
test http_denied_lists_are_errors_not_empty_pages ... ok
test http_disposal_validation_stays_local ... ok
test http_edit_cancel_recognize_post_real_commands ... ok
test http_financial_setup_validation_and_receipt_fail_locally ... ok
test http_financial_setups_post_wrapped_commands ... ok
test http_generic_404_detail_is_error_not_none ... ok
test http_financial_context_key_and_detail_lists_parse ... ok
test http_financial_errors_map_deterministically ... ok
test http_get_asset_detail_malformed_is_unavailable_not_none ... ok
test http_get_asset_parse_detail ... ok
test http_get_asset_detail_parse_by_id ... ok
test http_get_asset_detail_semantics ... ok
test http_get_financial_detail_parse_caps ... ok
test http_get_plan_detail_parse_by_id ... ok
test http_get_work_detail_not_found_is_none_and_bad_flag_fails ... ok
test http_get_work_detail_parses_server_view ... ok
test http_get_work_parse_detail ... ok
test http_get_work_workspace_parses_options ... ok
test http_get_workspace_parse ... ok
test http_issue_part_posts_real_command_and_receipt ... ok
test http_list_assets_parse_page ... ok
test http_list_assets_request_shape ... ok
test http_issue_part_validation_and_receipt_mismatch_fail_locally ... ok
test http_list_financial_parse_page_and_prerequisites ... ok
test http_list_financial_request_shape ... ok
test http_list_plans_malformed_is_unavailable_not_empty ... ok
test http_list_plans_parse_array_and_shape ... ok
test http_list_financial_unavailable_fails_closed ... ok
test http_list_work_parse_page ... ok
test http_malformed_asset_rows_are_unavailable_not_dropped_or_defaulted ... ok
test http_malformed_detail_is_unavailable_not_none ... ok
test http_malformed_work_rows_are_unavailable_not_dropped_or_defaulted ... ok
test http_missing_list_key_is_unavailable_not_empty ... ok
test http_not_found_detail_is_none ... ok
test http_null_optional_names_are_empty_not_identifier_fallbacks ... ok
test http_place_asset_posts_real_command_and_receipt ... ok
test http_place_asset_validation_stays_local ... ok
test http_plan_actions_post_each_action ... ok
test http_plan_detail_not_found_none_generic_and_denied_are_errors ... ok
test http_plan_validation_and_receipt_mismatch_fail_locally ... ok
test http_prepare_and_decide_disposal_post_real_commands ... ok
test http_retire_receipt_mismatch_and_short_reason_fail ... ok
test http_retire_request_and_approve_post_distinct_actions ... ok
test http_revise_plan_posts_id_and_expected_version ... ok
test http_schedule_and_complete_post_their_fields ... ok
test http_two_windows_keep_separate_company_and_branch_contexts ... ok
test http_unauthorized_and_forbidden_map_distinctly ... ok
test http_unavailable_on_transport_and_server_errors ... ok
test http_work_detail_malformed_spares_are_unavailable_not_dropped ... ok
test http_work_lifecycle_posts_real_commands ... ok
test http_validation_errors_stay_local ... ok
test http_workspace_denied_and_down_are_errors_not_empty_views ... ok
test http_work_receipt_mismatch_and_conflict_map ... ok
test http_work_validation_stays_local ... ok
test input_errors_and_command_keys_hold_boundaries ... ok
test issue_blockers_and_inputs_match_server_policy ... ok
test issue_intent_guard_blocks_changed_retry ... ok
test link_candidates_match_server_accepted_set ... ok
test mock_asset_list_then_by_id_read ... ok
test mock_failure_surfaces_error ... ok
test mock_work_list_then_by_id_read ... ok
test money_formats_minor_units ... ok
test place_blocker_requires_finance_link_for_cost_bearing_asset ... ok
test place_intent_guard_blocks_changed_retry ... ok
test plan_key_shape_and_datetime_input_round_trip ... ok
test plan_role_gates_match_server_policy ... ok
test plan_save_input_errors_hold_server_boundaries ... ok
test retirement_review_blockers_enforce_independent_reviewer ... ok
test revise_and_create_plan_blockers_follow_server_admission ... ok
test role_blockers_match_server_permissions ... ok
test scheduled_label_formats_epoch_ms_and_unscheduled ... ok
test spare_quantity_and_labels_hold_milli_boundaries ... ok
test work_datetime_ms_converts_utc_wall_time ... ok
test work_input_errors_hold_server_boundaries ... ok
test work_intent_guards_block_changed_retry ... ok
test work_key_shape_is_action_prefixed_nonce ... ok
test work_role_blockers_match_owner_and_reviewer_policy ... ok
test plan_intent_guards_block_changed_retry ... ok
test workspace_filters_and_custody_counts_use_real_rows ... ok

test result: ok. 102 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
```

### Journey-to-evidence table (§2 journeys)

Verdicts: **Crate-proven (transport level)** means a port method, a screen and recording-transport/helper tests exist and pass for that journey core; it does not mean the journey is proven live or rendered. **Partial** means only part of the inventoried journey exists. **Absent remainder** means no port method or screen exists. Component rendering is unproven for every row (no rendered-DOM tests).

| Journey | Verdict | Port method / screen | Evidence (test names) or remainder |
| --- | --- | --- | --- |
| App shell and sign-in; Holding shell; Work-role picker; Account continuation | Absent remainder | none; denial text only in `fail_block` | `http_unauthorized_and_forbidden_map_distinctly`, `error_lines_and_retry_flags` prove 401→sign-in-required and 403→permission-required lines; no shell, sign-in form, role picker or account-continue flow in this crate |
| Workspace entry and launch | Absent remainder | none | no launch port/screen; signed-out redirect and entry-failure behavior unproven here (launcher selection is host wiring, not crate evidence) |
| Workspace index | Partial | `list_assets`/`list_work`/`get_workspace`; `AssetsHome` tiles + custody board | counts and custody counts via `http_list_assets_parse_page`, `http_list_work_parse_page`, `http_get_workspace_parse`, `workspace_filters_and_custody_counts_use_real_rows`; denied/down tiles fail closed (`http_workspace_denied_and_down_are_errors_not_empty_views`). Absent: `DestinationIndex` topics/views (`register`/`accounting`/`maintenance`/`plans`) as Shell destinations; tile `more` still hardcoded `false` |
| Register list | Partial (transport level) | `list_assets`; `AssetList` (client custody filter), `AssetsHome` Register tile | found `http_list_assets_parse_page`, `http_list_assets_request_shape` (URL `/api/v1/holdings/acme/assets`, context/host/`accept` headers, stale context stripped), `empty_pages_have_no_rows`, `mock_asset_list_then_by_id_read`; malformed `http_malformed_asset_rows_are_unavailable_not_dropped_or_defaulted`, `http_missing_list_key_is_unavailable_not_empty` (never an empty page); denied `http_denied_lists_are_errors_not_empty_pages`, `http_unauthorized_and_forbidden_map_distinctly`; transport `http_unavailable_on_transport_and_server_errors`. Absent: server search, org-unit, category and status filters (bare `GET /assets`; custody filter is client-side over the returned page) and pagination beyond the first page (no cursor in `AssetPage`) |
| Register detail and sections (incl. `@record` twin) | Partial (transport level) | `get_asset`/`get_asset_detail`; `AssetList` board, `AssetRecord` (standalone lookup tab only) | found `http_get_asset_parse_detail`, `http_get_asset_detail_parse_by_id`, `http_get_asset_detail_semantics`, `mock_asset_list_then_by_id_read`; code-aware not-found `http_not_found_detail_is_none` (`ASSET_NOT_FOUND` → `Ok(None)`), generic/codeless 404 → error (`http_generic_404_detail_is_error_not_none`); malformed `http_malformed_detail_is_unavailable_not_none`, `http_get_asset_detail_malformed_is_unavailable_not_none`; denied/down `http_by_id_denied_and_down_are_errors_not_none`. Absent: requested-section handling, `@record` drawer variant, immutable history (`AssetDetailView` carries no history), attachments panel |
| Asset photos and documents | Absent remainder | none | no document port/screen in this crate; all `asset` purposes and settle-existing gating unproven |
| Report an asset issue | Absent remainder | none | no Support link/port; `sourceKind=asset` handoff unproven (Support creation stays P05-SUPPORT) |
| Register an asset; Place into service; Record condition; Link a recognised Finance asset; Request retirement + independent approval | Crate-proven (transport level) | `get_workspace`/`create_asset`, `place_asset`, `record_condition`, `link_finance`, `request_retirement`/`approve_retirement`; `AssetList` register form, `AssetRecord` panels | commands `http_create_asset_posts_real_registration`, `http_place_asset_posts_real_command_and_receipt`, `http_condition_and_link_finance_post_real_commands`, `http_retire_request_and_approve_post_distinct_actions`; local validation/receipt `http_place_asset_validation_stays_local`, `http_create_asset_validation_and_receipt_mismatch_fail_locally`, `http_retire_receipt_mismatch_and_short_reason_fail`, `http_command_errors_map_by_status`; gates `role_blockers_match_server_permissions`, `retirement_review_blockers_enforce_independent_reviewer`, `link_candidates_match_server_accepted_set`, `place_blocker_requires_finance_link_for_cost_bearing_asset`, `place_intent_guard_blocks_changed_retry`, `input_errors_and_command_keys_hold_boundaries`. No live round-trip (see below) |
| Accounting workspace and prerequisites; Prepare/edit/cancel financial draft; Independently recognise; Prepare/post disposal | Crate-proven (transport level) for the Assets financial-assets surface | `list_financial`/`get_financial_detail`, `create_financial`/`edit_financial`/`cancel_financial`/`recognize_financial`, `prepare_financial_disposal`/`decide_financial_disposal`, `create_financial_chart`/`_account`/`_period`, `confirm_financial_rate`; `FinancialList`, `FinancialRecord` (standalone only) | reads `http_list_financial_request_shape`, `http_list_financial_parse_page_and_prerequisites`, `http_list_financial_unavailable_fails_closed`, `http_get_financial_detail_parse_caps`, `http_financial_context_key_and_detail_lists_parse`; commands `http_create_financial_posts_real_command_and_receipt`, `http_edit_cancel_recognize_post_real_commands`, `http_prepare_and_decide_disposal_post_real_commands`, `http_financial_setups_post_wrapped_commands`; validation/receipt `http_create_financial_validation_and_receipt_fail_locally`, `http_disposal_validation_stays_local`, `http_financial_setup_validation_and_receipt_fail_locally`, `http_financial_errors_map_deterministically`; gates `financial_create_blocker_gates_roles`, `financial_action_blockers_gate_independent_roles`, `financial_setup_blockers_gate_each_kind`, `financial_intents_retain_original_request_only`. Absent here: monthly depreciation posting and depreciation policies (Finance-owned, §1) |
| Maintenance list | Partial (transport level) | `list_work`; `WorkList`, `AssetsHome` Maintenance work tile | found `http_list_work_parse_page`, `empty_pages_have_no_rows`, `mock_work_list_then_by_id_read`; malformed `http_malformed_work_rows_are_unavailable_not_dropped_or_defaulted`, `http_missing_list_key_is_unavailable_not_empty`; denied `http_denied_lists_are_errors_not_empty_pages`, `http_unauthorized_and_forbidden_map_distinctly`; transport `http_unavailable_on_transport_and_server_errors`. Absent: filters, pagination, downtime summary |
| Open a work order; Schedule/reassign; Start/block/resume; Issue spare parts; Complete; Cancel | Crate-proven (transport level) | `get_work_workspace`/`create_work`, `schedule_work`, `start_work`, `block_work`, `resume_work`, `complete_work`, `cancel_work`, `issue_part`; `WorkList` create form, `WorkRecord` action/spare panels | commands `http_create_work_posts_open_and_scheduled`, `http_work_lifecycle_posts_real_commands`, `http_schedule_and_complete_post_their_fields`, `http_issue_part_posts_real_command_and_receipt`; validation/receipt/conflict `http_work_validation_stays_local`, `http_issue_part_validation_and_receipt_mismatch_fail_locally`, `http_work_receipt_mismatch_and_conflict_map`, `http_work_detail_malformed_spares_are_unavailable_not_dropped`; gates `work_role_blockers_match_owner_and_reviewer_policy`, `work_input_errors_hold_server_boundaries`, `create_work_blocker_gates_on_options`, `issue_blockers_and_inputs_match_server_policy`, `work_intent_guards_block_changed_retry`, `issue_intent_guard_blocks_changed_retry`, `work_datetime_ms_converts_utc_wall_time`, `spare_quantity_and_labels_hold_milli_boundaries`. No live round-trip (see below) |
| Work detail and sections (incl. `@record` twin) | Partial (transport level) | `get_work`/`get_work_detail`; `WorkList`, `WorkRecord` (standalone lookup tab only) | found `http_get_work_parse_detail`, `http_get_work_detail_parses_server_view`, `mock_work_list_then_by_id_read`, `scheduled_label_formats_epoch_ms_and_unscheduled` (scheduled time now rendered in detail); code-aware not-found `http_not_found_detail_is_none` (`MAINTENANCE_WORK_NOT_FOUND` → `Ok(None)`), generic 404 → error (`http_generic_404_detail_is_error_not_none`); malformed `http_malformed_detail_is_unavailable_not_none`, `http_get_work_detail_not_found_is_none_and_bad_flag_fails`; history and issued consumptions render from `WorkDetailView` (`http_work_detail_malformed_spares_are_unavailable_not_dropped`). Absent: `@record` drawer variant, `maintenance_work` document panel, journal hyperlink for `finance.read` holders (consumption `journal_status` is text only), scheduled time in list rows (`work_row` amount still empty) |
| Preventive plans list; Plan detail and generated work | Crate-proven (transport level) | `list_plans`/`get_plan_detail`; `PlanList`, `PlanRecord` (standalone only) | `http_list_plans_parse_array_and_shape`, `http_list_plans_malformed_is_unavailable_not_empty`, `http_get_plan_detail_parse_by_id`, `http_plan_detail_not_found_none_generic_and_denied_are_errors` (`MAINTENANCE_PLAN_NOT_FOUND` → `None`); history/occurrences via `plan_view` fixtures. Absent: generated-work navigation proof beyond seeded occurrence rows; Shell reachability (no plan screen in `AssetsPanel`) |
| Create/revise a preventive plan; Independently activate; Generate due work; Pause/cancel | Crate-proven (transport level); generation manual only | `create_plan`/`revise_plan`, `activate_plan`, `generate_plan`, `pause_plan`, `cancel_plan`; `PlanList` form, `PlanRecord` panels | commands `http_create_plan_posts_real_command_and_receipt`, `http_revise_plan_posts_id_and_expected_version`, `http_plan_actions_post_each_action`; validation `http_plan_validation_and_receipt_mismatch_fail_locally`; gates `plan_role_gates_match_server_policy`, `revise_and_create_plan_blockers_follow_server_admission`, `plan_save_input_errors_hold_server_boundaries`, `plan_intent_guards_block_changed_retry`, `plan_key_shape_and_datetime_input_round_trip`. No automatic scheduler exists (§5 stands); live DST/occurrence proof owed |
| Finance fixed assets, depreciation and policies (boundary) | Absent (Finance-owned) | none | correctly out of ASSETS scope per §1; monthly depreciation, policies and policy runs remain P05-FINANCE. ASSETS financial-assets surface above covers recognition/disposal prerequisites only |
| Command safety across all writes | Crate-proven (transport level) | all POST methods; intent helpers in `screens.rs` | deterministic intent keys and retry-original-only guards (`place_intent_guard_*`, `work_intent_guards_*`, `issue_intent_guard_*`, `plan_intent_guards_*`, `financial_intents_retain_original_request_only`, `same_*` helpers), receipt id/version checks and 409-conflict mapping (`http_command_errors_map_by_status`, `http_work_receipt_mismatch_and_conflict_map`). No live replay/stale-version witness |

Write commands now exist in the port for every §2 mutation (register/place/condition/link-finance/retire, accounting prepare/recognise/dispose and setups, work lifecycle/issue-part, plan create/revise/activate/generate/pause/cancel) and each has recording-transport command tests. The intent map still has no write rows (§2 introduction), so write behaviour remains code-traced only, and no write round-trip witness against a live gateway/PostgreSQL exists in this crate.

### Allowed and denied roles

Client side (read in live code): HTTP errors map by status in `FetchError::into_error` and `command_error` (`src/port.rs`) — 401 → `AssetsError::Unauthorized` ("Sign in required"), 403 → `AssetsError::Forbidden` (permission-required text), 404 → `NotFound`, 400/422 → `Invalid`, 409 on commands → `Invalid` with a refresh instruction, transport/5xx → `Unavailable`. The 401/403 conflation recorded in the previous submission is fixed: `error_line` now renders distinct sign-in and permission texts, proven by `http_unauthorized_and_forbidden_map_distinctly`, `http_denied_lists_are_errors_not_empty_pages` (403 on lists is an error, never an empty page), `error_lines_and_retry_flags` and `mock_failure_surfaces_error`. Code-aware detail not-found is distinct only for owner codes (`ASSET_NOT_FOUND`, `MAINTENANCE_WORK_NOT_FOUND`, `MAINTENANCE_PLAN_NOT_FOUND` → `Ok(None)` → not-found block, `http_not_found_detail_is_none`, `http_plan_detail_not_found_none_generic_and_denied_are_errors`); generic/codeless 404s are errors (`http_generic_404_detail_is_error_not_none`). Local validation (empty slug/ids, field boundaries) fails as `Invalid` before any transport call (`http_validation_errors_stay_local` and the per-command validation tests). Role gates that mirror server policy are proven as pure helpers only: `role_blockers_match_server_permissions`, `work_role_blockers_match_owner_and_reviewer_policy`, `plan_role_gates_match_server_policy`, `financial_*_blockers_*`, `retirement_review_blockers_enforce_independent_reviewer`. Request context handling is proven at transport level, including two-window isolation against independent contexts (`http_context_headers_carry_full_selection_and_strip_stale`, `http_two_windows_keep_separate_company_and_branch_contexts`); the port sends company/assignment/revision/assignment-version plus optional branch/department/module/destination/proof headers, stripping stale caller-supplied context headers, and no `x-erpx-api-transport` header (see the public-transport hazard below).

Unproven: no test exercises a live signed-in member, signed-out visitor, other-holding actor, member without `records.read`, member with `assets` but not `maintenance` (or the reverse), or any purchase-capability denial against the real gateway, so holding isolation, the register-vs-maintenance module split, context expiry, and every shell/entry denied case remain unproven for this family. Helper-level gate tests use fixtures authored to match server policy by reading; they are not server refusals witnessed over HTTP.

### Data round-trip statement

Proven by the recording-transport (`Rec`/`CmdRec`) and mock tests (102 passed, above): request shapes (holding-scoped URLs for assets, maintenance, plans and financial-assets, including `?id=` detail reads and POST command bodies with `expectedVersion`/`Idempotency-Key`); strict response parsing with malformed rejection to `Unavailable` (missing envelopes/lists, missing or camelCase-substituted required fields, id mismatches, malformed spare/plan/financial rows — never dropped or defaulted); found values preserved through parsing for register, workspace, work, plan and financial views; every POST command's wire shape and receipt handling (id/version/status checked, mismatches fail locally, 409 maps to refresh-`Invalid`); local validation making zero transport calls; deterministic intent keys with retry-original-only guards; and CSS token/reduced-motion consumption (`css_consumes_tokens_and_reduced_motion`).

Not proven and owing live proof: every read and write against the real gateway and PostgreSQL. No live server or database is exercised by this crate's tests — `Rec`/`CmdRec`/`Mock` are in-process fakes whose fixtures were authored to the port's expected field names, cross-checked against server code by reading for this submission, not by a live call. There is therefore no screen → owner port → PostgreSQL → independent re-read witness for any mutation (§3 `-04`), no live idempotency replay, stale-version-after-concurrent-write, purchase-denial-leaves-nothing-changed, or audit proof, and no rendered-DOM/renderer evidence (Blitz/Web fallback, narrow/medium/wide layouts, keyboard focus, reduced motion in a real renderer) for any screen. The §3 `-04` round trip remains entirely open live; this crate has only the recording-transport half of that proof.

### Server and port gaps affecting journeys

- **Downtime evidence has no port method.** The server mounts `GET .../maintenance/downtime-evidence` (bounded query in `modules/maintenance/server/src/adapters/http.rs`); this crate has no downtime method or screen, so start/block/resume-derived downtime is invisible here.
- **Documents/attachments have no port method.** No Files/Records panel exists in `screens.rs` for `asset` or `maintenance_work` targets; settle-existing gating for attachments is unproven.
- **Code-aware 404 depends on the owner code surviving transport.** Detail reads map only the owner not-found codes to `Ok(None)` (`get_opt` in `src/port.rs`). Both owner routers apply a public-transport error mapping when `x-erpx-api-transport: public` is present (`public_command_error` in `asset_http.rs`; `public_maintenance_error` in `http.rs`), rewriting any non-`ASSETS_SOURCE_NOT_FOUND` `NotFound` to generic `NOT_FOUND`. This crate never sends `x-erpx-api-transport` (verified by search over the crate, launcher and `platform/ui`), so which shape arrives depends on the gateway path — unproven live. Through the public shape an absent record would surface as an error block, not the not-found block, while the recording-transport tests (which feed owner codes directly) pass either way. The not-found UX must not be claimed end-to-end until a live public-path read is witnessed.
- **Lists carry no server filters or pagination.** `list_assets`/`list_work`/`list_plans` send bare GETs with no parameters; `AssetPage`/`WorkPage`/`PlanPage` keep only `items` (workspace capability facts live on the separate workspace reads) and home tiles hardcode `more = false`, so a second page is unreachable and register search/org-unit/category/status filtering is unrepresentable. The custody filter and counts in `AssetsHome`/`AssetList` are client-side over the first returned page.
- **Shell reachability lags standalone.** `AssetsPanel` stacks only Home/AssetList/WorkList: `AssetRecord`, `WorkRecord`, `PlanList`, `PlanRecord`, `FinancialList` and `FinancialRecord` are reachable only in standalone (records via typed lookup). There is no `@record` drawer variant and no list-row-to-record navigation proof in either host.
- **Asset detail carries no history.** `AssetDetailView` exposes version, custodian, capability flags, Finance link state/options, people and retire requester, but no immutable history entries; work and plan details do carry history (`WorkEvent`/`PlanEvent`).

Code issues found during this review and deliberately not fixed (docs-only task): (1) the public-transport 404 remap hazard (above) — a live-path witness is owed before the not-found UX can be claimed; (2) dead pagination (`more` hardcoded `false`, no cursor followed) and bare list GETs; (3) `work_row` amount always empty and scheduled time absent from list rows (detail now renders `scheduled_at`, closing the previous submission's unrendered-field issue); (4) crate `AssetsStandalone` exported but unused, and `AssetsPanel` omitting records/plans/financial screens; (5) server `Unavailable`/`Invalid` messages are shown verbatim in the UI (`error_line`), so internal error text reaches the user unfiltered; (6) `money()` and `minor_decimal` assume two minor decimals for every currency, so a zero-decimal currency would misrender — no live currency matrix exists; (7) 14 Dioxus deprecation warnings (key placement) in the container build. Closed since the previous submission: 401/403 now map to distinct errors/texts, and `scheduled_at` is parsed and rendered in work detail. No other defects were observed; strict-envelope parsing, id-mismatch rejection, context-header replacement, command receipt checks and transport-error mapping behaved as tested.

### Recommendation: go / no-go for release review

**GO for release review of this refreshed evidence; NO-GO for certification of the ASSETS family, for release, or for retirement of any TypeScript consumer in §4.**

The crate now proves, at recording-transport/helper level, one shared Dioxus surface covering all four views: register custody lifecycle, maintenance work lifecycle with spare-part issue, preventive plans, and the Assets financial-assets prerequisites/recognition/disposal surface — with found/not-found/malformed/denied/transport states, code-aware detail 404s under the private transport shape, strict malformed-row rejection, local validation, command receipts/conflicts, independent-reviewer helper gates and context-header handling (102 tests passed, above). That is the whole of the GO, and it is submitted as review evidence only. Submission is not certification: by §3 `-05`, every journey without live allowed+denied evidence and every write without a live round-trip witness stays open here, not waived.

Blockers to family certification (all currently open):

1. No live proof: no read or write has been exercised against the real gateway/PostgreSQL from this crate, no live allowed/denied role (signed-out, other-holding, missing `records.read`, `assets`-only vs `maintenance`-only, purchase-denied, self-approval attempts) has been tested over HTTP, and no mutation has a screen → owner port → PostgreSQL → independent re-read witness with idempotency/version/audit behaviour.
2. No rendered evidence: the Dioxus components have no rendered-DOM, Blitz/Web renderer-matrix, or responsive/keyboard/reduced-motion browser proof — recording-transport, mock and pure-helper tests only.
3. Shell and entry remainders: Shell panel reaches lists only (no records, plans or financial screens, no `@record` drawer); shell/sign-in, holding shell, role picker, account continuation and launch have no crate surface; documents/attachments and report-an-issue handoff are absent; downtime evidence has no port method.
4. List completeness: bare first-page GETs with no server search/org-unit/category/status filters and no pagination; asset detail has no history; work list rows show no amount or scheduled time.
5. Not-found UX is transport-fragile: through the public-transport error remap (`NOT_FOUND`) an absent asset/work/plan becomes an error block instead of the not-found block; a live public-path witness is owed (§ server gaps). The §4 TypeScript consumers must keep working until a journey meets all four retirement criteria with live evidence, and the §5 P04-READY/manual-generation/Finance-boundary prerequisites remain open.

### -04 Verify correctness evidence (lane 250, 2026-12-19): partial, vintage binary

Provenance caveat: HEAD server build failed 3x on fleet OOM (finance rustc SIGKILL); drove workspace-A vintage binary (lane-211 lineage) with lane249 fresh DOM bundle — HEAD-binary rerun owed. PASS: configured install health 200/480 with jobs worker; sign-in->SSO->select->Shell home; Assets Home/register honest-empty (`canCreate:true`)/asset-record unknown `ASSET_NOT_FOUND`; Work record/Plans/Plan surfaces as `http 404 / Try again` error surfaces; preference save sanctioned write round trip PASS; denied API fresh jar PASS (401 `UNAUTHENTICATED`). BLOCKED: Shell Assets tile click never opened (locator; `?product=assets` entry PASS instead); Work list UI switch click no-op with API bare 404 at every leg (`maintenance_router` unreachable in driven binary — mount gap class like CRM lane 269); financial assets stamped oracle `503 ASSETS_FINANCIAL_READ_UNAVAILABLE` while UI misleadingly renders `Sign-in required — your session has expired` on a live session (401/503 error-mapping defect); asset create stamped API no-partial-write: THB `422 MANUAL_RATE_REQUIRED`, USD `409 CONFLICT` (branch reference unavailable, `nodes:[]` — fixture decision); denied browser leg blocked by containerd I/O fault. Teardown relays exact-pid killed; `docker-compose -p erpx250lane down -v` failed twice on meta.db EIO (daemon since recovered — verify cleanup). `-04` remains review. Evidence: `.scratch/dev/ember-native/lane250/REPORT.md`.

### Mount diagnosis (lane 278, 2026-12-19): maintenance targets starved by empty local profile

Mounts exist at HEAD but the local profile starves maintenance targets (bare 404): `maintenance_router` is merged under `existing-business` + non-empty `maintenance_targets`, but `into_development_configuration` hardcodes `maintenance_companies: BTreeMap::new()`, so the merge is skipped even at HEAD; `asset_router`/`financial_assets_router` are gated only on non-empty targets (financial 503 proves its mount was reached). The driven lane-250 binary was also vintage. UI error mapping was already correct at HEAD (401 → `Unauthorized`, stamped 503 `ASSETS_FINANCIAL_READ_UNAVAILABLE` → `Unavailable` with exact message, no sign-in copy), now pinned by a regression test in `products/assets/ui/tests/screen_tests.rs` (139/139 lead-verified). Seam queued behind the finance duplicate-fix lane (233, same PDA file): populate `maintenance_companies` mirroring the `operations_companies` local-co block, alongside the CRM `crm_companies` local-co line. Re-drive needs a HEAD-built `erpx-server`, populated targets, HEAD DOM bundle, and branch-node/THB-rate fixtures for create. Evidence: lane 278 result (this session).

## Release review submission pack (P05-ASSETS-05, lane 357, 2026-12-19)

Submission pack assembled docs-only (lane 357; no code, no new test claims) for `P05-ASSETS-05` ("Submit for release review") on `codex/erpx-dioxus-foundation`, checkout HEAD `37eec5a9f2` at assembly. It appends after §7 and the lane 250 `-04` evidence and lane 278 mount-diagnosis lines above and supersedes §7 only where §7 predates lane 250, lane 278, the lane 295 gate and the lane 319 mount fix; §7's journey-to-evidence table, allowed/denied roles, data round-trip statement, and earlier counts keep their recorded scope and lanes, and no locked number in §7 may be quoted without its lane and SHA. Submission for review is not certification and not release authorization (§3 `-05`): anything marked unproven, partial or pending below is unproven/partial/pending for the reviewer. Queue at assembly (read, not edited): `P05-ASSETS-01` done, `-02` review, `-03` review, `-04` review, `-05` review.

### `-02`/`-03`/`-04` verdicts packed (recorded evidence only)

| Task | Recorded verdict | Lane / commit pointers |
| --- | --- | --- |
| `-02` Standalone use | Review (queue). §7 crate surface: 42 port methods, 9 public screens, standalone 9-tab navigator in `apps/launcher/src/assets.rs`. Fail-closed gate landed in lane 295: `AssetsStandalone` resolves the live context before `HttpAssetsPort::new`, so signed-out mounts construct no port and fetch nothing, and signed-in mounts stamp the four `x-erpx-context-*` headers (6 launcher assets tests passed in lane 295). Live standalone drive is partial in lane 250 (below). | `e9719e24d3`; `.scratch/dev/ember-native/lane295/REPORT.md`; `.scratch/dev/ember-native/lane250/REPORT.md` |
| `-03` Open in ERPX (Shell integration) | Review (queue). §7 record stands: Shell `AssetsPanel` renders only `AssetsHome` + `AssetList` + `WorkList` — no record, plan or financial screen is reachable inside the Shell and there is no `@record` drawer variant. Lane 250: Shell Assets tile click BLOCKED by locator, `?product=assets` entry PASS instead. No Shell-completeness upgrade is claimed here. | §7 above; `.scratch/dev/ember-native/lane250/REPORT.md` |
| `-04` Verify correctness | Partial (lane 250, vintage binary — not all-legs PASS): health 200 / schema 480 `writesAllowed` sustained by the jobs worker; sign-in → SSO → select → Shell home PASS; Assets Home and register honest-empty PASS; asset-record unknown `ASSET_NOT_FOUND` PASS; Work record / Plans / Plan surfaces PASS as error surfaces; preference save sanctioned write round trip PASS; denied API fresh jar PASS (401 `UNAUTHENTICATED`). BLOCKED legs stand verbatim in the lane 250 line and report above. | `.scratch/dev/ember-native/lane250/REPORT.md`; drive HEAD `ea66c7f6a8`, lane-211-vintage server binary (`eacceb15e7` lineage) |

Supporting evidence already recorded (not re-run in this lane, counts bound to their lane/SHA): §7 `screen_tests` 102 passed at `6777bc0fd5` (container verbatim in §7); the lane 278 regression pin for the financial-unavailable copy, 139/139 lead-verified in `products/assets/ui/tests/screen_tests.rs` (`6caa58fbab`); lane 295 launcher gate tests 6 passed (`e9719e24d3`); lane 319 composition checks (`cargo check` exit 0, `pair_command` 70 passed, `local_configuration` 22 passed at `3a6a6ab39c`) cover the mount seams only, not live Assets journeys.

### Known residuals (not closed by this pack)

1. **Lane 250 is partial and vintage-binary.** HEAD server build failed 3x on fleet OOM (finance rustc SIGKILL); the drive used a lane-211-vintage binary with the lane-249 DOM bundle — HEAD-binary rerun owed. §7 blockers stand verbatim: (1) no live proof against the real gateway/PostgreSQL and no live allowed/denied role over HTTP; (2) no rendered-DOM/renderer evidence; (3) Shell and entry remainders (lists-only Shell panel, no shell/sign-in surface, no documents, no downtime port method); (4) list completeness (bare first-page GETs, no server filters or pagination); (5) not-found UX transport-fragile through the public-transport 404 remap.
2. **Maintenance mount fixed in code, live re-drive pending.** Lane 278 diagnosed `maintenance_companies: BTreeMap::new()` starving `maintenance_router` targets (bare 404 at every lane-250 leg); lane 319 populated the local-co entry mirroring `operations_companies` (`3a6a6ab39c`). The re-drive (lane 348) is in flight at assembly with no recorded verdict — harness files staged, `logs/` and `screenshots/` empty — so maintenance live PASS is pending, not claimed (lane 319 residual: live re-drive still owed).
3. **Financial-assets 503 and UI mapping.** Lane 250 stamped oracle `503 ASSETS_FINANCIAL_READ_UNAVAILABLE` with the vintage UI rendering misleading sign-in-expired copy on a live session; lane 278 records the HEAD mapping already correct (401 → `Unauthorized`, stamped 503 → `Unavailable` with exact message, no sign-in copy), now pinned 139/139 (`6caa58fbab`). A live stamped re-read in the lane 348 re-drive is still owed.
4. **Asset-create prerequisites unreachable in the lane-250 fixture.** THB `422 MANUAL_RATE_REQUIRED`; USD `409 CONFLICT` (branch reference unavailable, `nodes:[]`), no partial write. The lane 278 re-drive needs branch-node/THB-rate fixtures; none is claimed here.
5. **Tier-2 acceptance stays at the P08 gate per the two-tier policy.** This pack does not claim tier-2 done. Per §3 `-05`, readiness and approval status are recorded separately and release authorization is never inferred from submission.
6. **Candidate-binary rerun owed.** The §3 `-05` rerun of the `-04` round-trip suite on the release candidate binary against a restored backup (with before/after row-count and key-sum comparison) has not been run for this family; lanes 250/348 vintage and reused bundles do not discharge it.

### Recommendation: go / no-go for release review

**GO to release review. NO-GO for release of the Assets product, for retirement of any §4 TypeScript consumer, and for any certification claim.**

Grounds, strictly from the records above: `-02` is review-state with the lane 295 fail-closed gate committed and §7 transport-level coverage (102 passed at `6777bc0fd5`, 139/139 pin at `6caa58fbab`), `-03` carries the §7 Shell-lists-only remainder unupgraded, and `-04` is partial (lane 250 PASS legs on a vintage binary, BLOCKED legs verbatim above) — enough to submit the slice for release review, not enough to release it. The pending lane 348 maintenance re-drive, the owed HEAD/candidate-binary rerun, the create-fixture prerequisites, tier-2 acceptance held at the P08 gate, and the §7 blockers keep Assets itself out of release and keep every §4 consumer and legacy route retained. Reviewer next action: record the lane 348 verdict on a HEAD-built server with populated targets, seed branch-node/THB-rate fixtures for the create leg, rerun the pending executions on the candidate binary against a restored backup per §3 `-05`, and confirm residuals 1–6 before any readiness status changes.

## Lane 348 re-drive receipt (r2/r3, 2026-12-19, recorded by lead)

Residual 2 above is now witnessed live. Binary: lane348 build2 (`05-server-build2.log`, `Finished dev profile in 12m 03s`, `SRV_EXIT=0`), sha256 `9d2bb35fc1eff980b9a011ad79f75e8947d60e46a8f964ab926ba9cd1b976abb`, 2763750768 B, mtime 2026-12-19T06:05:14Z; usage markers `local-api`/`first-admin`/`production-api` present. Provenance caveat recorded honestly: the build spanned HEAD `4d9d5a36e9` → `3adf0f2fad` with reserved composition WIP dirty (`pair_pms_owner.rs` inside the build window; inclusion likely but unprovable from mtimes) — this is an as-built receipt, not a frozen-candidate receipt, so the §3 `-05` candidate-binary rerun stays owed. Harness: reused lane348r2 (pg+scanner healthy; server/jobs started on build2, first-admin exit 0, lane-DB seeds incl. branch/dept nodes; routing fixed harness-side via exec-relay fwd 52726). Tests: container `cargo test -p erpx-assets-product-ui` 139 passed, 0 failed; no `products/assets/ui/**` defect observed, no code change.

Per-leg verdicts (lane348r2 REPORT): health degraded 503 stable — schema 482, writesAllowed true, scanner ready; jobs.ready false (frozen heartbeat, `AI_CONFIG_UNAVAILABLE`/`EXECUTIVE_GENERATION_ACCOUNT_HOST_REQUIRED` worker failures), billing/preview not ready in synthetic env; API served throughout. Sign-in → select → Shell Assets PASS. Maintenance reads PASS (stamped 200s; post-create `assets[]` contains the created pump; nodes contain branch/dept — lane319 populated targets witnessed behaviorally). Financial reads PASS as designed-unavailable (stamped list+bogus 503 `ASSETS_FINANCIAL_READ_UNAVAILABLE`; browser renders exact copy). Stamped vs unstamped: stamped 200; cookie-only unstamped assets 200 (server-derived context); unstamped financial 401. Bogus ids PASS (404 `ASSET_NOT_FOUND`/`MAINTENANCE_WORK_NOT_FOUND`/`MAINTENANCE_PLAN_NOT_FOUND`, browser not-found panels render). Create: USD PASS (asset visible in list/maintenance/browser); THB BLOCKED-fixture (422 `MANUAL_RATE_REQUIRED`; missing confirmed THB→USD `company_fx_rates` row — a Finance confirmation act, never fabricated in-lane). Denied fresh-profile PASS (API 401 `UNAUTHENTICATED`, browser sign-in gate, no data). Teardown: `erpx348r2lane` compose down -v exit 0, no r2 containers/volumes remain; pre-existing original `erpx348lane` harness left running untouched.

Residuals after this receipt: (2) closed live on build2 (candidate rerun still owed per caveat); (3) stamped financial witness now live PASS; (4) THB fixture still missing by design; (1) HEAD-binary rerun discharged on build2, frozen-candidate rerun (6) still owed; degraded-health jobs/billing readiness in synthetic env is a platform observation for the lead, not an Assets defect on this evidence. Tier-2 acceptance stays at the P08 gate; `-04` remains review pending the candidate rerun. Evidence: `.scratch/dev/ember-native/lane348r2/REPORT.md`.

#### Gateway data-leg gap (lane 519 drive, lane 520 tracing, 2026-12-21)

On the lane 517 rebuilt bundles, the Shell Assets surface renders without trap or pageerror but its data legs fail through the gateway: Register/Custody cards `! http 405`, Maintenance work `! http 404` (network `GET /assets 405` ×2, `GET /maintenance 404`), while PDA-direct legs return `200` (lane 514). Lane 520 traces each port GET to its owner path and registers or repairs the gateway entries (STOP before restart). Evidence: `.scratch/dev/ember-native/lane519/REPORT.md`.

#### Gateway gap closed; Maintenance mounted (lanes 520–521, 2026-12-21)

Lane 520 named the `405` root cause (gateway direct-resource method gate, assets branch POST-only, running before the native-read branch) and landed a confined dispatch skip plus registrations (`826c69eac0`); lead restart + `probe520` prove GW `GET /assets` `200` len 15541 identical to PDA. Lane 521 traced the Maintenance `404` to the PDA dev config lacking `maintenanceCompanies` (serde-default empty; mount gate never merges); lead populated `h001`/`acme-co` and restarted PDA (pid `71396`), after which list/plans/downtime return `200` and bogus detail typed `404` on both PDA and gateway, and POST bogus returns typed `422` on both legs. Lane 522 re-evaluates POST registration under the bogus-typed rule; a red `malformed finance asset row` sub-panel residual is under trace in lane 523. Evidence: `.scratch/dev/ember-native/lane520/REPORT.md`, `.scratch/dev/ember-native/lane521/REPORT.md`.

#### Re-drive PASS on lane 524 bundles (lane 532, 2026-12-21)

Lane 532 re-drove Assets on the lane 524 bundles (incl. lane 523 parser fix): Register/Custody/Maintenance cards all data-`200`, the red `malformed finance asset row` panel is gone, and the journal-less candidate `FA-ACME-CO-001` lists on the Financial-assets screen (Register-form select correctly offers only `Link after registration` by design). Evidence: `.scratch/dev/ember-native/lane532/REPORT.md`.

#### Denied-matrix interim proof (fixture fixes; all three modes pass, no card closure)

Interim evidence only; this records the named denied-matrix result and closes no card. Tested tree `21c47578ac1542f63746f217a01eb041b4dfa609` (review base `9d0a396775091c490739f2bf5c353bf092a1f50d`); HEAD advanced externally to `1805afaf2273c2e3ba84dd3b56118e42b938cfdf` during the session. Changed path is only the granted fixture file, still uncommitted WIP (+1657/−0): `tests/integration/assets/rust-assets-live-round-trip-postgres.test.rs:2488`.

Fixture-setup fixes (no denial or audit weakening):

- Purchase window in `deny_seed_purchase` now derives from the scenario clock (`starts = now−1000`, `ends = now+315576000000`) instead of hard-coded `1800000000000/3600000000000` in the insert, update, and active-check paths.
- Preventive plan and its `to_jsonb(p)` event now insert in one transaction with `next_due_at = now+2592000000`, matching the deferred evidence trigger and production's same-transaction event bind. This pre-fix failure is inferred from the migration trigger, not observed, since the fix landed before the first run.
- Preventive history-right bind corrected to `deny-grant-{run}-assets-preventive` to match the seeded grant event id.

Checks (reported runs, not re-run for this record): exact single named test with `RUSTC_WRAPPER=`, loopback escalated, admin URL privately extracted and host-verified to the leased `127.0.0.1:49152` harness each run; 13 filtered out each time, so the named test really executed.

- Enforced: attempt 1 failed at the retained-history leg (sanitized: FK 23503 on `company_package_history_rights`, preventive `source_event_id` not present); after the bind fix, passed 1/1 in 60.43s (`ASSETS_DENIED_MATRIX_ENFORCED_OBSERVED`, `ASSETS_DENIED_MATRIX_RETAINED_HISTORY_OBSERVED`).
- Shadow: passed 1/1 in 38.92s.
- Disabled: passed 1/1 in 35.84s.

Remaining CI coverage and risks: the `starts_at == now` inclusive-boundary case is no longer exercised (window starts 1s before scenario now); default CI still never exercises Enforced (unchanged, outside this grant); the other 13 tests in the binary were not run under these matrix runs. Next action: lead review/integration of the uncommitted fixture WIP, with Enforced-in-CI and the inclusive-boundary case tracked as separate remaining coverage. No card closure is claimed.

#### `-04` paired-fixture render and composition exact-matrix evidence (2026-12-26)

Landed: `b10de54217` `[skip ci] bind Assets rendered denials to verified live response fixtures` (HEAD at this record): `products/assets/ui/tests/screen_tests.rs`, `tests/integration/assets/fixtures/live-denied.json`, `tests/integration/assets/rust-assets-live-round-trip-postgres.test.rs` (+598/−39). The integration owner now emits the denied fixtures (`deny_fixtures`/`deny_expect` over `live-denied.json`) and the UI `record_rendered` tests consume the same paired bodies through in-process fakes (`Rec`/`http_port`), so rendered denial copy is bound to verified live responses rather than hand-written strings.

UI leg (reported run, not re-run for this record): `record_rendered` 22/22 at base `6b3294b42e` plus the WIP that landed as `b10de54217`, including `live_purchase_required_enforced_create_posts_once_and_maps_forbidden` (enforced create posts once and renders the mapped forbidden denial from the paired `purchase_required_enforced_create` fixture, 403 `PACKAGE_INACTIVE`). This leg is paired verified response fixtures rendered in-process (virtual DOM); it is not a live signed-in browser drive and claims no live session, gateway or Shell traversal.

Composition leg (reported run, not re-run for this record): the exact denied matrix passed 1/1 in each mode — enforced, shadow and disabled — with retained-history observed, at base `dc4db96806..c5adea6349` plus composition WIP (unlanded at this record: `platform/composition/src/main.rs`, `private_development_api.rs`, `product_service.rs` still dirty). Markers in the landed integration test: `ASSETS_DENIED_MATRIX_ENFORCED_OBSERVED`, `ASSETS_DENIED_MATRIX_SHADOW_OBSERVED`, `ASSETS_DENIED_MATRIX_RETAINED_HISTORY_OBSERVED`.

Residuals retained (no Done): `-04` stays in review without card closure. The candidate restore/key-sum rerun is still owed at the late P08 gate (release-candidate binary against a restored backup with before/after row-count and key-sum comparison; residual 6 above). THB is still fixture-blocked (`422 MANUAL_RATE_REQUIRED`; the confirmed THB→USD `company_fx_rates` row remains a Finance confirmation act). The inclusive `starts_at == now` boundary case is still not exercised. Default CI still never exercises Enforced. Live signed-in browser/session legs are still owed as live proof; the fixture-paired renders above do not discharge them. Shell remainders stand (§7/residual 1(3): lists-only `AssetsPanel`, no record/plan/financial screens or `@record` drawer in Shell, tile locator blocked in lane 250), together with the other §7 blockers (list completeness, transport-fragile not-found UX, entry/document/downtime remainders). Earlier lane evidence above is preserved unchanged; this block supersedes none of it.

#### Latest active attestation (2026-12-26): full default-environment `assets_live_round_trip_postgres` 14/14

This is the latest active attestation for this family and supersedes only the stale statements annotated below, only to the extent stated there. Earlier lane evidence above is preserved unchanged. This block closes no card, grants no readiness or release status, and claims no `-04` Done verdict; `-04` stays in review. Reported result recorded for this update, not re-run here (docs-only update; no build or test invoked for this record).

- Run: full `assets_live_round_trip_postgres` binary in the default environment (not a single filtered test, and not an Enforced, Shadow or Disabled exact-matrix leg).
- Result: 14/14 passed in 180.55 seconds.
- Breakdown: 10 `assets_live_*` tests and 4 `review::account::database` tests. The 4 account-review tests are part of the binary total only and are not ASSETS journey evidence; the run must not be quoted as 14 ASSETS tests.
- Run started at `b10de54217119cbecb186bc4b4470a8015935352` (short `b10de54217`, the landed commit recorded in the block above).

Stale-reference annotations (historical lines kept verbatim; read them only as annotated here):

- §7 journey-to-evidence rows stating "No live round-trip (see below)" for register/place/condition/link-finance/retire and for work lifecycle/issue-part, "live DST/occurrence proof owed" for preventive plans, and "No live replay/stale-version witness" for command safety: stale as absolute no-live-proof statements after this attestation, which attests the Rust integration binary against PostgreSQL in the default environment. Not discharged by this run: any Dioxus screen-to-gateway-to-PostgreSQL browser witness, rendered-DOM/renderer proof, or Shell traversal.
- §7 data round-trip statement ("no screen → owner port → PostgreSQL → independent re-read witness for any mutation", "The §3 `-04` round trip remains entirely open live") and blocker 1 ("no mutation has a screen → owner port → PostgreSQL → independent re-read witness"): stale in their no-live-witness wording to the extent of the seed-level PostgreSQL witness above; the screen-to-gateway half of that chain remains unproven by this run.
- §7 allowed/denied statement that no live role or purchase-capability denial has been exercised against the real gateway: still standing for gateway/screen legs. The denied-matrix and paired-fixture blocks above attest owner-level denied behaviour and rendered denial copy from paired fixtures; this default-environment run adds no Enforced, gateway-session, or browser denied leg.
- Release-review residuals 1–3 (lane 250 vintage-binary partial, maintenance re-drive pending, stamped financial re-read still owed): already overtaken by the lane 348 r2/r3 receipt and the lane 520–532 gateway blocks below them in the file; do not quote residuals 1–3 without those later blocks.
- Denied-matrix interim block ("the other 13 tests in the binary were not run under these matrix runs"): stale for the default environment after this full-binary attestation; still true that those single-test matrix runs exercised only the named denied test per mode, and default CI still never exercises Enforced.
- `-04` paired-fixture block residuals: retained except as annotated above. The candidate restore/key-sum rerun is still owed at the late P08 gate (this run started at `b10de54217119cbecb186bc4b4470a8015935352` on the development tree, not on a release-candidate binary against a restored backup with before/after row-count and key-sum comparison). THB remains fixture-blocked (`422 MANUAL_RATE_REQUIRED`; confirmed THB→USD `company_fx_rates` row remains a Finance confirmation act). The inclusive `starts_at == now` boundary case is still not exercised. Live signed-in browser/session legs are still owed. Shell remainders, list completeness, transport-fragile not-found UX, and entry/document/downtime remainders stand as recorded in §7 and the blocks above.

#### `-04` current rendered-denial and leased-PostgreSQL rerun proof (2026-12-27)

This block appends the current `P05-ASSETS-04` proof for legs R1–R4 (R1 rendered denial, R2 THB harness leg, R3 full leased-PostgreSQL binary, R4 three-mode denied matrix). It makes no card status change and grants no readiness or release status. Earlier lane evidence above is preserved unchanged; this block supersedes only the stale run-state wording it explicitly annotates below.

Tested tree and binaries:

- Candidate prep builds started at `5524de110263c7fad9f9b3f1a74321554442f62c` with 16 dirty paths (composition, `scripts/testing/` and non-Assets integration/test-support WIP; the PostgreSQL binary therefore includes composition-library WIP and is not a clean-HEAD build). Both offline `--no-run` builds exited 0 (screen binary 33.44s; PostgreSQL binary 6m30s; warnings only).
- HEAD at the runs was `c2917da68ad20e51ae17e2a10e3770abdadba20a`. The advance from the build-start HEAD touches only `docs/status/foundation/delivery/build-01-verification.md`, and the Assets-specific paths were clean at HEAD before and after the rendered run.
- At the PostgreSQL run start the tree already had 17 dirty paths and 18 at proof time: one composition file was modified after the PostgreSQL binary was built and is not in that binary, and one test-script path appeared externally during the runs. No source file was edited by these runs. The PostgreSQL results therefore prove the prep binary tree above, not a fresh compile at `c2917da68a` and not the current dirty tree.
- Binary SHA-256 verified before and after the runs and recomputed for this record (all match): `screen_tests-762d06c5cf89a6fd` = `6ff6652fdefd1d7f9075ef72c79eda06d2755ca89c34d238971cb825ee32d2ae` (37,982,224 bytes); `assets_live_round_trip_postgres-5a1bfd8d4a798507` = `5d6b0d8de38eaaa1dc8d0aace8a920743864b82db83ec924a3817d07f8794599` (54,976,496 bytes). Any source change invalidates these hashes.

Real executed results:

- R1 rendered denial (no database): the `record_rendered` filter on the verified screen binary passed 22/22 (`0 failed; 0 ignored; 163 filtered out; finished in 0.05s`). The paired live-fixture denial checks render unavailable without data or detail for no-`records.read` (assets, plan, work) and purchase-required-enforced (assets, plan, work, plus the enforced create posting once and mapping forbidden), and for without-maintenance only on plan and work — there is no assets-screen no-maintenance denial claim. They also render mismatch without detail for substituted record/plan/work IDs, render a permission error without rows for a forbidden financial list, and pass the happy-path identity/section renders. This is in-process rendering of paired verified responses; it is not a signed-in browser, gateway, or Shell drive.
- R3 full binary (leased loopback PostgreSQL, disposable per-test databases, default environment with package-enforcement variables unset), 2026-12-26 18:22:15–18:25:35 UTC: `14 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 200.03s`. Breakdown is 10 `assets_live_*` tests plus 4 `review::account::database` tests; it must not be quoted as 14 ASSETS tests. In default mode the denied-matrix test inside this run printed `ASSETS_DENIED_MATRIX_PURCHASE_ENFORCEMENT_DISABLED` and `ASSETS_DENIED_MATRIX_RETAINED_HISTORY_OBSERVED`.
- R2 THB leg, executed inside R3 only: `assets_live_register_place_round_trip_and_denied_role` passed its THB leg against the harness-seeded `company_fx_rates` row confirmed by `fixture-a`. This is seeded harness proof only; it does not prove a live Finance-confirmed THB-to-USD row or a live gateway/browser THB create. The earlier "THB fixture-blocked (`422 MANUAL_RATE_REQUIRED`)" wording is therefore narrowed to: the harness fixture leg has now passed inside R3 against leased PostgreSQL, while the live Finance confirmation act remains separate and unproven by this block.
- R4 denied matrix (owner-level leased PostgreSQL; one named test per mode, `13 filtered out` each; enforced and shadow legs with `ERPX_ENVIRONMENT=local`):
  - Enforced: `1 passed; 0 failed; finished in 29.35s`; `ASSETS_DENIED_MATRIX_ENFORCED_OBSERVED`, `ASSETS_DENIED_MATRIX_RETAINED_HISTORY_OBSERVED` (2026-12-26 18:25:50–18:26:19 UTC).
  - Shadow: `1 passed; 0 failed; finished in 26.56s`; `ASSETS_DENIED_MATRIX_SHADOW_OBSERVED`, `ASSETS_DENIED_MATRIX_RETAINED_HISTORY_OBSERVED` (18:26:28–18:26:55 UTC).
  - Disabled: `1 passed; 0 failed; finished in 21.33s`; `ASSETS_DENIED_MATRIX_PURCHASE_ENFORCEMENT_DISABLED`, `ASSETS_DENIED_MATRIX_RETAINED_HISTORY_OBSERVED` (18:27:02–18:27:23 UTC).
  The named test drives one combined actor (the `finance-fixture-a` assignment under successive grant revisions) through no-`records.read`, then Assets-without-maintenance (assets still readable; maintenance plan/work denied), then full-permissions purchase-required under each mode — not three separate actors. Sanitized failures: none; no failed, panicked, or ignored tests in any of these runs.

Log hash verification (recomputed for this record; all match the run record, including line/byte counts):

- R3 full binary: `25f373b2f40e7b0271b53747d84609a870c78d62ccf68d94b5bc48f730baa529` (21 lines, 1,318 bytes).
- R4 enforced: `c943a58db0199c9c85adede7c101c60493609c16b1650ba1a87968c3f7d2c50b` (8 lines, 303 bytes).
- R4 shadow: `2c2d5e4d33d0e3d31d6062b0a2fad34a83d30a600187eb4058d4b201b0451d0a` (8 lines, 301 bytes).
- R4 disabled: `bfef912755a2ebdf25cecf8ffe4ed76d2c18eaf577d12c1b39a21e0070ee09a7` (8 lines, 315 bytes).

Caveats retained: local PostgreSQL client tools were Homebrew 18.7, not the pinned 18.6 (CI must pin). The inclusive `starts_at == now` boundary case was not run here. Signed-in browser/session, gateway, and Shell legs were not run here and are not claimed. The candidate restore/key-sum rerun remains owed at the late P08 gate. Default CI coverage of Enforced is unchanged by this record. Shell lists-only/`@record`, list completeness, transport-fragile not-found UX, and entry/document/downtime remainders stand as recorded in §7 and the blocks above. Any board-body refresh is a separate serialized step and is not made by this record. Next action: lead decides the boundary, browser/gateway/Shell, and board-refresh lanes.

Rollback: this record is docs-only and changes no code, schema, service, or live data; the executed runs used prebuilt binaries and disposable harness databases on loopback. To roll back this proof record, remove this appended block (revert this file change); no runtime rollback is required. If the underlying source changes instead, the binary hashes above are invalidated and the affected legs must be rebuilt and rerun before any result is quoted again.
