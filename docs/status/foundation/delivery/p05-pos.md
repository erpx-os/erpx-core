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

## 7. Release review submission (P05-POS-05)

Refreshed for `P05-POS-05` ("Submit for release review") on branch `codex/erpx-dioxus-foundation`. Documentation-only refresh in this lane: no cargo, Docker or build was run, and no executed count below was produced by this lane; every green count is quoted from an executed lane log and receipt under `.scratch/dev/managed-fleet/{logs,receipts}` (the 2026-12-19 correction counts are source recounts in that lane, not executed evidence). Checkout HEAD is `c96e3dc63fffaa460e351f7f6fc1d869ec0b3ddd` (`handoff: Ember takeover checkpoint waves 1-5 [skip ci]`, 2026-12-19), verified equal to `origin/codex/erpx-dioxus-foundation` by `git ls-remote` in this correction lane; the `2f38ac902b` binding below is retained only as the bound revision of the executed `790eca7884` slice. The latest `products/pos` commit is `10728fbd54135e087343eb67b2a0de660af31e18` (`pos ui: journey WIP (crate suites green; Shell/launcher wiring deferred) [skip ci]`, 2026-12-19); the earlier POS-path commits `5fe336cf3f` (`shell: family screen wiring [skip ci]`, 2026-12-18), `82bd51b342` (`pos server: cross-tenant scoping and idempotency fixes`), `be5739882d` (`pos server: review fixes`) and `e7be35b0eb` (`pos ui tests: align with fail-closed refund review behavior`) are its ancestors, per `git log` over `products/pos`, `modules/pos`, `platform/ui/src/foundation.rs` and `apps/launcher/src/pos.rs`. The earlier §7 state in this document (HEAD `6777bc0fd5`, uncommitted expansion, 73/74 red) is superseded: the `790eca7884` slice is committed (test alignment `e7be35b0eb`) and is superseded at crate level by journey-WIP commit `10728fbd54` (see the correction note below); `git status --short` over the POS code paths (`products/pos`, `apps/launcher/src/pos.rs`, `platform/ui/src/foundation.rs`) was empty at inspection in this correction lane (this delivery file excluded: it carries the uncommitted refresh edits). Submission for review is not certification and not release authorization (see §3 `-05`): anything marked PENDING below must be treated as unproven by the reviewer.

**Correction 2026-12-19 (source recount at committed HEAD `c96e3dc63f`, not executed evidence):** recounting this lane (`git show HEAD:` equals the working tree for these paths) — `products/pos/ui/src/lib.rs` screens export lists 20 names (the 10 below plus DayReportRecord, InitialStockList, InitialStockRecord, PendingTransfers, PosPackageNotice, PosReadiness, PosStartup, ProviderPayments, ReceiptRecord, RoomChargeReviews); `PosPort` (`port.rs:698` to the `HttpPosPort` struct at line 1407) declares 72 `fn` (4 required + 68 defaulted; the `HttpPosPort` impl block likewise counted 72), where the `790eca7884`/`2f38ac902b` slice declared 38 (4 + 34) — the "25 methods" retained in the paragraph below was wrong at both revisions; `#[test]` attribute recounts are `screen_tests.rs` 106 and `rendered_tests.rs` 40 (unchanged counts, parsed test-fn names equal) and lib unit tests 58 (`port.rs` 35 + `screens.rs` 23, versus 14 executed at `790eca7884`). No executed product-ui run at `c96e3dc63f`/`10728fbd54` is cited in this lane (the commit subject's "crate suites green" is not quoted as a verdict here), so every executed HEAD rerun below stays PENDING. Bound `Screen` in `apps/launcher/src/pos.rs` still has 10 variants and Shell `PosScreen` in `platform/ui/src/foundation.rs` still has 8 (re-grepped at `c96e3dc63f`), so 10 crate screens have no standalone entry and 12 have no Shell tile. Journey-table "Absent remainder" verdicts for journeys 12, 13, 15 and 16 describe the `790eca7884` slice; export existence at `c96e3dc63f` does not close them (no wiring or live proof), and the NO-GO below is unchanged.

### Executed-evidence refresh (this lane, 2026-12-18)

Only counts with a log and receipt in `.scratch/dev/managed-fleet/` are quoted as executed. A leg whose last executed run predates the current POS-path HEAD, or for which no log exists, is PENDING with the exact missing lane or command. Container evidence lanes ran with Docker context `colima-erpx-foundation`, key `checkout-arch-rust1.99.1`, `/workspace/erpx`, per their logs; this documentation lane ran no container command.

| Leg | Verdict | Executed evidence (log + receipt) | Missing lane or command |
| --- | --- | --- | --- |
| Screen tests, fake transport (`erpx-pos-product-ui`) | EXECUTED GREEN at `790eca7884`; HEAD rerun PENDING | `VFY-POS-REV-50` (exit 0): `cargo test --locked -p erpx-pos-product-ui --tests` → `screen_tests` 106 passed / 0 failed. Also `IMPL-POS-JOURNEY3-39`: screen 106/0, stated total 146/0 with rendered 40 (lib noted 0 in that lane) | Rerun at HEAD `c96e3dc63f` (crate commit `10728fbd54`; source recount still 106 `#[test]`, executed rerun PENDING): `cargo test --locked -p erpx-pos-product-ui --tests` in the Foundation container (next cargo lane; not run here) |
| Rendered tests (`rendered_tests`) | EXECUTED GREEN at `790eca7884`; HEAD rerun PENDING | `VFY-POS-REV-50`: 40 passed / 0 failed. `FIX-POS-CLICK-35` (exit 0): 40 passed / 0 failed in 0.04s, including the four `sales_create_*` click tests | Same HEAD rerun as the screen leg above |
| Product-ui unit tests (`src/lib.rs`) | EXECUTED GREEN at `790eca7884`; HEAD rerun PENDING | `VFY-POS-REV-50`: 14 passed / 0 failed (this lane's lib binary; supersedes the superseded §7 run below, which reported 0 unit tests); source recount at `c96e3dc63f`: 58 `#[test]` (`src/port.rs` 35 + `src/screens.rs` 23), executed rerun PENDING | Same HEAD rerun as the screen leg above |
| POS server, non-DB (`erpx-pos-server`) | EXECUTED GREEN (partial binaries) | `VFYS-POS-69` (exit 0): `cargo test --locked -p erpx-pos-server --tests` → lib 335/0, `cash_movement` 11/0, `cash_movement_http` 7/0, then fail-fast stop. `FIX-SRV-POS-58`: lib 335 passed / 0 failed and `pos_owner_write_execute_http` 7/0 | Remaining declared test binaries after `cash_movement_postgres` were not run in `VFYS-POS-69` (fail-fast): rerun `cargo test --locked -p erpx-pos-server --tests` to completion in the next server lane |
| Live Postgres round trip | EXECUTED PASS | `RUN8-POS-LIVE-69` (exit 0): fresh binary `pos_live_round_trip_postgres-76c1d0e57e445539` (mtime after lane start, built after the cross-tenant fix), run with `ERPX_TEST_ADMIN_URL=postgresql://erpx_test_admin@127.0.0.1:5432/postgres` → `test result: ok. 1 passed; 0 failed` in 12.83s; sole test `pos_live_sale_round_trip_and_denied_role ... ok`. The earlier `RUN4-POS-LIVE-47` stale-binary FAILED line is explicitly not a current-tree verdict and is superseded by `RUN8-POS-LIVE-69` | Broader live denied/allowed matrix beyond this one test: PENDING (see journey legs below) |
| Cash-movement Postgres (`cash_movement_postgres`, 7 tests) | PENDING (DB-gated, no verdict) | `VFYS-POS-69`: 0 passed / 7 failed, every panic `ERPX_TEST_ADMIN_URL required for isolated native Postgres tests: NotPresent` — recorded there as DB-gated, not defects | Run with the admin URL set, e.g. build then execute the binary with `ERPX_TEST_ADMIN_URL=postgresql://erpx_test_admin@127.0.0.1:5432/postgres` (pattern proven by `RUN8-POS-LIVE-69`), in a dedicated live lane |
| Shell parity (`platform/ui/src/foundation.rs`) | CODE-INSPECTED; executed Shell tests PENDING; wiring PARTIAL | Inspected in this lane: `pos_active` gate (line 441), `live_pos_port`/`pos_context` stamp (lines 4264/4300), `PosPanel` mounted when `pos_on` (lines 13920/14308) with 8 tiles — Home, Sales, Ticket, Shifts, Sale record, Shift record, Kitchen, History (`PosScreen`, line 4318). No managed-fleet log cites an executed Shell POS unit test | Executed: `cargo test --locked -p erpx-ui pos_` in the Foundation container (next cargo lane; not run here). Wiring gap: `DayCloseList` and `SettingsList` exist in the crate and standalone launcher but have no Shell tile/view in `PosPanel`; at `c96e3dc63f` (`PosScreen` re-grepped: still 8 variants) the gap covers 12 of the crate's 20 exported screens — the two above plus DayReportRecord, InitialStockList, InitialStockRecord, PendingTransfers, PosPackageNotice, PosReadiness, PosStartup, ProviderPayments, ReceiptRecord and RoomChargeReviews — lead-owned `foundation.rs` lane required |
| Standalone launcher (`apps/launcher/src/pos.rs`) | CODE-INSPECTED; executed tests PENDING | Inspected in this lane: 10 screens (Home, Sales, Ticket, Sale record, Kitchen, History, Shifts, Shift record, Day close, Settings); re-grepped at `c96e3dc63f`: `Screen` still 10 variants, so the other 10 crate screens have no standalone entry either. `IMPL-POS-LINK-43` records verification did not finish (600s wait, no counts) | Executed: `cargo test --locked -p erpx-launcher` (POS tests incl. `standalone_context_carries_pos_stamp`, `every_screen_has_unique_key_and_label`) in the Foundation container |
| Journeys with no crate surface (§2 journeys 1 host sign-in, 9, 10, 17, 19; crate-export-only at `c96e3dc63f`: 12, 13, 15, 16; partials 2, 3, 18) | PENDING | Current crate exports (`products/pos/ui/src/lib.rs` at `c96e3dc63f`, counted this lane): PosHome, SaleList, CashTicket, SaleRecord, ShiftList, ShiftRecord, KitchenList, HistoryList, DayCloseList, SettingsList, DayReportRecord, InitialStockList, InitialStockRecord, PendingTransfers, PosPackageNotice, PosReadiness, PosStartup, ProviderPayments, ReceiptRecord, RoomChargeReviews — still no sign-in, hotel-front, holding-admin/reports, image or branding surface; startup (`PosStartup`), initial-stock (`InitialStockList`/`InitialStockRecord`), provider-payment (`ProviderPayments`) and room-charge (`RoomChargeReviews`) surfaces now exist as crate exports but with no Shell/launcher wiring and no live proof at `c96e3dc63f` (executed rerun PENDING; NO-GO unchanged) | New implementation lanes per journey in `products/pos/ui` plus Shell/launcher wiring; no test rerun can close these |
| Live allowed/denied role matrix | PENDING beyond the single live test | `RUN8-POS-LIVE-69` proves `pos_live_sale_round_trip_and_denied_role` only. No executed log covers per-permission live cases (`pos.sell`/`pos.kitchen`/`pos.approve`/`pos.configure`/`pos.reports`), wrong-scope, expired or revoked actors for the current slice | Dedicated live lane extending the `pos_live_round_trip_postgres` harness; name the new cases there, do not infer them from fake-transport tests |

The crate (`products/pos/ui/`, `erpx-pos-product-ui`) is no longer read-only. `PosPort` (`products/pos/ui/src/port.rs`) declares 72 methods at `c96e3dc63f`: four required reads (`list_sales`, `get_sale`, `list_shifts`, `get_shift`) plus 68 defaulted methods that fail closed with `Unavailable` on any port that does not override them (at the `790eca7884`/`2f38ac902b` slice the trait declared 38: 4 required + 34 defaulted, counted this lane; the earlier "25" here was wrong at both revisions). `HttpPosPort` overrides all 72 (impl block counted this lane) over the server surfaces described for the `790eca7884` slice below (newer methods' surfaces not re-enumerated in this lane): `GET /api/v1/holdings/{holding_slug}/pos/workspace` (sales history page/cursor/search, `?sale=` detail, shifts list and direct `?tab=shifts&shift=` detail), `GET /api/v1/holdings/{holding_slug}/pos/front-workspace` (kitchen queue, ticket refunds), and `POST /api/v1/holdings/{holding_slug}/pos/commands/{operation}` with an `idempotency-key` header (derived `command_key` namespaces for line/payment/kitchen/shift/cash/refund-review commands; caller nonce for `sale.create` and `refund.request`), plus `POST .../pos/cash/create` for cash movements. Record kinds now include `Ticket` (sale + lines + payments + shifts + refunds), `KitchenItem`, `Register`, `CashMovement` and `Refund`; `PosError` splits `Unauthorized` (401) from `Forbidden` (403). Screens (`products/pos/ui/src/screens.rs`; 10 exported components per `lib.rs` at the `790eca7884` slice, 20 at `c96e3dc63f` after adding DayReportRecord, InitialStockList, InitialStockRecord, PendingTransfers, PosPackageNotice, PosReadiness, PosStartup, ProviderPayments, ReceiptRecord and RoomChargeReviews): `PosHome`, `CashTicket` (full selling ticket: add/set/remove line, hold/resume, cash payment, complete, return request, refund review), `SaleList` (list, lookup/search, create-sale form, inline ticket), `SaleRecord` (wrapper rendering `CashTicket`), `ShiftList` (open/close/review, cash movement create/approve, inline shift detail), `ShiftRecord`, `KitchenList` (transition/cancel), `HistoryList` (completed-only filter, lookup/search, inline ticket), `DayCloseList`, `SettingsList`. Every command receipt is strictly checked (id, state and `version+1`, with completion also accepting same-version replay); malformed success bodies fail closed as `Unavailable`. The method and screen counts in this paragraph were re-enumerated in this correction lane at `c96e3dc63f` (trait span `port.rs:698` to the `HttpPosPort` struct; `lib.rs` screens export); an executed rerun at `c96e3dc63f` remains PENDING (see the refresh table).

Superseded historical run (retained for traceability; do not quote its counts as current — the current executed counts are the `VFY-POS-REV-50` rows in the refresh table above). Verbatim crate test result, run in the Foundation container (`colima-erpx-foundation`, key `checkout-arch-rust1.99.1`, container `erpx-foundation-checkout-arch-rust1991-workspace-1`) with ERPX_BUN_BIN=/usr/local/bin/bun and CARGO_BUILD_JOBS=1:

```bash
docker-compose -f .devcontainer/foundation/compose.yaml exec -T -e ERPX_BUN_BIN=/usr/local/bin/bun -e CARGO_BUILD_JOBS=1 workspace cargo test --locked -p erpx-pos-product-ui --test screen_tests
```

```text
Blocking waiting for file lock on build directory
Finished `test` profile [unoptimized] target(s) in 10m 32s
Running tests/screen_tests.rs (target/debug/deps/screen_tests-cf72e524eb2f66dd)

running 74 tests
test add_line_helpers_gate_and_land ... ok
test create_helpers_match_server_bounds ... ok
test css_keyboard_focus_and_reduced_motion_hold ... ok
test css_uses_horizon_pulse_tokens ... ok
test error_lines_and_retry_flags ... ok
test history_helpers_filter_completed ... ok
test empty_pages_have_no_rows ... ok
test http_add_line_sends_idempotent_command ... ok
test http_approve_refund_sends_idempotent_command ... ok
test http_cancel_kitchen_validates_and_sends ... ok
test http_add_line_validation_and_receipt_fail_closed ... ok
test http_cash_movement_posts_to_cash_route ... ok
test http_approve_cash_movement_posts_and_receipts ... ok
test http_close_shift_posts_and_receipts ... ok
test http_create_sale_validation_and_receipt_fail_closed ... FAILED
test http_create_sale_sends_nonce_key_and_parses_receipt ... ok
test http_get_shift_by_id_request_shape ... ok
test http_get_sale_malformed_success_is_unavailable ... ok
test http_get_sale_parse_workspace ... ok
test http_get_shift_list_response_is_not_a_detail ... ok
test http_get_shift_malformed_success_is_unavailable ... ok
test http_get_ticket_by_id_and_refunds ... ok
test http_get_ticket_not_found_denied_transport_and_empty ... ok
test http_get_ticket_parses_refunded_minor ... ok
test http_get_ticket_refunds_failure_stays_unknown ... ok
test http_list_kitchen_denied_and_down ... ok
test http_list_kitchen_missing_or_malformed_fails_closed ... ok
test http_list_sales_parse_page ... ok
test http_list_kitchen_request_and_parse ... ok
test http_list_sales_request_shape ... ok
test http_list_shifts_malformed_register_and_missing_lists ... ok
test http_list_shifts_parse_page ... ok
test http_list_shifts_parses_registers_movements_permissions ... ok
test http_lists_malformed_row_is_unavailable ... ok
test http_lists_missing_rows_are_unavailable ... ok
test http_not_found_detail_is_none ... ok
test http_open_shift_posts_and_receipts ... ok
test http_port_emits_stamp_when_context_carries_it ... ok
test http_port_omits_stamp_when_context_has_none ... ok
test http_record_reads_propagate_transport_and_denied ... ok
test http_refund_review_receipt_and_validation_fail_closed ... ok
test http_reject_refund_sends_idempotent_command ... ok
test http_review_shift_posts_and_receipts ... ok
test http_search_sales_server_query_shape ... ok
test http_set_line_qty_discount_bound_stays_local ... ok
test http_transition_kitchen_receipt_and_validation_fail_closed ... ok
test http_transition_kitchen_sends_idempotent_command ... ok
test http_unauthorized_maps_to_error ... ok
test http_validation_errors_stay_local ... ok
test kitchen_helpers_match_legacy_flow ... ok
test kitchen_landed_helpers ... ok
test kitchen_permissions_gate_actions_and_cancel ... ok
test kitchen_reason_station_and_filter_helpers ... ok
test line_editable_matches_server_states ... ok
test lookup_ready_bounds_match_port ... ok
test lookup_sale_id_requires_exact_match ... ok
test mock_default_create_and_add_fail_closed ... ok
test mock_default_kitchen_port_fails_closed ... ok
test mock_default_shift_port_fails_closed ... ok
test mock_default_ticket_and_search_fail_closed ... ok
test mock_failure_surfaces_error ... ok
test mock_port_refund_review_defaults_unavailable ... ok
test mock_sale_list_then_record_selection ... ok
test http_unavailable_on_transport_and_server_errors ... ok
test mock_shift_list_then_record_selection ... ok
test option_summary_parses_snapshot ... ok
test refund_review_landed_and_done_text ... ok
test money_formats_minor_units ... ok
test refund_reviewable_requires_approve_role_and_requested_state ... ok
test refunded_payment_reduces_paid_and_due ... ok
test return_reason_ok_bounds_match_port ... ok
test shift_text_and_landed_helpers ... ok
test shift_helpers_gate_actions_by_role_and_state ... ok
test screens_source_has_no_mock_rows ... ok

failures:

---- http_create_sale_validation_and_receipt_fail_closed stdout ----

thread 'http_create_sale_validation_and_receipt_fail_closed' (287616) panicked at products/pos/ui/tests/screen_tests.rs:2437:9:
assertion `left == right` failed
 left: Unavailable("missing data envelope")
right: Unavailable("sale creation receipt mismatch")
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace


failures:
    http_create_sale_validation_and_receipt_fail_closed

test result: FAILED. 73 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s

error: test failed, to rerun pass `-p erpx-pos-product-ui --test screen_tests`
```

Exact counts: 74 run, **73 passed, 1 failed**, 0 ignored. The 10m32s build time is dominated by the shared-target file-lock queue (`Blocking waiting for file lock on build directory`); test execution itself took 0.01s. Unit tests in crate `src/`: 0 (no `#[cfg(test)]` under `products/pos/ui/src/`). Doc-tests were not run by this invocation (`--test screen_tests` only). Host-side POS tests were inspected, not executed, in this lane (see wiring below). All 73 passing tests use in-memory fakes (`Rec` GET transport, `CmdRec` POST transport, routed transport, `Mock` port); none touches PostgreSQL, a live gateway, or a rendered DOM. The single failure is message-level, not behavioural: for body `{"context":{}}` (no `data` envelope) the test expects `Unavailable("sale creation receipt mismatch")` but `data_of` fails first with `Unavailable("missing data envelope")`. The create still fails closed; owning lane must align test expectation or port message. Because the panic aborts that test at line 2437, its later denied (403) and transport-down assertions never executed in this run.

### Journey-to-evidence table (§2 journeys 1–19)

Verdicts: **Covered (slice)** means the port method(s) and screen exist and the cited fake-transport/mock/helper tests prove found, not-found, malformed, denied, transport, validation and receipt behaviour at port/helper level, for reads and now writes. It does not mean live-proven. **Partial** means a named sub-surface exists but the journey as inventoried is mostly absent. **Absent remainder** means no port kind or screen exists in this crate.

| Journey (§2) | Verdict | Port method / screen | Evidence (test names) or remainder |
| --- | --- | --- | --- |
| 1. Front sign-in and account recovery | Absent remainder | none in crate; denial blocks only | `http_unauthorized_maps_to_error`, `error_lines_and_retry_flags` prove 401→sign-in text; no form, recovery or session handling in crate. Host sign-in is outside this crate |
| 2. Launch, work-role choice, company picker, account continue | Partial (host) | no crate screen; slug/context consumed by port | Hosts own selection (launcher `select::Product::Pos`, Shell sections/tiles; see wiring). Crate sends company/assignment/revision/version/branch headers (`http_list_sales_request_shape`); no launch/role-choice flow in crate |
| 3. POS front home | Partial | `PosHome` tiles from `list_sales` + `list_shifts` | Parse proven by `http_list_sales_parse_page`, `http_list_shifts_parse_page`, `http_list_shifts_parses_registers_movements_permissions`; legacy destination-index links/work queues absent; tile rendering untested |
| 4. Selling at the counter | Covered (slice) | `create_sale` (SaleList form → inline `CashTicket`); `get_ticket`, `add_line`, `set_line_qty`, `remove_line`, `hold_sale`, `resume_sale`, `record_cash_payment`, `complete_sale` in `CashTicket`; `SaleRecord` wraps `CashTicket` | Found/parse `http_create_sale_sends_nonce_key_and_parses_receipt`, `http_add_line_sends_idempotent_command`, `http_get_ticket_by_id_and_refunds`, `http_get_ticket_parses_refunded_minor`; gating `line_editable_matches_server_states`, `add_line_helpers_gate_and_land`, `create_helpers_match_server_bounds`, `refunded_payment_reduces_paid_and_due`; validation/receipt fail-closed `http_add_line_validation_and_receipt_fail_closed`, `http_set_line_qty_discount_bound_stays_local`. One failure: `http_create_sale_validation_and_receipt_fail_closed` (receipt-message mismatch above). No live sale round trip |
| 5. Cashier operations | Covered (slice) | `list_shifts` (registers/movements/permissions), `create_cash_movement`, `approve_cash_movement` in `ShiftList` | `http_list_shifts_parses_registers_movements_permissions`, `http_cash_movement_posts_to_cash_route`, `http_approve_cash_movement_posts_and_receipts`, `shift_helpers_gate_actions_by_role_and_state`; malformed registers/missing lists fail closed (`http_list_shifts_malformed_register_and_missing_lists`) |
| 6. Kitchen queue | Covered (slice) | `list_kitchen`, `transition_kitchen`, `cancel_kitchen` in `KitchenList` via front-workspace | `http_list_kitchen_request_and_parse`, `http_list_kitchen_missing_or_malformed_fails_closed`, `http_list_kitchen_denied_and_down`, `http_transition_kitchen_sends_idempotent_command`, `http_transition_kitchen_receipt_and_validation_fail_closed`, `http_cancel_kitchen_validates_and_sends`, `kitchen_helpers_match_legacy_flow`, `kitchen_permissions_gate_actions_and_cancel`, `kitchen_landed_helpers` |
| 7. Shifts, shift receipt, approvals | Partial | `open_shift`, `close_shift`, `review_shift`, `get_shift` (direct `?tab=shifts&shift=`); `ShiftList` inline detail, `ShiftRecord` | Writes/reads proven at slice level (`http_open_shift_posts_and_receipts`, `http_close_shift_posts_and_receipts`, `http_review_shift_posts_and_receipts`, `http_get_shift_by_id_request_shape`, `http_get_shift_malformed_success_is_unavailable`, `http_get_shift_list_response_is_not_a_detail`). Dedicated holding approvals surface and shift-receipt section beyond `shift_detail` fields absent |
| 8. Sales history, receipts, reversals | Partial | `HistoryList` (completed filter, lookup via `get_sale`/`search_sales`, inline `CashTicket`); refund request/review in `CashTicket` (`request_return`, `approve_refund`, `reject_refund`); `timeline` detail | `history_helpers_filter_completed`, `http_search_sales_server_query_shape`, `http_approve_refund_sends_idempotent_command`, `http_reject_refund_sends_idempotent_command`, `http_refund_review_receipt_and_validation_fail_closed`, `refund_reviewable_requires_approve_role_and_requested_state`, `http_get_ticket_refunds_failure_stays_unknown`. Print/receipt-section surfaces absent; rendering unproven |
| 9. Hotel front lists (PMS boundary) | Absent remainder | none | No port kind/screen; §2 ownership-split gap (shared `pos`/`pms` front entry) unchanged |
| 10. Holding admin home, reports, approvals | Absent remainder | none (`PosHome` tiles are counts, not the holding destination index) | No reports/approvals holding port kind/screen; server surfaces unused by this crate |
| 11. POS settings | Covered (slice) in crate + standalone; Shell PENDING | `SettingsList` (settings registers/catalogue/tables plus operations/schedules/service-policy sections, per `IMPL-POS-JOURNEY3-39`) | Executed only as part of the bundled `screen_tests` counts above (106/0 at `790eca7884`); no per-journey count is cited because no log enumerates one. No Shell tile in `PosPanel` (see refresh table) |
| 12. Startup prerequisites and accounting prep/approval | Absent remainder | none | No startup/accounting port kind/screen; cross-owner Finance/Commerce masters unproven here |
| 13. Initial physical stock settings and count | Absent remainder | none | No port kind/screen; writes Inventory-owned per §2/§5 census blocker |
| 14. Day close and day report | Covered (slice) in crate + standalone; Shell PENDING | `DayCloseList` (exported in `lib.rs`; `DayBlocker`/`DayClose`/`DayClosePage`/`DayReport`/`DayTotals` types exported) | Executed only as part of the bundled `screen_tests` counts above; no per-journey count is cited because no log enumerates one. No Shell tile in `PosPanel` (see refresh table) |
| 15. Stripe provider payments | Absent remainder | none (cash only: `record_cash_payment` hardcodes `method: cash`) | No provider port kind/screen; §5 composition blockers (Stripe TH realm/OAuth, webhook holding resolution) unchanged |
| 16. Room charges and reversals | Absent remainder | none | No room-charge port kind/screen; §2 journey-16 census-vs-domain conflict not resolved by this submission |
| 17. Catalogue images | Absent remainder | none | No image port kind/screen; Files-owner blocker (§2/§5) unchanged |
| 18. Record drawer and requested-section views | Partial | `SaleRecord` (ticket wrapper), `ShiftRecord`, inline picks in lists | Sale/shift record evidence as Journeys 4/7/8; no `@record` drawer/parallel-route resolution and no `recordSection` handling in crate |
| 19. Scoped branding and install assets | Absent remainder | none | No manifest/icon/logo port kind/screen in crate |

### Standalone and Shell wiring (inspected live, not executed in this lane)

Standalone (`apps/launcher`, code-inspected in this lane; supersedes the following historical six-tab description): `apps/launcher/src/pos.rs` declares a 10-value `Screen` enum — Home, Sales, Ticket, Sale record, Kitchen, History, Shifts, Shift record, Day close, Settings — rendering the 10 crate screens including `DayCloseList` and `SettingsList`, with deep-link/record entry per `IMPL-POS-LINK-43`. Executed launcher tests are PENDING (see refresh table; that lane's verification did not finish).

Historical description (superseded): `main.rs` routes `select::Product::Pos` to `pos::PosStandalone` (`apps/launcher/src/pos.rs`). Six signal-switched tabs — Home, Sales, Ticket, Kitchen, History, Shifts — rendering `PosHome`, `SaleList`, `SaleRecord` (hence `CashTicket`), `KitchenList`, `HistoryList`, `ShiftList` from one `HttpPosPort` built from `select::stand("POS")` + `erpx_ui::live_transport()`, with context stamped `module=pos`/`destination=pos` and proof from `ERPX_INBOX_COOKIE` when present. Ticket entry is a lookup box gated by `lookup_ready`. There is no `ShiftRecord`-by-id tab (shift detail is inline in `ShiftList`) and no router/deep-link state. Its two unit tests (`standalone_context_carries_pos_stamp`, `every_screen_has_unique_key_and_label`) were read, not run, in this lane.

Shell (`platform/ui`, code-inspected in this lane): `PosPanel` (`platform/ui/src/foundation.rs`, line 4383) mounts only when `pos_active` holds (line 441 — selected area `pos` plus a `pos` server section or POS tile; mounted at lines 13920/14308) and offers eight tiles: Home, Sales, Ticket (`CashTicket` directly), Shifts, Sale record, Shift record, Kitchen, History (`PosScreen`, line 4318). Sale/shift records open from id boxes gated by `pos_id` (line 4329). The port comes from `live_pos_port()` (line 4264; `live_config`/`live_context`, `blocked_transport` fallback on config error) stamped `module=pos`/`destination=pos` via `pos_context` (line 4300) with the same cookie proof. **Shell parity gap (current):** standalone exposes 10 screens, Shell 8 — `DayCloseList` and `SettingsList` have no Shell tile or view (at `c96e3dc63f` the crate exports 20 screens, so 12 lack Shell tiles and 10 lack standalone entries; see the correction note in the §7 refresh). Shell POS unit tests (`pos_active_*` ×2, `live_pos_context_carries_pos_stamp`, `pos_id_trims_and_rejects_empty`) are code-present but no executed run is cited in any managed-fleet log — PENDING per the refresh table. The earlier claim that Shell is a superset of standalone is superseded by this gap.

### Allowed and denied roles

Server side (code-read, not exercised live): composition `workspace_access` (`platform/composition/src/pos.rs`) builds the work-authorization request itself — standard mode requires exactly `pos.read`, `module: pos`, `destination: pos`, `api: true` — and derives module/destination from the route-built request, never from client headers. The client stamp (`x-erpx-context-module/destination/proof`, emitted only when `Context` carries them, replacing stale caller headers) is proven by `http_port_emits_stamp_when_context_carries_it` and `http_port_omits_stamp_when_context_has_none`. Beta admission for API reads already landed and still stands: `"pos"` is in the `api=true` list of `beta_destination_allowed` (`modules/identity-access/server/src/domain/work_admission.rs`). Server operations the port posts all exist in `modules/pos/server/src/domain/commands.rs` (code-read: `sale.*`, `payment.create`, `refund.*`, `kitchen.*`, `shift.*`, `cash.approve`), and the server parses direct `?shift=` reads (`modules/pos/server/src/adapters/read_http.rs`).

Client side: 401 maps to `PosError::Unauthorized` (sign-in-required text) and 403 to `PosError::Forbidden` (distinct permission text) — the earlier §7 conflation defect is fixed, with distinct `error_line`/`retryable` behaviour proven by `error_lines_and_retry_flags` and `http_unauthorized_maps_to_error`. Screens additionally gate actions on the server permissions payload (`pos.sell`, `pos.approve`, `pos.kitchen`): `line_editable`, `holdable`/`resumable`, `refund_reviewable`, `kitchen_can_act`/`kitchen_can_cancel`, `shift_can_*`, `blockers`. Gating logic is proven against fabricated payloads, including the fail-closed defaults (`mock_default_*_fail_closed` ×5). Detail-read 404s map to `Ok(None)` (not-found card) for sale, ticket and now shift (`http_not_found_detail_is_none`, `http_get_ticket_not_found_denied_transport_and_empty`); a list-read 404 still surfaces as a `NotFound` error block.

Unproven: no test exercises a live signed-in, signed-out, wrong-holding/company/branch/department, under-privileged, expired or revoked actor against the real gateway. Holding isolation, per-permission server enforcement (`pos.sell`/`pos.kitchen`/`pos.approve`/`pos.configure`/`pos.reports` beyond `pos.read`), package-capability gates, expiry/revocation and Shell-cache denial are all unproven for this slice. The denied/transport assertions inside the one failing test did not execute (see above); equivalent denied coverage exists in sibling tests (`http_list_kitchen_denied_and_down`, `http_record_reads_propagate_transport_and_denied`).

### Data round-trip statement

Proven by fakes only: request shapes (holding-scoped workspace/front-workspace URLs, `?tab=history` cursor/`q` escaping, `?sale=`, `?tab=shifts&shift=`, `?tab=kitchen`; verified-context headers replacing stale values); command bodies with `expectedVersion`, deterministic idempotency keys and caller nonces; strict receipt checks (id/state/version) and strict malformed-body rejection to `Unavailable` (missing envelope/lists, id-less or mismatched rows, malformed lines/payments/registers/movements/refunds/kitchen rows); local validation failing before any transport call (zero recorded calls); minor-unit `i64` preservation and display (`money_formats_minor_units`), ticket `due_minor` net of succeeded/refunded payments; ticket refunds degrading to `refunds_known=false` with a timeline warning when the second front-workspace read fails. `screens_source_has_no_mock_rows` proves no fixture rows leaked into shipped screens/port.

Not proven and requiring live proof (historical paragraph, superseded in part by the refresh table above: one live Postgres round trip now passes per `RUN8-POS-LIVE-69`, and rendered tests exist and pass at `790eca7884` per `VFY-POS-REV-50`/`FIX-POS-CLICK-35`): every read and write against the real gateway and PostgreSQL beyond that single live test. Within that single test's scope a live server was exercised; the fake-transport limits still describe the screen-test evidence: `Rec` fails POSTs ("post is not used by reads"), `CmdRec` fails GETs, and routed fixtures were authored to the port's expected field names. The parser accepts both snake_case and camelCase keys (`text_of`/`minor_of` dual lookup), which tolerates drift but also masks it — fixture-to-server alignment is code-read only, never call-proven. Server-side scoping of returned rows, history pagination beyond page one against real cursors (shifts carry no cursor at all: `next_cursor` always `None`), money equality end-to-end, write-then-readback by the same IDs, replay/idempotency safety against the real command handlers, and denial-leaves-no-partial-write are all open. There are **no rendered-DOM tests** for any POS screen in the crate or either host: evidence is pure helpers, fake-transport port calls and CSS source assertions (`css_uses_horizon_pulse_tokens`, `css_keyboard_focus_and_reduced_motion_hold`) only, so layout, focus, reduced-motion behaviour and `use_resource` wiring in a real renderer remain entirely unproven.

### Known server gaps affecting journeys

- **Suite red (1/74) + uncommitted tree (superseded).** At the historical run below, `http_create_sale_validation_and_receipt_fail_closed` failed on receipt-message expectation and the slice was uncommitted. Current state per the refresh table: committed, green at `790eca7884` (screen 106/0, rendered 40/0, lib 14/0, `VFY-POS-REV-50`); HEAD rerun at `c96e3dc63f` PENDING (source recount at that HEAD: screen 106, rendered 40, lib 58 `#[test]`; not executed evidence).
- **Page (non-API) destination still beta-denied.** `beta_destination_allowed` admits `"pos"` only on the `api=true` branch; the `api=false` branch admits only shell roots, so a future non-API page-entry path through destination `pos` would be denied. Covered API reads are unaffected. Recorded as a gap, not a defect of the covered slice.
- **Shifts list carries no cursor.** `list_shifts` always returns `next_cursor: None`; `get_shift` no longer needs the complete list (direct `?shift=` is server-supported and client-tested), but list completeness still rests on the server's bounded shifts read.
- **Ticket refunds are best-effort.** If the refunds read fails, the ticket still renders with `refunds_known=false`; refund review then stays gated off, but return actions must be re-checked against that flag in the UI. No other detail read tolerates partial failure this way.
- **Sale number fallback (benign).** `sale_of` falls back to the sale id when `number` is empty/missing. Display-only and consistent between list and detail. No action required.

Code issues from the earlier §7, re-checked against live code: (1) 401/403 conflation — **fixed** (distinct variants and texts). (2) 404 asymmetry — **fixed for detail reads** (sale/ticket/shift all `Ok(None)`); list-read 404 remains an error block by design. (3) Empty-id inconsistency — **contained**: hosts reject empty ids before opening records (`pos_id`, `lookup_ready`), and the port consistently returns `Invalid` without a transport call. No new defects were observed beyond the red assertion above; strict parsing, receipt checks and stamp emit/omit behaved as tested.

### Recommendation: go / no-go for release review

**NO-GO for release-review approval in the current state — and NO-GO for release of the POS product, for route retirement, or for any certification claim.**

The slice is materially stronger than the earlier pattern submission: selling, cashier, kitchen, shift, refund, settings and day-close surfaces now exist behind strict receipts, role gating and fail-closed defaults, the crate suite is green at `790eca7884`, and one live Postgres round trip passes (`RUN8-POS-LIVE-69`). That progress does not clear release review while the HEAD rerun, the Shell parity gap, the broader live matrix and the absent journeys remain open. Blockers (refreshed; supersedes the pre-commit blocker list):

1. **HEAD rerun PENDING:** product-ui green counts (screen 106/0, rendered 40/0, lib 14/0) were executed at `790eca7884` (`VFY-POS-REV-50`); no executed product-ui run at current HEAD `c96e3dc63f` (crate commit `10728fbd54`) is cited in any log in this lane; the source recount at that HEAD is screen 106 / rendered 40 / lib 58 `#[test]`, which is not an executed verdict. Next cargo lane: `cargo test --locked -p erpx-pos-product-ui --tests` in the Foundation container.
2. **Live evidence is one test:** `RUN8-POS-LIVE-69` passes `pos_live_sale_round_trip_and_denied_role` (1/0) against Postgres. The broader live allowed/denied matrix (per-permission, wrong-scope, expired/revoked) and the DB-gated `cash_movement_postgres` suite (7 tests, no verdict) are PENDING per the refresh table.
3. **Shell parity gap:** Shell exposes 8 of the crate's 20 screens at `c96e3dc63f`; `DayCloseList`, `SettingsList` and the 10 journey-WIP screens (DayReportRecord, InitialStockList/Record, PendingTransfers, PosPackageNotice, PosReadiness, PosStartup, ProviderPayments, ReceiptRecord, RoomChargeReviews) are absent from `PosPanel`. Executed Shell POS unit tests are also PENDING (`cargo test --locked -p erpx-ui pos_`).
4. **Coverage gaps:** Journeys 1, 9, 10, 12, 13, 15, 16, 17 and 19 absent in crate; 2, 3, 7, 8 and 18 only partial (host entry, home tiles, holding approvals/receipt surfaces, record-drawer routing). Journeys 11 and 14 are now covered (slice) in crate + standalone, Shell PENDING.
5. **Server binaries partial:** `VFYS-POS-69` stopped fail-fast at the DB-gated binary; remaining `erpx-pos-server` test binaries are unverified from that run.
6. **Entry/external gates stand:** §5 external blockers are unchanged — Stripe TH realm/OAuth composition, Files-owned images, Inventory-owned initial-stock writes, PMS room-charge decision path. (The earlier `P04-READY` queue reading in this section was taken from a queue read that this documentation lane did not repeat; re-check `queue.json` before relying on it.)

Reviewer next action: next cargo lane reruns the product-ui suite at HEAD `c96e3dc63f` to green, runs `cargo test --locked -p erpx-ui pos_` and `cargo test --locked -p erpx-launcher`, completes the `erpx-pos-server --tests` run past the DB-gated binary, and runs the cash-movement Postgres suite with `ERPX_TEST_ADMIN_URL` set; the lead-owned Shell lane adds the missing DayClose/Settings tiles. Until blockers 1–4 close, no POS journey may be retired per §4.

P05-POS-04 live correctness rerun (lane 247; disposable lane PostgreSQL `erpx_local_247_*`, 4-database Local schema 480, jobs worker running, fresh DOM bundle rebuilt — wasm sha256 `565307b6…` 41257985 B at build HEAD `00545980de`, server at `e9d38edf` — served by a Local install whose health stayed degraded only on the scanner leg (`ERPX_CLAMD_SOCKET_REQUIRED`); workspace A wedged mid-lane so builds/server ran host-side against the same lane PG, deviation recorded): sign-in, company/assignment select, Shell home held context and the stamped workspace-preference save (`sectionId pos` round-trip, visible as the saved start page in the Shell) all PASS live, and the POS standalone renders its full 19-tile chrome with working navigation, lookup gates and error mapping on both the signed-in and unauthenticated profiles. Every POS data leg is BLOCKED on one root cause: Local mode hardcodes `pos_companies: BTreeMap::new()` (`platform/composition/src/private_development_api.rs:3872`), so `pos_workspace_router`/`pos_command_router`/`cash_movement_router` never mount — stamped reads for workspace/front/backoffice/catalogue-settings/startup/initial-stock return plain `404 Not Found` and every affected tile renders `That record was not found.` (Ticket's graceful Sale-not-found surface excepted); writes are likewise 404 (`commands/shift.open`, `cash/create`) and the mounted day-close router fails closed verbatim `422 POS_SETUP_REQUIRED — Configure Company POS settings.` with no sanctioned settings/register producer in the lane grant. The two mounted reads (day-closes list, room-charge reversals) return stamped-empty 200s but 401 false-expiry sign-in text in the browser under a valid session, and the initial-stock record route demands an Inventory actor (`401 INVENTORY_ACTOR_INVALID`). Denied leg: unauthenticated preference read 401 `SESSION_REVOKED` PASS; POS reads are indistinguishable 404s behind the mount gap, and a fresh unauthenticated profile cold-loading `?product=pos` sees the full standalone chrome with no sign-in surface (no data disclosed — fail-open chrome finding, cf. CRM lane 266/269). Closing P05-POS-04 needs the lead mount lane to populate `pos_companies` for Local (mirroring `operations_companies`), a sanctioned POS settings/register producer for write round-trips, and a standalone actor-stamp decision for the two mounted routers. Evidence: `.scratch/dev/ember-native/lane247/REPORT.md` + logs/screenshots.
