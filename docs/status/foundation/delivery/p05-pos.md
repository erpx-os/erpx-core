# P05-POS scope definition

`P05-POS-01` (Define scope) for the POS (point-of-sale) family. The [queue](../queue.json) tracks `P05-POS-01` through `P05-POS-05` as `planned`. This document is discovery only: it defines no Dioxus code and retires no legacy route. [GOAL.md](../../../../GOAL.md) P05 requires, for each family in order, scope through standalone use, Shell integration, correctness and release review, with real user journeys traced to legacy intent, allowed and denied roles tested, and data round trips verified. A scaffold or screenshot alone cannot close a product.

Sources read for this scope: [GOAL.md](../../../../GOAL.md) delivery-sequence table (P04 and P05 rows); the Foundation section of [docs/production-plan.md](../../../production-plan.md) (`## Foundation`, lines 3-7); legacy intent map [pos.csv](../intents/pos.csv) (153 data rows, header plus 153 cases); [p03.md](p03.md) for document style; [POS_ROUTE_CENSUS.md](../../../../modules/pos/server/docs/POS_ROUTE_CENSUS.md); `modules/pos/server/src/domain/commands.rs` and `pos-permissions.ts`; `apps/pos/src/app/**`; `modules/pos/ui/src/**`; `platform/workplace/src/routes/front/**` and `_presenters/pos/**`; `contracts/modules/backend-modules.json`; `tests/catalogue/suite-manifest.json` (76 suites with `owner: pos`).

Gap recorded up front: the brief named `contracts/next/` for this family. That path does not exist in this checkout (`ls contracts/next` fails; `contracts/` holds only `modules/` and `plugins/`). Foundation contracts live in [docs/status/foundation/contracts/](../contracts/) (`app.md`, `access.md`, `data.md`, `transactions.md`, `ui.md`, `extensions.md`, `operations.md`, `testing.md`). No POS-specific contract file exists there; POS behaviour below is traced to the intent map, the route census, and the owning code, not to a `contracts/next/` document.

## 1. Family-to-owner mapping

| Surface | Owning path | Role |
| --- | --- | --- |
| Server business owner (Rust) | `modules/pos/server/` (crate `erpx-pos-server`, `modules/pos/server/Cargo.toml`) | Domain, application and adapters under `modules/pos/server/src/{domain,application,adapters,public}/`. Registered in `contracts/modules/backend-modules.json` as `erpx-server-pos`, providing `erpx-server-pos::public` from `modules/pos/server/src/public/mod.rs`. |
| Server business owner (retained TypeScript) | `modules/pos/server/src/**/*.ts` (e.g. `pos.ts`, `pos-core.ts`, `pos-daily.ts`, `startup.ts`, `pos-stripe.ts` in domain/application/adapters/public) | Still shipped and exported via `modules/pos/server/package.json` (`@erpx/pos-server`). The Rust and TS trees coexist; neither is deleted. |
| UI owner | `modules/pos/ui/` (`@erpx/pos-ui`, `modules/pos/ui/package.json`) | Components in `modules/pos/ui/src/components/` (front console, back-office console, sale, kitchen, shifts, history, settings, startup, closing, receipt screens), libs in `modules/pos/ui/src/lib/`, native adapters in `modules/pos/ui/src/adapters/server/native-pos-{cash,workspace}.ts`, holding routes in `modules/pos/ui/src/routes/holdings/[holdingSlug]/pos/**`. |
| Next app entry | `apps/pos/` (`@erpx/app-pos`) | `apps/pos/src/app/**`: 114 `page.tsx` files under `front/` (scoped front tree) and 19 under `holdings/` (holding administration tree), plus `launch/route.ts`, `product-entry/page.tsx`, `choose-work-role/page.tsx`, `account/continue/route.ts`, `front-access/**` sign-in/recovery pages, scoped branding routes and `proxy.ts`. Sampled pages are app-owned re-exports, e.g. `apps/pos/src/app/launch/route.ts` re-exports `@erpx/platform-workplace/routes/launch/route`; `holdings/[holdingSlug]/pos/page.tsx` re-exports `@erpx/pos-ui/routes/holdings/[holdingSlug]/pos/page`; front `sale/page.tsx` re-exports `@erpx/platform-workplace/routes/front/[holdingSlug]/[companySlug]/[app]/sale/page`. |
| Front (daily counter) assembly | `platform/workplace/src/routes/front/[holdingSlug]/[companySlug]/[app]/` | Shared front entry and screens (`_screens/pos-sale.tsx`, `pos-kitchen.tsx`, `pos-shifts.tsx`, `pos-history.tsx`, `pos-notifications.tsx`, `standard-pos-entry.tsx`) consumed by the `apps/pos` front tree. `standard-pos-entry.tsx` accepts both `pos` and `pms` app kinds, so the front shell is shared POS/PMS hospitality, not POS-only. |
| Holding administration presenters | `platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/pos/` (`screen.tsx`, `standard-entry.tsx`) | Holding-scoped POS presenter used beside the `modules/pos/ui` holding routes. |
| Composition mount | `platform/composition/` (`pos.rs`, `pos_day_close_http.rs`, `pos_images.rs`, `pos_stripe.rs`, `pos_stripe_oauth.rs`; dependency `erpx-pos-server` in `platform/composition/Cargo.toml`) | Binds POS HTTP routers, authorizer (`module: pos`, `destination: pos`) and permissions such as `pos.configure`. Lead-owned; workers must not edit it. |
| Product assembly | none found | There is no `products/pos/` directory (`products/` holds account, admin, apps, booking, forms, learn, legal-portal, people, portal, recruit, service, supply). Gap: P05 product assembly for POS has no existing product-ui home; -02 must name where the Dioxus product assembly lives instead of assuming one. |
| UI module registry | `contracts/modules/ui-modules.json` | Lists only `erpx-example`. No POS UI module is registered. Gap: a Dioxus POS UI crate/registration does not exist yet and is -02 work, not a migration of an existing registration. |
| Tests | `tests/unit/pos/` (66 `.ts`/`.rs` files), `tests/integration/pos/` (13 files), `modules/pos/server/tests/` (`exact_pos_http.rs`, `exception_commands.rs`, `missing_routes_http.rs`, `room_charge_commands.rs`, `settlement_map_match.rs`, `settlement_refresh.rs`, `startup_commands_http.rs`, `workspace_modes.rs`) | 76 catalogue suites carry `owner: pos` in `tests/catalogue/suite-manifest.json`. Crate test targets are declared in `modules/pos/server/Cargo.toml`. |

Cross-owner dependencies named in the census and code, not POS-owned: Finance (posting prerequisites, posting setup, accounting approval), Commerce (masters, posting setup), Inventory (initial physical stock), Files (image upload/read, attachment sets), PMS (room charges, hotel setup/day controls), Stripe (provider tenders, OAuth, webhooks).

## 2. User-journey inventory

Every journey below traces to a row group in [pos.csv](../intents/pos.csv) (permission / allow / deny / failure columns) and to a current Next implementation path read in this checkout. The intent map has 153 cases; most are the same journey repeated at holding, company, branch, and department scope. Scope variants are grouped under one journey; the distinct intent sentence is quoted without its scope tail.

Permissions cited are from `modules/pos/server/src/domain/pos-permissions.ts` (`pos.read`, `pos.sell`, `pos.kitchen`, `pos.approve`, `pos.configure`, `pos.accounting.prepare`, `pos.accounting.approve`, `pos.payments.configure`, `pos.reports`, plus cross-owner `finance.read/write/approve`, `pms.approve`) and the `require_*` guards in `modules/pos/server/src/domain/commands.rs` (`require_read/sell/kitchen/approve/configure`, `require_accounting_prepare/approve`, `require_provider_configure`, `require_finance_write/approve`, `require_pms_approve`). Denied pattern in every POS intent row: signed-out, unauthorised, or other-holding/company/branch/department actor is denied and sees none of the target data; load failure shows an error without partial data and changes no POS sale, receipt, shift, approval or stock record.

1. **Front sign-in and account recovery (anonymous).** Intent: "Anonymous front sign-in GET loads the POS front sign-in form for this front host" (`T-1c1a592c9938`); "Anonymous forgot-password GET loads the POS front password-reset request form" (`T-31c56065542c`); also reset-password, verify-email and sign-in page rows. Next: `apps/pos/src/app/front-access/{page.tsx,login/page.tsx,forgot-password/page.tsx,reset-password/page.tsx,verify-email/page.tsx,layout.tsx}`.
2. **Launch, work-role choice, company picker, account continue.** Intents: "POS GET and POST launch handler routes the browser to the authorised POS front or workspace or to work-role recovery when access changed" (`T-25c14882354e`); "Work-role choice GET loads the available POS work roles for the selected company and return path"; "Front company picker GET sends a signed-in front user to their remembered or only company or lists their available front companies"; "Account continue GET applies the selected authorised workspace role and returns the signed-in user to the requested POS POS target". Next: `apps/pos/src/app/launch/route.ts`, `apps/pos/src/app/choose-work-role/page.tsx`, `apps/pos/src/app/product-entry/page.tsx`, `apps/pos/src/app/account/continue/route.ts`, `apps/pos/src/app/page.tsx`.
3. **POS front home (daily work entry).** Intent: "POS front home GET loads the workspace home scoped to the target holding for daily point-of-sale work" (5 scope variants). Next: `apps/pos/src/app/front/[holdingSlug]/[companySlug]/[app]/page.tsx` and its branch/department/holding variants, implemented by `platform/workplace/.../_screens/standard-pos-entry.tsx` with `StandardFrontPosConsole` from `modules/pos/ui/src/components/standard-pos-front-console.tsx`.
4. **Selling at the counter.** Intent: "Point-of-sale selling list GET loads the point-of-sale selling scoped to the target department in the target branch, company and holding without changing POS business state by viewing alone" (5 scope variants). Write side is in `PosOperation` (`sale.create/add/update_line/customer/move_table/remove/discount/merge/split/guests/hold/resume/complete/cancel`, `sale.approve_discount`) in `modules/pos/server/src/domain/commands.rs`, with screens `modules/pos/ui/src/components/standard-pos-sale-workspace.tsx`, `pos-front-sale-screen.tsx`, `pos-backoffice-sale-screen.tsx`. Next routes: `apps/pos/src/app/front/**/[app]/sale/page.tsx` (holding, company, branch, department variants).
5. **Cashier operations.** Intents: "Cashier operations list GET loads the cashier operations scoped to the target company in the target holding…" (5 list variants, 4 record-section variants). Next: `apps/pos/src/app/front/**/[app]/cashier/page.tsx`; native cash transport `modules/pos/ui/src/adapters/server/native-pos-cash.ts`, `cash_movement_http` (`pos/cash/create`) per census.
6. **Kitchen queue.** Intent: "Kitchen queue list GET loads the kitchen queue scoped to the target company in the target holding…" (5 variants). Commands `kitchen.send/start/ready/deliver/cancel`. Next: `apps/pos/src/app/front/**/[app]/kitchen/page.tsx`; screens `modules/pos/ui/src/components/pos-front-kitchen-screen.tsx`, `pos-backoffice-kitchen-screen.tsx`; workplace `_screens/pos-kitchen.tsx`.
7. **Shifts, shift receipt, shift approvals.** Intents: "Shifts list GET loads the shifts scoped to the target holding…" (5 variants); "Shift receipt record requested-section GET…" (4 variants); "Approvals list GET loads the approvals scoped to the target holding…" (2 rows). Commands `shift.open/close/review`, `cash.approve`. Next: `apps/pos/src/app/front/**/[app]/shifts/page.tsx`, `apps/pos/src/app/holdings/[holdingSlug]/pos/approvals/shifts/page.tsx`, `modules/pos/ui/src/components/pos-front-shifts-screen.tsx`, `pos-backoffice-shifts-screen.tsx`, `pos-backoffice-shift-review-screen.tsx`.
8. **Sales history, receipts, reversals.** Intents: "Sales history list GET…" (5 variants); "Sales history receipt record requested-section GET…" (4); "Sale receipt record requested-section GET…" (4); "Receipts list GET loads the receipts scoped to the target holding…" (holding admin); "POS receipt record requested-section GET…" (2). Commands `refund.request/approve/reject`, `sale.cancel`. Next: `apps/pos/src/app/front/**/[app]/history/page.tsx`, `apps/pos/src/app/holdings/[holdingSlug]/pos/receipts/**`; screens `pos-front-history-screen.tsx`, `pos-backoffice-history-screen.tsx`, `pos-backoffice-history-reversals-screen.tsx`, `pos-backoffice-sale-void-screen.tsx`, `pos-receipt.tsx`, `pos-receipt-view.tsx`. Workplace `_screens/pos-history.tsx`.
9. **Hotel front lists served in the POS front tree (boundary with PMS).** Intents: "Front desk list GET…", "Guest accounts list GET…", "Rooms list GET…", "Reservations list GET…", "Housekeeping list GET…", "Today operations list GET…", "Night audit list GET…", "Notifications list GET…" — each at holding/company/branch/department scope, with matching record requested-section rows (e.g. `T-108ba3685d5c` Rooms record). Next: `apps/pos/src/app/front/**/[app]/{front-desk,guest-accounts,rooms,reservations,housekeeping,today,night-audit,notifications}/page.tsx`, which re-export shared `platform-workplace` front routes; the shared entry accepts both `pos` and `pms`. Gap: these intents are owned by `pos` in pos.csv but their screens are the shared hospitality front used by PMS (`modules/pms/`). -02 must fix the ownership split explicitly; this document does not assign them to POS alone.
10. **Holding POS administration home, reports, approvals.** Intents: "POS administration home GET loads the destination index for point-of-sale work in the target holding"; "Reports list GET loads the reports scoped to the target holding…"; "POS report record requested-section GET…" (4 rows); "POS holding layout shell frames all holding POS administration pages for the target holding only" (`T-017b8f56b6df`). Next: `apps/pos/src/app/holdings/[holdingSlug]/pos/{page.tsx,reports/page.tsx,approvals/page.tsx,layout.tsx}` delegating to `modules/pos/ui/src/routes/holdings/[holdingSlug]/pos/**`; screens `pos-backoffice-reports-screen.tsx`, `pos-backoffice-console.tsx`, `pos-management.tsx`.
11. **POS settings (registers, catalogue, operations, schedules, service policy).** Intents: "POS settings GET loads the current POS settings for the target holding without applying any change by viewing alone"; catalogue/register/settings operations in census (`catalog.save`, `register.save`, `settings.save/operations`, `table.create`). Next: `apps/pos/src/app/holdings/[holdingSlug]/pos/settings/page.tsx`; screen `pos-backoffice-settings-screen.tsx`; commands `SettingsSave`, `SettingsOperations`, `SettingsSchedules`, `SettingsServicePolicy`, `CatalogSave`, `RegisterSave`, `TableCreate`.
12. **Startup prerequisites and accounting preparation/approval.** Intents: "POS startup settings GET loads startup prerequisites, POS posting setup and the startup workspace for the target holding" (2 rows). Next: `apps/pos/src/app/holdings/[holdingSlug]/pos/settings/startup/page.tsx`; screen `modules/pos/ui/src/components/pos-startup.tsx` (creates charts, accounts, periods, rates, nine-role posting mapping, warehouses, products — deliberately no automatic stock or approval); commands `settings.bootstrap`, `accounting.prepare`/`accounting.approve` with independent approver. Native subset only: census records `GET pos/startup/facts` as POS-owned facts; full payload and Finance/Commerce masters are cross-owner.
13. **Initial physical stock settings and count.** Intents: "POS initial stock settings GET…" (2 rows); "Initial stock entry record requested-section GET…" (2 rows). Next: `apps/pos/src/app/holdings/[holdingSlug]/pos/settings/initial-stock/**`; screen `pos-initial-physical-stock-count.tsx`. Census blocker: `GET|POST pos/initial-physical-stock/*` is Inventory-owned count workspace/commands, not POS server. POS holds only the settings surface here.
14. **Day close and day report.** No standalone list intent sentence names it (nearest: today operations and night audit rows above); behaviour is in commands `day.prepare`/`day.confirm` (`day_close_http`: `pos/day/{operation}`), native lane-25 day-closes (`modules/pos/ui/src/adapters/native-lane-25/day-closes-client.ts`), and screens `pos-closing.tsx`, `standard-pos-closing.tsx`. Recorded as code-traced, not intent-traced: -04 must add or cite intent evidence before closing it.
15. **Stripe provider payments (connect, checkout, webhook, exceptions, settlement).** Census families: `connection.create/refresh`, `payment.retry/cancel`, `exception.attach_provider/retry`, `settlement.refresh/match/map_external`, holding-scoped `pos/stripe/webhook`, `GET pos/checkout/return`. Next: `modules/pos/server/src/adapters/stripe*.rs`, `stripe_http`, `native_checkout_return`; UI branches still send `exception.*` from `pos-backoffice-console.tsx` and `standard-pos-backoffice-console.tsx`. Blockers in census: Stripe TH realm mount and `GET pos/connect/callback` need composition-supplied realm/client; top-level `POST /api/pos/stripe/webhook` holding resolution happens in composition.
16. **Room charges and room-charge reversals (POS/PMS dual control).** Commands `sale.charge_to_room`, `sale.reverse_room_charge`, `RoomChargeReversal{Request,ApprovePos,RejectPos,ApprovePms,RejectPms}`; native adapter `native_room_charges`; UI `modules/pos/ui/src/lib/room-charge-review-command.ts`, screens in back-office sale/history. Architecture example in [architecture.md](../architecture.md): POS records the command, PMS decides whether a room can accept the charge; without PMS the capability is disabled and normal sales continue. Census lists `sale.charge_to_room`/`sale.reverse_room_charge` among TS-only operations with no `PosOperation` at census time, while current `domain/commands.rs` does parse `SaleChargeToRoom`/`SaleReverseRoomCharge`. Conflict recorded: census and current domain disagree; -02 must re-verify which path actually serves them before scoping.
17. **Catalogue images.** Command `catalog.image`; census blocker: `POST pos/images/upload`, `GET pos/images/{id}` belong to Files attachment owner plus POS image rows (cross-owner, not SQL-only). Screens: `pos-images.ts` adapters. Not closable inside POS alone.
18. **Record drawer and requested-section record views (generic).** Intents: "Holding record drawer GET loads the POS record section matched by the holding record path"; every "<X> record requested-section GET loads that section of one <X> record…" row (cashier operations, front desk, guest accounts, housekeeping, night audit, reservations, rooms, sale receipt, sales history receipt, shift receipt, today operations, POS receipt, POS report, initial stock entry). Next: `apps/pos/src/app/holdings/[holdingSlug]/@record/**` and front `records/[recordKind]/[id]/[recordSection]/page.tsx` trees; `modules/records/ui/src/components/pos-record-{detail,console,summary}.tsx` are retained consumers (section 4).
19. **Scoped branding and install assets.** Intents: "Scoped manifest GET returns the web app manifest for exactly the named holding, company and POS app"; "Scoped icon GET…", "Scoped apple-icon GET…", "Scoped logo GET returns the stored logo image for exactly the named holding and company"; front-access manifest/icon rows. Next: `apps/pos/src/app/front/[holdingSlug]/[companySlug]/[app]/{manifest.webmanifest/route.ts,icon/[size]/route.ts,apple-icon.png/route.ts,logo/route.ts}`, `apps/pos/src/app/{manifest.ts,icon.svg,apple-icon.png}`, `front-access/manifest.webmanifest/route.ts`.

Not in pos.csv (gaps, not invented journeys): there is no intent row for completing a sale end to end as a write journey — intents are GET list/record loads. Write behaviour is traced above from `PosOperation` and screens, and must be proven by round-trip tests in -04 rather than claimed from intents.

## 3. Dioxus scope for -02 through -05

Shared constraints for all four tasks: one Dioxus business UI for standalone and Shell; company, branch and role independent per window; dependencies point inward to the POS owner (`erpx-pos-server::public`); Finance, Inventory/Commerce, Files, PMS and Stripe stay behind their owner ports. Queries must not change business state. The server is already substantially native Rust (section 4); -02 is therefore primarily the Dioxus UI plus verified round trips, not a backend rewrite.

### P05-POS-02 — Standalone use

- Concrete surfaces: front sign-in/recovery (journey 1), launch and work-role/company choice (2), POS front home (3), selling workspace (4), cashier operations (5), kitchen queue (6), shifts and shift receipt (7), sales history and receipts (8), holding administration home/reports/approvals (10), and settings/startup/initial-stock settings surfaces (11-13) read-only where the write owner is another module.
- Journey 9 (rooms, front desk, guest accounts, reservations, housekeeping, today, night audit, notifications) is in standalone scope only for the list/record surfaces the POS front tree actually serves today; the PMS-owned write commands behind them are out of scope until the ownership split in section 2 gap 9 is decided by the lead.
- Data round trips to prove standalone, with no Shell: sign-in → launch → company/role choice → front home for the selected scope only; open shift → create sale → add/update lines → hold/resume → payment create → complete sale → receipt readback by the same IDs; kitchen send → start → ready → deliver; shift close/review; refund request → independent approve/reject → history readback. Each round trip asserts the persisted POS rows (sale, line, payment, receipt, shift, audit) and the absence of cross-scope leakage.
- Allowed/denied role cases: `pos.read` may view, `pos.sell` may sell, `pos.kitchen` may work the kitchen queue, `pos.approve` may approve cash/refunds/discounts, `pos.configure` may change settings/catalogue/registers, `pos.accounting.prepare` and a different `pos.accounting.approve` actor (never the same person) may prepare/approve accounting, `pos.reports` may view reports. Denied: signed-out actors, actors without the `pos` module, other-holding/company/branch/department actors, and department-scoped actors where `require_scope` raises `POS_BRANCH_REQUIRED`. Expired work context raises `WORK_CONTEXT_CHANGED`.
- Standalone without PMS: room-charge posting disabled, normal sales continue (architecture.md POS example). Standalone without Stripe credentials: cash/transfer paths work; provider operations fail closed with recorded errors, never reported as live-provider success.

### P05-POS-03 — Open in ERPX (Shell integration)

- Open POS from the ERPX Shell (Tiles + Inbox start page) into the same Dioxus screens, preserving holding/company/branch/department path context and deep links (`/front/[holdingSlug]/[companySlug]/pos/...`, `/holdings/[holdingSlug]/pos/...` equivalents in the Shell route shape the lead defines).
- Window independence: a second window with a different company/branch/role must not share cart, register selection, or draft startup state with the first; switching context with unsaved work follows the existing retained-draft behaviour in `pos-startup.tsx` and `startup-command.ts` (draft kept, original confirmation retried, no replacement command).
- Shell launch must carry the signed work context the native routers already require (`module: pos`, `destination: pos` authorizer shape in `platform/composition/src/pos.rs`); a Shell window opened cross-holding or after revocation lands on sign-in/work-role recovery, matching intent `T-25c14882354e`, with no POS data rendered.
- Tiles/Inbox integration is limited to launching POS and surfacing POS-owned notifications/approvals that already exist (journey 9 notifications surface); no new Shell-wide POS store.

### P05-POS-04 — Verify correctness

- Round-trip correctness for every journey in section 2: write then read back by command/record ID (sale completion, refund approve/reject, kitchen transitions, shift open/close/review, cash approve, day prepare/confirm, exception attach/retry, settlement refresh/match, room-charge reversal dual approval), including replay/idempotency: re-opening a report or retrying a lost response must never charge twice or create a second sale (architecture.md room-charge example).
- Money and stock invariants: completed-sale totals, tax/discount arithmetic, payment verification (including pending-transfer verification in `pos-pending-transfer.tsx`), and stock effects only via the Inventory port — POS never writes stock or journals itself.
- Denied-role matrix executed, not just documented: for each permission above, the allowed actor succeeds and the same request with the permission removed, the wrong scope, or an expired context fails closed with zero partial writes.
- Failure states per intent rows: load failure or unknown record shows error/not-found with no partial record data; command failure leaves no sale/receipt/shift/approval/stock change.
- Resolve the two recorded conflicts before closure: journey 14 day-close intent evidence, and journey 16 census-vs-domain disagreement on `sale.charge_to_room`/`sale.reverse_room_charge`.
- Existing suites are evidence, not substitutes: the 76 `owner: pos` catalogue suites and crate tests in `modules/pos/server/Cargo.toml` must pass, and -04 adds Dioxus-side round-trip proof for the new UI.

### P05-POS-05 — Release review

- Per-product readiness evidence: journey-by-journey table (journey, intent case IDs, Dioxus surface, round-trip result, allowed/denied result), retained TS consumer list with retirement state (section 4), known blockers (Stripe TH realm/OAuth composition, Files images, Inventory initial-stock writes, PMS room-charge decision path) stated as deferred external verification where applicable, never as passing live results.
- N and N−1 API compatibility for the POS contract between Dioxus UI and `erpx-pos-server` (architecture.md POS example: refund approval always remains on the server).
- Release review decides approval per product; P05-POS-05 records readiness and approval status only. It does not publish, deploy, or delete the Next surfaces — retirement follows the criteria in section 4.

## 4. Retained TypeScript consumers and retirement criteria

Retained today (all must keep working until their retirement criteria pass):

- **Retained TS server inside the owner:** the `.ts` implementation tree in `modules/pos/server/src/{domain,application,adapters,public}/` exported by `modules/pos/server/package.json`. The Rust crate coexists with it; census states Next routes are retained, not deleted, and composition mounts are lead work.
- **Next app and UI:** `apps/pos/` (114 front pages, 19 holdings pages, launch/front-access/branding routes) and `modules/pos/ui/` screens/libs, including the workplace front assembly in `platform/workplace/src/routes/front/**/_screens/pos-*.tsx` and `_presenters/pos/`. Holding pages sampled re-export `modules/pos/ui` routes; front pages re-export platform-workplace routes.
- **TS command path still serving operations:** per census, UI still sends `exception.attach_provider`/`exception.retry` (`modules/pos/ui/src/components/pos-backoffice-console.tsx`, `standard-pos-backoffice-console.tsx`) and the TS `posCommand` path still serves them, so deletion is not proven zero-consumer even though native handlers now exist.
- **Cross-owner consumers of POS:** `modules/records/ui/src/components/pos-record-{detail,console,summary}.tsx` and `modules/records/server` record-details/source-record-policy; `modules/pms/server` hospitality adapters (booking, day controls, rollout, setup, stripe, package obligations); `modules/finance/server` `pos-startup-prerequisites.ts` and `pos-package-obligations.ts`; `modules/commerce/server` `pos-initial-physical-stock-sources.ts`, `pos-posting-setup.ts`; `modules/inventory/server` `pos-package-obligations.ts`; `modules/files/server` attachment policy/hospitality reads; `modules/work-projection/server` product-launcher/front-app; `modules/identity-access/server` product-workspace; `modules/support/server` ticket-source-read-policy; `modules/agent/server` workspace-assistant; `platform/runtime/server` jobs and executive POS evidence/metrics (`pos-evidence.ts`, `metrics.ts`); `platform/workplace` POS presenters and Stripe settings screen; `platform/shared/ui` hospitality room-charge-reversals. Composition also mounts POS executive metrics (`pos-sales`, `net-pos-sales`, `pos-payment-mix` in `platform/composition/src/executive_generation_worker.rs`).

Retirement criteria — retire only after proving replacement:

1. The Dioxus surface for a journey is proven by the -04 round trips (allowed, denied, failure, replay) against the same persisted data the TS path writes.
2. A caller census shows zero remaining consumers of the specific TS export/route being retired (the census `exception.*` note is the model: handler existence alone is not proof).
3. Cross-owner consumers in the list above are repointed to the native/Dioxus replacement or keep a deliberate, recorded bridge; no consumer is silently dropped.
4. N/N−1 contract compatibility (section 3, -05) is verified for independently installed POS versions.
5. The lead records the retirement in the queue/ledger per task; workers do not delete routes as a side effect of -02/-03.

## 5. Entry criteria for -02, blockers and risks

Entry criteria (all required before dispatching P05-POS-02):

1. **P04-READY gate:** reviewed P04-READY evidence exists. GOAL.md P04 requires "Require reviewed P04-READY evidence before dispatching product implementation"; `P04-READY` in `docs/status/foundation/queue.json` is still `planned`, as are `P04-LOGIN`, `P04-SHELL` and `P04-LOCAL`. Until P04-READY is certified (bootstrap administrator, branch/organization login, offline expiry, role Tiles/Inbox, deep links, isolated windows, macOS Local/Server/LAN modes), -02 must not start product implementation. This -01 document is the permitted pre-gate work.
2. This scope (P05-POS-01) is reviewed by the lead and the section 2 gaps (journey 9 ownership split, journey 14 intent evidence, journey 16 census conflict, missing `products/pos/` assembly home, missing POS UI module registration) have recorded decisions.
3. The lead claims disjoint write scopes for -02 (Dioxus UI crate path, POS contract use, composition mounts) with one writer per path; shared composition/catalogue/root manifests stay lead-owned.

Blockers known at scope time:

- P04-READY not yet certified (above) — blocks -02 dispatch, not this document.
- Stripe TH realm mount and `GET pos/connect/callback` need composition-supplied realm/client/handoff (census); top-level Stripe webhook holding resolution is composition work.
- `catalog.image` / `pos/images/*` need the Files attachment owner; `pos/initial-physical-stock/*` writes are Inventory-owned; full `GET /pos/startup` payload and `POST /pos/startup/*` need Finance prerequisites/posting setup and Commerce masters (census). POS owns only the startup facts subset.
- TS-only operations listed in the census (`settlement.refresh|match|map_external`, `customer.create`, `settings.bootstrap`, `sale.charge_to_room`, `sale.reverse_room_charge`, `connection.oauth`; `exception.*` since moved native with TS branches retained) need Stripe/Finance/PMS ports; current `domain/commands.rs` parses more operations than the census credits, so the live serving path per operation must be re-verified in -02.

Risks:

- Ownership blur between POS and PMS in the shared front tree (`standard-pos-entry.tsx` serves both app kinds; hotel journeys sit in pos.csv). Building them as POS-only in -02 would duplicate PMS surfaces.
- Dual Rust/TS server trees: a Dioxus UI wired to the wrong tree (or to TS command branches that still serve `exception.*`) can look complete while writes bypass the native owner.
- Money correctness: discounts, tax, service charge, split/merge bills, refunds and provider settlement interact; partial round-trip proof (section 3 -04) is mandatory.
- Scope leakage: every intent row's deny case is a different holding/company/branch/department. A UI that renders cached data across a context switch fails the core POS invariant even if happy-path sales work.

## 6. Evidence commands

Rerunnable from the repository root; each confirms a claim above without modifying the tree.

```bash
# Queue state for this family and the P04 gate
python3 -c "import json; q=json.load(open('docs/status/foundation/queue.json')); print([ (t['id'],t['status']) for t in q['tasks'] if t['id'].startswith(('P05-POS','P04'))])"

# Intent map size and journey sentences
wc -l docs/status/foundation/intents/pos.csv
cut -d, -f3 docs/status/foundation/intents/pos.csv | sort -u | head -n 40

# Owner, app and assembly inventory
ls modules/pos/server modules/pos/ui apps/pos/src/app
find apps/pos/src/app/front -name page.tsx | wc -l
find apps/pos/src/app/holdings -name page.tsx | wc -l
ls products/   # no pos/ product assembly exists (recorded gap)

# Permissions and command surface
cat modules/pos/server/src/domain/pos-permissions.ts
grep -n "pub enum PosOperation" -A 60 modules/pos/server/src/domain/commands.rs | head -n 70

# Native-vs-TS census blockers and retained consumers
cat modules/pos/server/docs/POS_ROUTE_CENSUS.md
grep -rln "@erpx/pos-server" modules platform apps --include='*.ts' --include='*.tsx' | grep -v "modules/pos/" | grep -v "/.next/" | head -n 40

# Module registration and composition mount
python3 -c "import json; d=json.load(open('contracts/modules/backend-modules.json')); print([m for m in d['modules'] if m.get('id')=='erpx-server-pos'])"
grep -n "erpx-pos-server" platform/composition/Cargo.toml modules/pos/server/Cargo.toml

# Catalogue suites for the owner
python3 - <<'PY'
import json
d=json.load(open('tests/catalogue/suite-manifest.json'))
ids=set()
def f(o):
    if isinstance(o,dict):
        if o.get('owner')=='pos' and o.get('id'): ids.add(o['id'])
        for v in o.values(): f(v)
    elif isinstance(o,list):
        for v in o: f(v)
f(d); print(len(ids))
PY

# Existing POS test targets (declared in modules/pos/server/Cargo.toml)
ls tests/unit/pos tests/integration/pos modules/pos/server/tests
cargo test --locked -p erpx-pos-server --test pos_commands --test pos_missing_routes_http --test pos_exact_http
```

Health note: this scope made no runtime claims. Live behaviour (sign-in, sale completion, Stripe) must be re-proven in -04 through the real interfaces above; the commands here confirm structure, intent coverage and test inventory only.

