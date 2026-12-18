# P05-FINANCE scope

Scope definition for `P05-FINANCE-01` on `codex/erpx-dioxus-foundation` (queue baseline `d1f9fee6ee`, checkout HEAD `032d25f17f` at discovery). The [queue](../queue.json) tracks `P05-FINANCE-01` through `-05` as `planned`. This document defines scope only; it cites no Dioxus code, because none exists for Finance yet. Every journey below traces to a legacy intent row in [finance.csv](../intents/finance.csv) (274 rows) and to a Next.js file read in this checkout.

GOAL.md delivery sequence, P05 row: run all registered product families in parallel where independent; for each family complete its five tasks in order from scope through standalone use, Shell integration, correctness and release review; trace real user journeys to legacy intent, test allowed and denied roles and verify data round trips; a scaffold or screenshot alone cannot close a product.

## 1. Family-to-owner mapping

| Layer | Path | Role |
| --- | --- | --- |
| App | `apps/finance/` (`@erpx/app-finance`) | Next.js app shell. `apps/finance/src/app/page.tsx`, `layout.tsx`, `login/page.tsx`, `product-entry/page.tsx`, `choose-work-role/page.tsx`, `launch/route.ts`, `account/continue/route.ts`, `proxy.ts`. Holding routes under `apps/finance/src/app/holdings/[holdingSlug]/...` are thin re-exports, e.g. `finance/page.tsx` re-exports `@erpx/finance-ui/routes/holdings/[holdingSlug]/finance/page`. 270 `page.tsx` files, 2 `route.ts` files. |
| Owner UI (routes + components) | `modules/finance/ui/` (`@erpx/finance-ui`) | Canonical Finance routes: `modules/finance/ui/src/routes/holdings/[holdingSlug]/finance/...` (265 `page.tsx`), mirrored `@record/...` drawer routes, plus `modules/finance/ui/src/routes/api/` (no files at discovery) and `modules/finance/ui/src/public/` (`client.ts`, `server.ts`, `contracts.ts`, `native/native-finance-owner-envelope.ts`). 59 components under `modules/finance/ui/src/components/` (workspace, today, invoice/payment/refund/bank/consolidation controls, money provider). |
| Owner server (TS + Rust) | `modules/finance/server/` (`@erpx/finance-server`, crate `erpx-finance-server`) | `modules/finance/server/src/adapters/` (523 TS files, 615 Rust files; `lib.rs` exposes `adapters`, `application`, `domain`, `public`). Public entry `modules/finance/server/src/public/finance.ts` (workspace reads, `invoicesPage`, `aging`, `invoiceWorkspace`) consumed by presenters; native read facade `modules/finance/ui/src/lib/native-invoice-read.ts` (`nativeInvoicesPage`, `nativeInvoiceAging`). |
| Presenters (shared workplace) | `platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/finance/` | 48 `screen.tsx` files that render lists and records. Example: `_presenters/finance/invoices/screen.tsx` imports `FinanceWorkspace` from `@erpx/finance-ui/components/finance-workspace`, `financeChartListNative` / `invoicesPage` from `@erpx/finance-server/public/finance`, and `requireWorkContext` / `publicScope` from `@erpx/identity-access-server/public/authorization`. |
| Workplace API stub | `platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/finance/` | Contains only `[...path]/` and `sales/` directories at discovery; no `route.ts` handler was found under `platform/workplace/src/routes/api/` for Finance. Finance data currently flows server-side through presenters, not through a Finance REST route in the app tree. Verify the live mount before `-02` (see Gaps). |
| Product assembly | *(none)* | There is no `products/finance/`. `products/` holds `account`, `admin`, `apps`, `booking`, `forms`, `learn`, `legal-portal`, `people`, `portal`, `recruit`, `service`, `supply` only. Finance assembly today is `apps/finance` + `modules/finance/ui` routes + workplace presenters. `-02`/`-03` must create or explicitly waive a product assembly entry; do not assume one exists. |
| Contracts | `platform/contracts/src/finance-journal-*.generated.ts`, `platform/contracts/src/finance-purchase-controls.ts` | Generated journal create/read/edit/post contracts. There is no `contracts/next/` directory in this checkout (`contracts/` holds only `modules/` and `plugins/`); the brief's `contracts/next/` reference resolves to these generated contracts plus owner `public/` modules. Recorded as a gap, not guessed. |
| Cross-owner | `modules/commerce/`, `modules/organization/`, `modules/collaboration/`, `modules/field-service/` (consumers) | Import `@erpx/finance-server` / `@erpx/finance-ui` for posting setup, attachment purchases and facts (see §4). |

## 2. User-journey inventory

Counts from `docs/status/foundation/intents/finance.csv` (274 rows): 199 record-open intents, 52 list intents (45 distinct list nouns), 10 home intents, 8 entry/shell intents, 2 blank-create intents, 3 other (sales settings, unmatched drawer resolve, shell render counted in entry). Record-open rows repeat one record noun across three presentation variants — full page, drawer over current page, and full page/drawer at a requested record section — so the 22 principal journeys below group those variants. Permission for almost every Finance intent is `signed-in user authorized for this holding finance workspace`; allow means the authorized holding user sees only that holding's data, deny means signed-out, unauthorized or wrong-holding users see no Finance data, and failure means missing record/section shows not-found and changes nothing, or list load failure shows an error and changes nothing.

| # | Journey | Legacy intent source ([finance.csv](../intents/finance.csv)) | Current Next.js implementation |
| --- | --- | --- | --- |
| J01 | Sign-in form; anonymous visitor authenticates and returns to the requested page; unsafe return paths sanitized | `T-3e2f60132b84` | `apps/finance/src/app/login/page.tsx` |
| J02 | Continue signed-in user after sign-in to the authorized Finance return destination | `T-1a187ffc9bcc` | `apps/finance/src/app/account/continue/route.ts` |
| J03 | Product-entry workspace chooser; signed-in users proceed to their Finance workspace or choose one | `T-7b87ffa4be8f`, `T-e1cb1e80c97c` | `apps/finance/src/app/product-entry/page.tsx` |
| J04 | Launch the requested Finance workspace; browser access failures recover to role choice | `T-ba0c91e82e7c` | `apps/finance/src/app/launch/route.ts` |
| J05 | Offer current work roles for the requested Finance workspace so one can be selected | `T-5db8c62deb5c` | `apps/finance/src/app/choose-work-role/page.tsx` |
| J06 | Render the Finance app shell shared by every Finance route | `T-428fdce3f2dc`, `T-8a0fb1ed6d52` | `apps/finance/src/app/layout.tsx`; `apps/finance/src/app/holdings/[holdingSlug]/layout.tsx` (delegates to `@erpx/platform-workplace/routes/holdings/[holdingSlug]/layout`) |
| J07 | Finance home (destination index for `path="finance"`) | `T-77906ebe6b30` | `modules/finance/ui/src/routes/holdings/[holdingSlug]/finance/page.tsx` → `DestinationIndex` from `@erpx/platform-workplace/components/destination-index` |
| J08 | Today home + actions / team / waiting lists | `T-d3c47fbcbb38`; lists `T-12be024f7416`, `T-2bbee31d8c91`, `T-ca22c7235507` | `modules/finance/ui/src/routes/holdings/[holdingSlug]/finance/today/page.tsx`, `today/actions/page.tsx`, `today/team/page.tsx`, `today/waiting/page.tsx`; presenter `_presenters/finance/screen.tsx` |
| J09 | Accounting home; journals list + journal record; ledger | `T-eaaec2fc8b3a`; list `T-4959ba80153f`; records `T-00b677327801`, `T-076e979c1d4c`, `T-146bb219783e` (+ drawer/section variants) | `modules/finance/ui/src/routes/holdings/[holdingSlug]/finance/accounting/page.tsx`, `accounting/journals/page.tsx`, `accounting/journals/[id]/page.tsx`, `accounting/journals/[id]/[recordSection]/page.tsx`; presenters `_presenters/finance/accounting/screen.tsx`, `_presenters/finance/journals/[id]/screen.tsx`, `_presenters/finance/ledger/screen.tsx` |
| J10 | Documents home; invoices, expenses, sales (invoices/sales/quote/receipts), payable, receivable, due drafts, contracts lists + records | `T-93435ec85726`; lists `T-284fc8926672`, `T-21ed35c46f30`, `T-e1521ac43a89`, `T-4287a1b53e2c`, `T-3419a22c2dd1`, `T-3856c9a465b2`, `T-0b4780004a1f`, `T-a29402a95a32`; records `T-0646494e252d`, `T-77f8ab90cdf5`, `T-999a3ef75045` (+ variants) | `modules/finance/ui/src/routes/holdings/[holdingSlug]/finance/documents/page.tsx`, `documents/invoices/page.tsx`, `documents/expenses/page.tsx`, `documents/sales/page.tsx` (+ `sales/invoices`, `sales/sales`, `sales/quote`, `sales/receipts`); presenters `_presenters/finance/invoices/screen.tsx`, `_presenters/finance/invoices/[id]/screen.tsx`, `_presenters/finance/sales/screen.tsx` |
| J11 | Cash home; payments, refunds, supplier batches, bank, collections lists + records (bank profile/statement/transaction, bank match group, collection case) | `T-ed1edf138c14`; lists `T-6fba8d0b78ee`, `T-29e2053f5a53`, `T-761183c31931`, `T-411a128ccf09`, `T-850e239813c1` (collections `T-850e237807b9`); records `T-f7c3d98b9964`, `T-9bd818262133`, `T-242a2f0da962` (+ variants) | `.../finance/cash/page.tsx`, `cash/payments/page.tsx`, `cash/refunds/page.tsx`, `cash/supplier-batches/page.tsx`, `cash/bank/page.tsx`, `cash/collections/page.tsx`; presenters `_presenters/finance/payments/screen.tsx`, `_presenters/finance/refunds/screen.tsx`, `_presenters/finance/bank/screen.tsx`, `_presenters/finance/collections/screen.tsx` |
| J12 | Reports home; company, group, group editions, statement packages lists + records; source journal behind a group edition entry | `T-530b59663e0a`; lists `T-42895464afd9`, `T-43678632cdd0`, `T-d6968fa8b921`; records `T-122b0026f03e`, `T-8b271e1ba956`; deep link `T-011ff7bfe4af` | `.../finance/reports/page.tsx`, `reports/company/page.tsx`, `reports/group/page.tsx`, `reports/group-editions/page.tsx`, `reports/group-editions/[id]/source/[journalId]/page.tsx`, `reports/statement-packages/page.tsx`; presenters `_presenters/finance/reports/screen.tsx`, `_presenters/finance/group-editions/screen.tsx`, `_presenters/finance/group-editions/[id]/source/[journalId]/screen.tsx` |
| J13 | Setup home + profile, books, chart, policy, checklist, opening, tools, AI, asset policies, expenses, hospitality settings, hotel import, thai tax lists | `T-4e0f52636da3`; lists `T-0a749e7dbb84`, `T-afb4f346a92b`, `T-6c9aaf54c593`, `T-4701bff8f447`, `T-6712ad7581ff`, `T-9192d2e743f6`, `T-3011d44f373c`, `T-47147f45cec9`, `T-35788a6e50ae`, `T-5fd725c7460d`, `T-a600de4513f1`, `T-8bcc9c1e7271` | `.../finance/setup/page.tsx` + `setup/profile|books|chart|policy|checklist|opening|tools|ai|asset-policies|expenses|hospitality-settings|hotel-import|thai-tax/page.tsx`; presenters `_presenters/finance/setup/screen.tsx`, `_presenters/finance/asset-policies/screen.tsx` |
| J14 | Tax home; entries, corrections, packages lists + records | `T-f7a642f8df4b`; lists `T-239714f59118`, `T-893d416e7fe3`, `T-0ea3d0f935d0`; records `T-6d86c735e4f3`, `T-d6ce9cf258ea`, `T-8fdd2e30f7ff` (+ variants) | `.../finance/accounting/tax/page.tsx`, `tax/entries/page.tsx`, `tax/corrections/page.tsx`, `tax/packages/page.tsx`; presenters `_presenters/finance/tax/screen.tsx`, `_presenters/finance/tax/entries/[id]/screen.tsx` |
| J15 | Hotel accounting home (+ hotel accounts/documents); restaurant accounting home | `T-90d241403006`, `T-65f7083d3412` | `.../finance/accounting/hotels/page.tsx`, `hotels/accounts/page.tsx`, `hotels/documents/page.tsx`, `accounting/restaurants/page.tsx`; presenters `_presenters/finance/hotels/screen.tsx`, `_presenters/finance/hotel-accounts/[id]/screen.tsx`, `_presenters/finance/restaurants/screen.tsx` |
| J16 | Accounting record family: open any of accrual run/schedule, aging bucket, calculation run, close, consolidation (+ elimination), finance account/book/plan/report (+ row/snapshot), asset (+ policy/run), instrument (+ run), obligation, recognition, business contract/bill, group acquisition/edition/ownership/pair/source(s), intercompany, trial balance, price list, statement/budget/cash-forecast sources — full page and drawer, with/without record section | 62 `finance/accounting/records/<kind>/[id]` route pairs; representative intents `T-02d38a50e543`, `T-108e048a7ea6`, `T-12a7a6d617ef`, `T-00a6743b877c`, `T-38b1b1b40b40` (full noun list in §6 reproduce) | `modules/finance/ui/src/routes/holdings/[holdingSlug]/finance/accounting/records/<kind>/[id]/page.tsx` + `[id]/[recordSection]/page.tsx`, mirrored under `@record/...`; `apps/finance/src/app/holdings/[holdingSlug]/@record/...` and `.../finance/accounting/records/...` re-exports |
| J17 | Cash/documents record family: payment, refund, supplier batch, bank match group/profile/statement/transaction, collection case, cash forecast sources, expense, invoice, thai document, document, receipt, account, entry, correction — full page and drawer variants | Representative intents `T-5912c250980f`, `T-431befe397cb`, `T-09128c88d6ef`, `T-1aa8a02e2d12`, `T-2c9124b4d99c` | `.../finance/cash/payments/[id]/page.tsx`, `cash/refunds/[id]/page.tsx`, `cash/supplier-batches/[id]/page.tsx`, `cash/records/<kind>/[id]/page.tsx`, `documents/expenses/[id]/page.tsx`, `documents/invoices/[id]/page.tsx`, `setup/thai-documents/[id]/page.tsx` (+ `@record` mirrors) |
| J18 | Book adjustments, close, engines, instruments, assets lists (accounting operations) | Lists `T-0b3d4c27460d`, `T-d0512a0032fc`, `T-a0e193959d9d`, `T-9140197b0af0`, `T-bac748431ece`, `T-7f60ed9d7f06` (accounts) | `.../finance/accounting/book-adjustments/page.tsx`, `close/page.tsx`, `engines/page.tsx`, `instruments/page.tsx`, `assets/page.tsx`; presenters `_presenters/finance/book-adjustments/screen.tsx`, `_presenters/finance/close/screen.tsx`, `_presenters/finance/engines/screen.tsx`, `_presenters/finance/instruments/screen.tsx`, `_presenters/finance/assets/screen.tsx` |
| J19 | Blank new expense form; viewing creates nothing | `T-614009d3273f` | `modules/finance/ui/src/routes/holdings/[holdingSlug]/finance/documents/expenses/new/page.tsx` |
| J20 | Blank new sales form; viewing creates nothing | `T-85f9990dea56` | `modules/finance/ui/src/routes/holdings/[holdingSlug]/finance/documents/sales/new/page.tsx`; presenter `_presenters/finance/sales/new/screen.tsx` |
| J21 | Sales document settings review; company list | `T-524116f69da4`; list `T-4ebdb57735d1` | `.../finance/documents/sales/settings/page.tsx`; presenter `_presenters/finance/sales/settings/screen.tsx` |
| J22 | Unmatched Finance record drawer path resolves to its record or an unavailable notice | `T-f4865e423b34` | `apps/finance/src/app/holdings/[holdingSlug]/@record/[...path]/page.tsx` (+ `default.tsx`, `error.tsx`) |

No journey above is invented: each cites an intent `case_id` read from [finance.csv](../intents/finance.csv) and a route/presenter file present in this checkout. The remaining intent rows are presentation variants (full page vs drawer vs section) of J09–J18 records and lists already covered.

### Gaps and conflicts in intent sources

- **Truncated nouns.** Several list intents use clipped labels (`List company`, `List AI`, `List team`, `List waiting`, `supplier batche` [sic]). Map them by route file, not by intent wording; J08/J13/J17 already do this. Do not create Dioxus screens named from the clipped noun alone.
- **No write/command intents.** The CSV covers open/list/home/entry only. Create/save/post/approve commands (expenses, sales, journals, payments) have no intent rows; their behavior must be scoped from components and server adapters in `-02`, not from the CSV. J19/J20 assert only that viewing a blank form creates nothing.
- **Permission is uniform.** 272 of 274 rows use the single holding-Finance permission (exceptions: anonymous sign-in `T-3e2f60132b84`, post-auth continue `T-1a187ffc9bcc`). Finer role splits (approver vs viewer vs preparer) are not in the intent map; `-02` must derive them from `requireWorkContext` / `hasPermission` call sites in presenters before claiming denied-role coverage.
- **API mount unclear.** No Finance `route.ts` handler exists under `apps/finance/src/app/` (only `launch` and `account/continue`) or `modules/finance/ui/src/routes/api/`. Whether the production gateway mounts Finance reads elsewhere must be verified live; the doc does not claim a REST contract that the tree does not show.

## 3. Dioxus scope for `-02` to `-05`

Shared constraints for all four tasks: one Dioxus business UI for standalone and Shell; company, branch and role independent per window; preserve user outcomes, permissions, links and data; long forms use a right drawer in the legacy UI and must keep deep links (`/holdings/[holdingSlug]/finance/...`, `?recordSection=`) working in Dioxus navigation. Data round trip for every mutation journey means: Dioxus command → existing Rust Finance owner (`erpx-finance-server`) or its successor port → PostgreSQL → re-read shows the change, with idempotency/replay safety. A screenshot or in-memory fixture cannot close any task (GOAL.md P05 row).

### `-02` Standalone use

- Surfaces: J01–J15 homes/lists and J19/J20 blank forms as standalone Dioxus screens (web + macOS, Blitz primary, DOM fallback), plus J16/J17 record opens for at least one record per family (journal, invoice, payment, bank statement) in both full-page and drawer presentations. Remaining record kinds follow in `-04` correctness sweeps; `-02` proves the pattern, not all 62 kinds.
- Data round trips: sign-in → return destination (J01/J02); role choice → holding workspace (J03–J05); invoice list → invoice record → save expense/sales blank form submit → list re-read (J10/J19/J20); journal list → journal record (J09). Each round trip must work against the real Holding upstream on an isolated dev port, never the active gateway.
- Allowed/denied: authorized holding Finance user allowed (sees only that holding); signed-out redirected to sign-in with sanitized return; wrong-holding or unauthorized role denied with no Finance data leaked; missing record/section shows not-found and writes nothing; list load failure shows error and writes nothing.

### `-03` Open in ERPX (Shell integration)

- Surfaces: J06 shell replaced by the shared Shell host; J07 Finance home as role-allowed start page (Tiles + Inbox deep link); J22 drawer resolution inside Shell windows; J12 group-edition source-journal deep link (J18) opened from Shell.
- Data round trips: Shell launch with selected company/branch/role context → Finance home → open invoice/payment record in a detached window → mutate (e.g. payment correction via `payment-correction` controls) → close and reopen from Shell Inbox shows persisted state; window context switches do not leak company/branch/role across windows.
- Allowed/denied: only role-allowed start pages offered; a role without Finance entitlement gets no Finance tile/link and direct deep link denies without data; revoked/expired grant denies even with a stale Shell cache (trust freshness per P03-CAT).

### `-04` Verify correctness

- Surfaces: complete J16/J17 record-kind matrix (all 62 accounting `records/<kind>` pairs + cash/document records), every list in J08/J11/J13/J14/J18, J15 hotel/restaurant homes, J21 sales settings, keyboard/screen-reader/reduced-motion/empty/error/offline states at narrow/medium/wide widths (GOAL.md P05 evidence rule).
- Data round trips: for each record family, create/update via Dioxus, verify by independent re-read (SQL or legacy Next read of the same holding), verify denial leaves no partial write, verify replay of the same command (same idempotency key) creates no duplicate. Money fields round-trip in minor units with currency from `modules/finance/ui/src/components/money/currency-provider.tsx` semantics.
- Allowed/denied: matrix per journey — authorized role allowed; signed-out, wrong-holding, and (where presenters check `hasPermission`) under-privileged roles denied; denied cases assert both the refusal and the absence of data/write side effects.

### `-05` Submit for release review

- Surfaces: per-product readiness matrix row for Finance (install, N/N−1 upgrade, restore/data comparison), release notes, known issues, support instructions. No new screens; `-05` packages `-02`–`-04` evidence.
- Data round trips: rerun the `-04` round-trip suite on the release candidate binary against a restored backup; compare row counts/sums for journals, invoices, payments before/after upgrade.
- Allowed/denied: reviewer reruns one allowed and one denied case per family from §2 on the candidate; any gap keeps the task open. `-05` records readiness and approval status separately and never infers release authorization (GOAL.md P08 rule applied early).

## 4. Retained TypeScript consumers and retirement criteria

Retained TS that must keep working until Dioxus proves replacement, per GOAL.md ("Retire a legacy route only after proving its replacement"):

- `apps/finance/` (270 pages) and `modules/finance/ui/src/routes/` (265 pages) — the entire legacy Finance UI. Retire per journey, never wholesale.
- `platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/finance/` (48 screens) — server-rendered lists/records calling `@erpx/finance-server/public/finance`.
- `modules/finance/server/src/adapters/*.ts` (523 files) — TS adapters executing native-planned statements on the caller unit. `bun scripts/testing/ts-execution-kpi.ts` reports Finance `executeCommand: 0` and `bun scripts/testing/ts-sql-execution-audit.ts --check` reports `TS_SQL_EXECUTION_AUDIT:0` at discovery, so writers are already native-planned; the TS files remain as the execution transport and public API. Deleting them before Dioxus parity would break every presenter.
- Cross-owner consumers importing Finance (must keep working through `-05`): `modules/commerce/server/src/adapters/posting-setup.ts`, `commerce-goods-accounting.ts`, `sales-posting-setup` paths and `modules/commerce/ui/src/components/posting-setup-prerequisites.tsx`; `modules/organization/server/src/adapters/attachment-read.ts`; `modules/collaboration/server/src/adapters/messaging-attachment-purchases.ts` (and siblings); `modules/field-service/ui/src/lib/customer-preparation-command.ts`. Full importer list is reproducible by the §6 grep.

Retirement criteria (all required per journey before its Next route/presenter may be deleted):

1. Dioxus replacement passes the §3 round trip for that journey on the same holding data, including allowed, denied (signed-out/wrong-holding/under-privileged) and not-found/error cases.
2. Deep links preserved: legacy `/holdings/[holdingSlug]/finance/...` URLs (including `@record` drawer and `[recordSection]` forms) resolve in Dioxus or redirect without data loss.
3. At least one independent re-read (legacy Next or SQL) confirms Dioxus writes; fixture/screenshot evidence alone never retires a route.
4. No remaining importer of the specific TS symbol (grep evidence attached); shared symbols retire only when their last consumer retires.
5. `bun run typecheck`, `bun run structure:check` and the Finance audit (`TS_SQL_EXECUTION_AUDIT:0`, `executeCommand: 0`) still pass after deletion.

## 5. Entry criteria for `-02`, blockers and risks

Entry criteria (all must hold before `-02` dispatch):

- [ ] **P04-READY gate (GOAL.md P04 row):** reviewed P04-READY evidence exists before dispatching product implementation. In the queue, `P04-READY` ("Certify the shared base for per-app teams") is still `planned`, as are `P04-LOGIN`, `P04-SHELL` and `P04-LOCAL`. `-02` must not start until P04-READY is reviewed and closed; this scope doc (`-01`) is the only Finance task allowed before the gate.
- [ ] First-administrator bootstrap, branch/organization login, offline expiry, role-specific Tiles/Inbox, deep links and isolated window contexts verified under P04 (GOAL.md P04 row); macOS Local, Server and free LAN modes exercised.
- [ ] P03 runtime proven for the Shell host Finance will open in (gateway auth/denial/replay/logout, signed install/trust, Blitz + DOM fallback) per [p03.md](p03.md); open P03 items there remain blockers for `-03` even if `-02` standalone proceeds.
- [ ] Live Finance read mount verified (see §2 gap): reviewer confirms how presenters' `@erpx/finance-server/public/finance` calls resolve in the running dev gateway (port 3100) before Dioxus clients are pointed anywhere.
- [ ] Finer denied-role matrix derived from presenter `requireWorkContext`/`hasPermission` sites and recorded; the uniform intent permission alone is insufficient for `-04`.

Blockers at discovery: P04-READY `planned` (hard gate); no `products/finance` assembly entry; no Finance Dioxus crate/screen exists yet.

Risks:

- **Scale.** 274 intent rows / 265 UI route pages / 62 record kinds invite a big-bang rewrite. Mitigate by journey-at-a-time retirement (§4); `-02` proves one record per family.
- **Uniform-permission trap.** Treating the CSV's single permission as the real policy would under-test denials. Mitigate via the presenter-derived matrix above.
- **Money correctness.** FX, minor-unit rounding and currency-provider behavior span `modules/finance/server` Rust kinds and UI money components; a display-only Dioxus port that reformats amounts will corrupt round trips. `-04` must assert minor-unit equality.
- **Drawer/section deep links.** `@record` parallel routes and `[recordSection]` segments are load-bearing URLs; losing them breaks bookmarks and cross-app links even if screens look identical.

## 6. Evidence commands

Rerun from the repository root to confirm today's claims. Bun is at `~/.bun/bin/bun` (1.4.3).

```bash
# Queue state: P04-READY and P05-FINANCE-01..05 all planned; baseline/branch
python3 -c "import json; q=json.load(open('docs/status/foundation/queue.json')); print(q['branch'], q['baseline']); [print(t) for t in q['tasks'] if t['id']=='P04-READY' or t['id'].startswith('P05-FINANCE')]"
git rev-parse --short HEAD && git branch --show-current

# Intent inventory: 274 rows; family split 199 record-open / 52 list / 10 home / 8 entry / 2 create / 3 other
wc -l docs/status/foundation/intents/finance.csv
python3 -c "import csv,collections; rows=list(csv.DictReader(open('docs/status/foundation/intents/finance.csv'))); print(len(rows)); print(collections.Counter('list' if r['intent'].startswith('List ') else 'record' if 'record' in r['intent'] else 'other' for r in rows))"

# Route/presenter/server counts: 270 app pages, 265 UI routes, 48 presenters, 523 TS + 615 RS server files
find apps/finance/src/app -name 'page.tsx' | wc -l
find modules/finance/ui/src/routes -name 'page.tsx' | wc -l
find "platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/finance" -name 'screen.tsx' | wc -l
find modules/finance/server/src -name '*.ts' | wc -l; find modules/finance/server/src -name '*.rs' | wc -l
ls products/   # no finance/ entry

# Native execution state: executeCommand 0; strict audit 0
bun scripts/testing/ts-execution-kpi.ts
bun scripts/testing/ts-sql-execution-audit.ts --check

# Cross-owner TS consumers of Finance (non-Finance importers)
grep -rl "@erpx/finance-server\|@erpx/finance-ui" --include="*.ts" --include="*.tsx" modules apps platform products | grep -v node_modules | grep -v "/finance/"

# Spot-check the J07/J10 wiring claimed in §1-2
cat "modules/finance/ui/src/routes/holdings/[holdingSlug]/finance/page.tsx"
cat "modules/finance/ui/src/routes/holdings/[holdingSlug]/finance/documents/invoices/page.tsx"
head -25 "platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/finance/invoices/screen.tsx"
```

Expected results at discovery HEAD `032d25f17f`: queue lines show `P04-READY` and all five `P05-FINANCE-*` tasks `planned` on branch `codex/erpx-dioxus-foundation`; intent count 274; route counts 270/265/48; server counts 523/615; KPI row `finance ... 0 0` for `executeCommand`; audit prints `TS_SQL_EXECUTION_AUDIT:0`; importer grep lists commerce/organization/collaboration/field-service files; `ls products/` has no `finance` entry. Any mismatch falsifies the corresponding claim in this document and must be reconciled before `-02`.

## 7. Release review submission (P05-FINANCE-05)

Refreshed from live code for `P05-FINANCE-05` ("Submit for release review"). This section replaces the stale pattern-slice text that previously stood here (read-only 4-method port, 26 tests, `FinanceHome`-only wiring); the earlier sections of this document, including the §5 entry-criteria checkboxes and the dated lead acceptance update after this section, are unchanged and are not re-judged here. Evidence below is against the working tree at HEAD `6777bc0fd5` plus the uncommitted changes present in `products/finance/ui/`, `apps/launcher/src/finance.rs` and `platform/ui/src/foundation.rs` at inspection time (the `platform/ui` dirty diff touches the POS panel; the Finance panel itself is unchanged from HEAD). Submission for review is not certification and not release authorization (see §3 `-05`): anything marked unproven below must be treated as unproven by the reviewer.

### Live surface in the finance crate

`FinancePort` (`products/finance/ui/src/port.rs`, 4,202 lines) now declares 25 methods. `HttpFinancePort` implements all 25; the trait defaults return `Unavailable` and exist only for non-HTTP connections.

| Group | Methods |
| --- | --- |
| Reads and access (16) | `access`, `list_invoices`, `get_invoice`, `get_invoice_detail`, `list_journals`, `get_journal`, `get_journal_detail`, `list_charts`, `list_periods`, `list_accounts`, `list_bank_transactions`, `get_bank_match`, `list_refunds`, `get_refund_detail`, `list_payments`, `get_payment_detail` |
| Writes (9, all `POST` with `expectedVersion` where the server is versioned, plus a deterministic `idempotency-key`) | `void_invoice`, `create_journal`, `edit_journal`, `reverse_journal`, `post_journal`, `reconcile_bank`, `approve_refund`, `approve_payment`, `release_payment` |

Screens exported from `products/finance/ui/src/lib.rs` (`products/finance/ui/src/screens.rs`, 8,060 lines): `FinanceHome`, `InvoiceList`, `InvoiceRecord`, `JournalList`, `JournalCreate`, `JournalRecord`, `BankReconciliation`, `RefundList`, `RefundRecord`, `PaymentList`, `PaymentRecord`, and the tabbed root `FinanceApp` (`FinanceTab::ALL`, 7 tabs: Home, Invoices, Journals, New journal, Bank reconciliation, Payments, Refunds). Embedded sub-views reached from those screens: invoice void (`InvoiceVoidView`), journal create/correction/post/reversal (`JournalCreateView`, `JournalCorrectionView`, `JournalPostView`, `JournalReversalView`), bank reconciliation form (`BankReconcileView`, also embedded in `FinanceHome`), refund approval (`RefundApproveView`), payment approve/release (`PaymentDecisionView`). The stylesheet is `products/finance/ui/src/finance.css` (62 lines, tokenized `--ui-*` variables, focus-visible outlines, a `prefers-reduced-motion` guard and a 640px breakpoint).

### Test evidence executed in this lane

Command (Foundation container, Docker context `colima-erpx-foundation`, `ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1`, service `workspace` in `/workspace/erpx`, `ERPX_BUN_BIN=/usr/local/bin/bun`, `CARGO_BUILD_JOBS=1`; no Cargo ran on the host):

```text
DOCKER_CONTEXT=colima-erpx-foundation ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1 docker-compose -f .devcontainer/foundation/compose.yaml exec -T workspace sh -c 'cd /workspace/erpx && export ERPX_BUN_BIN=/usr/local/bin/bun CARGO_BUILD_JOBS=1 && cargo test --locked -p erpx-finance-product-ui --test screen_tests'
```

Verbatim result (69 tests run; 68 `ok` lines omitted here, failure block verbatim):

```text
running 69 tests
test merge_pages_dedupe_by_id ... FAILED

failures:

---- merge_pages_dedupe_by_id stdout ----

thread 'merge_pages_dedupe_by_id' (287246) panicked at products/finance/ui/tests/screen_tests.rs:2145:5:
assertion `left == right` failed
  left: 1
 right: 2
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace


failures:
    merge_pages_dedupe_by_id

test result: FAILED. 68 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

error: test failed, to rerun pass `-p erpx-finance-product-ui --test screen_tests`
```

The single failure is a contract contradiction in the working tree, not a live-server result: `merge_pages_dedupe_by_id` calls `merge_invoices(&[a], &[b], &[a, b])` and expects length 2 with `merged[1].id == "inv2"`, while `merge_invoices` (`screens.rs:119`) seeds `seen` from the first two arguments but returns only the second argument plus unseen incoming items (length 1 here). The `screens.rs` unit test `page_merge_dedupes_by_id` expects exactly that current semantics (`[a, b]`, `[c]`, `[b, d, d]` → `[c, d]`), and both list callers store the merge result as the “more items” tail while rendering the first page separately (`InvoiceList` `screens.rs:5755`, `JournalList` `screens.rs:6011`). One of the two tests encodes the wrong contract; this lane edits no code and does not adjudicate it.

Static counts in the same working tree (counted, not re-run in this lane): 74 `#[test]` functions in `port.rs` unit tests (`detail_tests`), 38 in `screens.rs` unit tests (`review_tests`), 69 in `tests/screen_tests.rs`, and 2 in `apps/launcher/src/finance.rs`. The integration file uses in-process recording transports (`Rec`, `Seq`, `PostRec`) and `Mock`/`SummaryOnly` ports; there is no rendered-DOM test harness anywhere in the crate (no `VirtualDom`/test-renderer usage), so screen behaviour is proven only through pure helpers and port-level tests.

### Standalone wiring as it exists now (`apps/launcher`)

`apps/launcher/src/main.rs:232` routes `Product::Finance` to `finance::FinanceStandalone`. `FinanceStandalone` (`apps/launcher/src/finance.rs`) builds one `HttpFinancePort` from `select::stand("FINANCE")` (base URL, holding slug, cookie/host headers) plus `select::context("FINANCE")` when present, over `erpx_ui::live_transport()`, and offers 12 screens: Home (`FinanceHome`), Invoices, Invoice, Journals, New journal (`JournalCreate`), Journal, Bank reconciliation, Payments, Payment, Refunds, Refund, and Finance app (`FinanceApp`). The four record screens open by typed lookup (non-blank text of at most 100 characters, Enter or button) rather than by list-row selection; the lists themselves also pick records inline. At HEAD the launcher mounted `FinanceHome` only; the 12-screen standalone is the uncommitted working-tree change.

### Shell wiring as it exists now (`platform/ui`)

`live_finance_port()` (`platform/ui/src/foundation.rs:2824`) builds the same `HttpFinancePort` from the live Shell config/context. `finance_active()` requires the `finance` area plus a server section or tile entitlement, and `FinancePanel` is mounted only when that gate holds (`foundation.rs:5199`). The panel stacks `FinanceHome` (now four first-page tiles — invoices, journals, refunds, payments — plus the embedded `BankReconcileView`), `InvoiceList` (inline record detail and void view on pick), and `JournalList` (inline `JournalCreateView`, plus record detail with correction/post/reversal views on pick), and additionally renders a deep-link record when `finance_record()` parses an Inbox row href of exactly `/finance/invoices/{id}` or `/finance/journals/{id}` whose id matches the row `source_id` (`InvoiceRecord`/`JournalRecord`).

Not reachable in the Shell today: the `JournalCreate` wrapper (its view is embedded in `JournalList`), the `BankReconciliation` wrapper (its view is embedded in `FinanceHome`), `PaymentList`/`PaymentRecord`, `RefundList`/`RefundRecord`, and the `FinanceApp` tab root. Shell reachability is therefore narrower than standalone reachability; neither is proven by a rendered run in this lane.

### Journey-to-evidence table (§2 journeys J01–J22)

Verdicts: **Covered (slice)** means the port method and screen exist and recording-transport/mock tests prove request shape, parsing and found/not-found/malformed/denied/transport states at port/helper level. **Partial** means a named sub-surface exists but the journey as inventoried is mostly absent or host wiring sits outside this crate. **Absent remainder** means no port kind or screen exists in this crate.

| Journey | Verdict | Port method / screen | Evidence or remainder |
| --- | --- | --- | --- |
| J01 sign-in form | Absent remainder | none; denial text only in `fail_block` | 401 → `Unauthorized` sign-in block proven (`http_unauthorized_maps_to_error`); no form, return-path sanitization or session flow in this crate |
| J02 continue after sign-in | Absent remainder | none | no route/screen |
| J03 product-entry chooser | Absent remainder | none in this crate | product selection lives in the launcher/Shell hosts, not in a finance screen |
| J04 launch workspace | Absent remainder | none in this crate | launcher `root()` routing exists host-side; no launch/recovery screen here |
| J05 choose work role | Absent remainder | context headers only | company/assignment/branch/department sent by the port (`http_list_invoices_request_shape`); no role-choice UI |
| J06 app shell | Partial | host Shell only | `FinancePanel` in `platform/ui` gated by `finance_active()`; not a finance-crate screen, and window-context isolation is unproven |
| J07 Finance home | Partial | `FinanceHome` tiles from invoice/journal/refund/payment first pages, plus embedded bank reconciliation | first-page parsing proven by `http_list_invoices_parse_page`, `http_list_journals_parse_page`, `http_list_refunds_request_shape_and_parse`, `http_list_payments_request_shape_and_parse`; legacy destination-index links absent; tile rendering has no direct test |
| J08 Today home/lists | Absent remainder | none | no port kind/screen |
| J09 accounting home; journals list+record; ledger | Partial | `list_journals`/`get_journal_detail`; `JournalList`/`JournalRecord`, plus create/correct/post/reverse sub-views | journal read/write shape proven (`http_create_journal_posts_exact_shape`, `http_edit_journal_posts_exact_shape`, `http_post_journal_posts_exact_shape`, `http_reverse_journal_posts_exact_shape` and matching rejection tests); accounting home and ledger absent |
| J10 documents lists/records | Partial | `list_invoices`/`get_invoice_detail`; `InvoiceList`/`InvoiceRecord`, plus void sub-view | single-invoice read now uses `GET /invoices/{id}/workspace` (`http_get_invoice_found_by_id_workspace`, `http_get_invoice_detail_by_id_workspace`); void proven by `http_void_invoice_posts_exact_shape`; expenses, sales, payable, receivable, due drafts, contracts absent |
| J11 cash lists/records | Partial | payments, refunds and bank: `list_payments`/`get_payment_detail`, `list_refunds`/`get_refund_detail`, `list_bank_transactions`/`get_bank_match`; screens `PaymentList`/`PaymentRecord`, `RefundList`/`RefundRecord`, `BankReconciliation` | approve/release payment, approve refund and reconcile proven at shape level (`http_approve_payment_posts_exact_shape`, `http_release_payment_posts_exact_shape`, `http_approve_refund_posts_exact_shape`, `http_reconcile_bank_posts_exact_shape`); payment/refund reached only standalone, not Shell; supplier batches and collections absent |
| J12 reports | Absent remainder | none | no port kind/screen |
| J13 setup | Absent remainder | none | no port kind/screen (`list_charts`/`list_periods`/`list_accounts` exist only as journal-form reference data) |
| J14 tax | Absent remainder | none | no port kind/screen |
| J15 hotel/restaurant accounting | Absent remainder | none | no port kind/screen |
| J16 accounting record family (62 kinds) | Partial (1 kind) | journal record only (`get_journal_detail`) | full journal lifecycle in the slice (create, correction, post, reversal); the other record kinds have no port kind/screen |
| J17 cash/documents record family | Partial (few kinds) | invoice, payment, refund and bank-transaction records | void/approve/release/reconcile in the slice; expense, receipt, collection and other kinds absent |
| J18 accounting operations lists | Absent remainder | none | no book-adjustment/close/engine/instrument/asset port kind or screen (journal post is not a period close) |
| J19 blank new expense form | Absent remainder | none | no expense form/screen; `JournalCreate` is a manual journal, not an expense |
| J20 blank new sales form | Absent remainder | none | no sales form/screen; invoice void is not sales creation |
| J21 sales settings | Absent remainder | none | no port kind/screen |
| J22 unmatched `@record` drawer | Partial (invoice/journal href only) | standalone typed lookup screens; Shell `finance_record()` href parsing | no `@record` parallel-route resolution and no `recordSection` handling; Shell accepts only 3-part `/finance/invoices/{id}` and `/finance/journals/{id}` hrefs with matching `source_id`, and has no payment/refund/bank deep link |

### Allowed and denied roles

Client access is parsed exactly from the response envelope `context.permissions` (`finance.read`, `finance.write`, `finance.approve`, `finance.pay`, plus `role`) into `Access`; `can_write()` is `write`, `can_approve()` is `write && approve`, and `can_pay()` is `write && pay`. Screen helpers gate each mutation on that access and explain refusals (`can_void`/`void_note`, `can_correct`, `can_post`, `can_reverse`, `can_reconcile`, `can_approve_refund`, `can_approve_payment`, `can_release_payment`, `create_perm_note`), and the port re-validates locally before any transport call (empty id, `expectedVersion < 1`, malformed idempotency key, bad date/currency/FX, unbalanced or single-sided journal lines), with tests asserting zero recorded calls for those rejections.

Status mapping is no longer conflated: 401 → `Unauthorized` (sign-in-required block, retryable), 403 → `Forbidden(server message)` (shown verbatim, not retryable; `forbidden_shows_server_denial_not_sign_in`, `void_denied_surfaces_as_forbidden`, `http_post_denied_surfaces_as_forbidden`), generic 404 → `NotFound` error, code-specific `*_NOT_FOUND` → `Ok(None)` not-found block, 400/422 → `Invalid`, transport failure and other 5xx → `Unavailable` (retryable).

Unproven: no test exercises a live signed-in, signed-out, wrong-holding or under-privileged role against the real gateway, so holding isolation, expiry/revocation, Shell-cache denial and the finer viewer/preparer/approver splits are unproven live for this slice; envelope parsing is proven only against fixtures. A read-only user may still be shown write controls and is then rejected server-side (fail closed, recorded in the acceptance update after this section); helper-level gating is proven, rendered control state is not.

### Data round-trip statement

Proven by the recording transports (`Rec`/`Seq`/`PostRec` in `screen_tests.rs`, `Fake` in `port.rs` unit tests) and mock ports: holding-scoped URLs under `/api/v1/holdings/{slug}/finance/...` with escaped ids/cursors and context headers replacing stale caller headers; exact `POST` bodies and `idempotency-key`/`content-type` headers for void, journal create/edit/reverse/post, bank reconcile, refund approve and payment approve/release; strict response parsing that rejects malformed envelopes and id/status/version mismatches on reads and write replies as `Unavailable`; minor-unit integrity end to end at helper level (`parse_minor` accepts at most two decimal places, `money` formats grouped minor units, FX rates parse to exact micros with at most six decimal places, journal validation requires debit = credit with exactly one side per line); cursor pagination (merge-by-id dedupe is contested by the failing test in the evidence block above); and `confirm_*` helpers that accept a write receipt only on an exact server re-read match (create, correction, reversal, post, reconcile, refund approve, payment decision).

Not proven and requiring live proof: every read and every write against the real gateway and PostgreSQL. No live server is exercised by this crate's tests; fixtures were authored to the field names the port expects and cross-checked against server code by reading, not by a live call. Server-side holding/company scoping of returned rows, money equality against real rows, re-read-after-write against the database, denial-leaves-no-partial-write, and idempotent replay (same key submitted twice) are all unproven live — only single-request shape, key determinism and local pre-validation are proven. Any `-04` round-trip claim for mutations therefore remains open until a live run exists.

### Known gaps affecting journeys

- **Failing merge-contract test (current working tree).** `merge_pages_dedupe_by_id` fails as recorded above and contradicts `page_merge_dedupes_by_id` plus both list callers. The suite is not green until the owning lane adjudicates whether `merge_invoices`/`merge_journals` return the accumulated tail only (current code) or the full deduped union (integration expectation).
- **Secondary-book journal list/detail mismatch (still live).** `read_journal_detail` refuses secondary-book lineage as `404 JOURNAL_NOT_FOUND` (`modules/finance/server/src/adapters/postgres_journal_detail.rs`, the `finance_book_postings.secondary_journal_id` / approved secondary book-rule check), while the journal list feed is not bound by that fence. A secondary-book journal can appear in `JournalList` yet open as "Journal not found": the port maps exactly `404` + `JOURNAL_NOT_FOUND` to `Ok(None)`, indistinguishable from a truly missing record (`http_get_journal_not_found_code_is_none` vs `http_get_journal_generic_404_is_error`).
- **Empty-id inconsistency (minor, client).** `InvoiceRecord`/`JournalRecord`/`RefundRecord`/`PaymentRecord` short-circuit an empty id to `Ok(None)` (not-found block), while the port's `get_*("")` returns `Invalid` without a transport call. Both are safe (no write, no data), but the same input yields different states depending on entry point.
- **Shell reachability gap.** Payments, refunds, the `FinanceApp` tabs and the standalone record wrappers are unreachable in the Shell (see Shell wiring above), and neither host wiring has rendered evidence in this lane.
- **Drawer deep links absent.** No `@record` parallel-route resolution and no `recordSection` handling exist in the Dioxus slice; Shell deep links cover invoice/journal hrefs only.

Superseded since the stale text: the missing single-invoice read is closed at port level — `get_invoice`/`get_invoice_detail` now read `GET /invoices/{id}/workspace` (route present in `platform/composition/src/finance_journal_detail_http.rs`) instead of walking list pages — and the 401/403 conflation is closed at port/helper level (`Forbidden` is distinct from `Unauthorized`). The former pagination-loop and page-walk receipts no longer describe the code.

### Recommendation: go / no-go for release review

**NO-GO for release-review sign-off of the current working tree; NO-GO for release of the Finance product, for route retirement, or for any certification claim.**

The expanded slice otherwise shows a repeatable, write-capable pattern — holding-scoped list + record for invoices, journals, payments and refunds, bank match/reconcile, and journal create/correct/post/reverse, invoice void, refund approval and payment approve/release, each with found/not-found/malformed/denied/transport and stale-version states at port/helper level (68 of 69 `screen_tests` passing). That pattern is reviewable as evidence, but the suite is not green, so it cannot be signed off as-is.

Blockers that keep Finance itself out of release and keep every legacy Finance route retained:

1. Suite not green: `merge_pages_dedupe_by_id` fails (68 passed, 1 failed) on a contract that contradicts the `screens.rs` unit test and both list callers; the owning lane must adjudicate the merge contract and rerun to green before sign-off.
2. No live data round trip: zero tests against the real gateway/PostgreSQL for reads or writes; fixture field names unproven live; no re-read-after-write, replay or denial-atomicity proof exists.
3. No rendered-DOM evidence: no screen is rendered in any test in this crate, so layout, focus, keyboard, reduced-motion behaviour and control enabled/disabled state are unproven as rendered.
4. Coverage remains partial against §2: J09–J11, J16 and J17 are slice-covered only, J06/J07/J22 partial, and J01–J05, J08, J12–J15 and J18–J21 are absent remainders.
5. Shell reachability is incomplete (payments/refunds/`FinanceApp` unreachable in Shell) and standalone/Shell have no rendered run in this lane.
6. The secondary-book list/detail denial mismatch and the absence of `@record`/`recordSection` deep links remain live.

Reviewer next action: first adjudicate the merge contract so `screen_tests` reruns green, then run one allowed and one denied live case per family per the `-05` rule in §3 against a restored candidate holding, including at least one live write with independent re-read (journal create → detail, invoice void, bank reconcile, refund approve, payment approve/release) before any readiness status changes. Until blockers 1–5 close, no Finance journey may be retired per §4.

### Verification evidence refresh (2026-12-18, docs-only, executed evidence only)

This refresh was produced docs-only: this lane ran no Cargo, Docker or build (shared build lock untouched) and edited only this file. Every count below is quoted from an executed fleet log under `.scratch/dev/managed-fleet/logs/` (each cited lane also has a receipt under `.scratch/dev/managed-fleet/receipts/`; receipts record session exit only and are not used as test verdicts). No count was invented or extrapolated. Where no executed evidence exists, the leg is **PENDING** with the exact missing lane or command. Local HEAD at refresh is `ea1a7b2ab5519ed4f0b97e9d397df464dd65b840` (`codex/erpx-dioxus-foundation`), verified identical to `refs/heads/codex/erpx-dioxus-foundation` on `origin` by `git ls-remote`; the working tree carries uncommitted changes in `products/finance/ui/src/{lib,port,screens}.rs` and `platform/ui/src/foundation.rs` from other lanes, so pushed-state claims below are taken from `git show HEAD:` / `git log`, not from the working tree. Queue state re-read at refresh (unchanged from §7): `P05-FINANCE-01` done, `P05-FINANCE-02` review, `P05-FINANCE-03` review, `P05-FINANCE-04` done, `P05-FINANCE-05` review. Container form for every cited run: Docker context `colima-erpx-foundation`, key `checkout-arch-rust1.99.1`, `docker-compose -f .devcontainer/foundation/compose.yaml exec -T workspace` in `/workspace/erpx`, `ERPX_BUN_BIN=/usr/local/bin/bun`, `CARGO_BUILD_JOBS=1`.

| Leg | Verdict | Executed evidence (cite) |
| --- | --- | --- |
| Screen tests (`screen_tests`) | **NOT GREEN (latest executed)** | 108 passed, 2 failed — `IMPL-FINANCE-JOURNEY-54.log` (2026-12-18 15:13), same 108/2 in `IMPL-FINANCE-JOURNEY-53.log`. Failures: `adjustment_tab_round_trips` and `due_tab_round_trips` assert `FinanceTab::ALL.len() == 10` while HEAD has 12 tabs (`products/finance/ui/tests/screen_tests.rs:3681,4270` at HEAD; `FinanceTab::ALL` is 12 at `screens.rs:15251` at HEAD). Prior green 110 passed, 0 failed in `IMPL-FINANCE-JOURNEY4-39.log` is superseded by the later tab growth. This supersedes §7's 68/69 `merge_pages_dedupe_by_id` blocker above: that merge contract is resolved (`REV2-FINANCE-25.log`: 69 passed, 0 failed, tail semantics agreed), and the tab-count assertions are the current screen blocker. |
| Rendered tests (`rendered_tests`) | GREEN (executed) | 22 passed, 0 failed — `IMPL-FINANCE-JOURNEY-54.log`, `IMPL-FINANCE-JOURNEY-53.log`. `products/finance/ui/tests/rendered_tests.rs` exists at HEAD with 22 `#[test]` functions, so §7's "no rendered-DOM harness" sentence above no longer describes live code. `IMPL-FINANCE-DOM-19.log` itself produced no counts (lock-blocked); the greens above are from the later suite runs. |
| Lib unit tests (`erpx-finance-product-ui` src) | GREEN (executed, latest) | 160 passed, 0 failed — `IMPL-FINANCE-JOURNEY-54.log` (152 passed in `IMPL-FINANCE-JOURNEY-53.log`, +8 dimension tests in -54). |
| Live HTTP tests (`live_http_tests`, loopback test server — not PostgreSQL) | GREEN (executed) | 3 passed, 0 failed — `IMPL-FINANCE-JOURNEY-54.log`, `IMPL-FINANCE-JOURNEY-53.log`. `IMPL-FINANCE-LIVE-20.log` alone never confirmed a result (repeatedly lock-blocked); the counts above are from later full-suite runs driving the real `HttpFinancePort` over loopback sockets against a stateful test HTTP server. This is not live-gateway or PostgreSQL proof. |
| Full crate (`erpx-finance-product-ui`) | **NOT GREEN (latest executed)** | Latest run sums, from its own per-binary counts in `IMPL-FINANCE-JOURNEY-54.log` (`cargo test -p erpx-finance-product-ui`, container, detached-build pattern): lib 160 + rendered 22 + live_http 3 + screen 108 passed = 293 passed, with the 2 screen failures above. LOG `IMPL-FINANCE-JOURNEY-57.log` is a stub with no counts and no receipt verdict. Earlier full greens (`IMPL-FINANCE-JOURNEY2-32.log`: 237 passed, 0 failed; `IMPL-FINANCE-JOURNEY4-39.log`: exited 0, screen 110/0) predate the 12-tab growth and do not describe HEAD. |
| Live PostgreSQL round-trip (`finance_live_round_trip_postgres`) | **PENDING** | Registered at HEAD (`platform/composition/Cargo.toml:950`, `required-features = ["existing-business"]`; test `finance_live_journal_create_re_read_replay_and_denied_role` in `tests/integration/finance/rust-finance-live-round-trip-postgres.test.rs`), but no executed run exists in any fleet log: `IMPL-FINANCE-LIVE-32.log` only rustfmt-checked the file and its `cargo check -p erpx-platform-composition --test finance_live_round_trip_postgres` exited 101 because the target was then unregistered, so the test body was not type-checked in that lane, and no later log records running it. Missing command (lead/next lane, container form above): `cargo test --locked -p erpx-platform-composition --features existing-business --test finance_live_round_trip_postgres` with `ERPX_TEST_ADMIN_URL` reachable from the container; expected journal create (201) → independent reviewer re-read → Postgres row/line check → same-key replay unchanged → revoked `finance.write` returns 403 with nothing persisted. |
| Finance server suite (`erpx-finance-server`) | **PENDING at latest HEAD** | Historical executed green: `IMPL-FINANCE-TRIAGE-01.log` — `--lib` 1428 passed, 0 failed, EXIT:0 at `6777bc0fd5` (with one then-uncommitted intercompany expectation edit noted in that log); `VERIFY-FINANCE-RECOUNT-01.log` at `190c793655` — 1427 passed, 1 failed unlocked (`--locked` then impossible: lock drift). Those do not describe HEAD: latest attempts `VFYS-FINANCE-SRV-53.log` (`cargo test --locked -p erpx-finance-server --tests`, HEAD `5269c9885a`) ran 0 tests, exit 101 on compile errors in `erpx-identity-access-server` then `erpx-collaboration-server`; `FIX-SRV-FINANCE-52.log` (`--lib`) stayed lock-queued with no counts, and its changes landed as `690fc3a8aa` with no completed rerun after it. Missing command: rerun `cargo test --locked -p erpx-finance-server --lib` (then `--tests` for the Postgres-gated targets with `ERPX_TEST_ADMIN_URL` set) to completion in the container form above. |
| Shell parity wiring (`platform/ui/src/foundation.rs` at pushed HEAD) | WIRED 16/17 at HEAD (source-verified, executed Shell tests pending below) | `FinanceScreen` enum at HEAD (`foundation.rs:2861`) has 16 variants: Home, Invoices, Invoice, Journals, NewJournal, Journal, Bank, Payments, Payment, Refunds, Refund, Books, DueDrafts, BookAdjustments, Accruals, App — mounted one-at-a-time by `FinancePanel` (HEAD `:2974`), gated by `finance_active` (HEAD `:415`: `finance` area plus a server `finance` section or tile) and built on `live_finance_port()` (HEAD `:2824`). The crate at HEAD exports 17 screen components (`products/finance/ui/src/lib.rs` at HEAD, excluding `FinanceTab`/`finance_tab`); the one not referenced in `foundation.rs` at HEAD or in the worktree is `YearClosings`. Deep links remain narrow: `finance_record()` (HEAD `:614`) accepts only 3-part `/finance/invoices/{id}` or `/finance/journals/{id}` hrefs whose id matches `source_id` — no payment/refund/bank/year-closing link, no `@record` parallel-route or `recordSection` handling. The 16-variant panel was pushed in `5081680d73` (2026-12-18 13:21, "shell: wire 19 legal product screens into foundation"; the enum is absent at its parent), superseding §7's "Shell mounts Home + InvoiceList + JournalList only; payments/refunds/`FinanceApp` unreachable" blocker as a mounted-surface claim — reachability in a rendered Shell run is still unproven (see below). `IMPL-SHELL-FINANCE-08.log` counted 16/16 against the then-current crate; `IMPL-SHELL-FINANCE-11.log` counted 13 earlier that day. |
| Shell `erpx-ui` tests (`finance_active`, `finance_record`, `finance_id`) | **PENDING** | Tests exist at HEAD (`finance_active_requires_the_finance_area_and_an_entitlement` HEAD `:10644`, `finance_active_holds_for_a_permission_tile_without_a_server_section` HEAD `:10655`, `finance_record_reads_href_destination_only` HEAD `:11225`), but no executed green run was found: `IMPL-SHELL-FINANCE-08.log` — `cargo test --locked -p erpx-ui` lock-blocked, stopped with no counts; `IMPL-SHELL-FINANCE-11.log` — never reached `erpx-ui`, blocked by a support-crate compile error at HEAD then. Missing command: rerun `cargo test --locked -p erpx-ui` in the container form above and record the finance tests by name. |
| Standalone launcher tests (`erpx-launcher`, finance module) | **PENDING** | No completed finance launcher test run in fleet logs: `IMPL-FINANCE-WIRE-09.log` — `cargo check` reported 0 errors in `finance.rs` but the crate failed on other lanes' files and its `screen_tests` build failed in other modules (0 finance tests ran); `IMPL-FINANCE-LINK-41.log` — check/test attempts blocked by legal/support WIP compile errors; `FIX-LAUNCHER-FINANCE-14.log` — own check lock-blocked (its clean-check evidence is two completed runs on an identical file from sibling lanes, not a first-party test run). Missing commands: `cargo check --locked -p erpx-launcher` and `cargo test --locked -p erpx-launcher screen_tests` in the container form above, reporting the finance module tests by name. |
| Live gateway allowed/denied + browser/renderer matrix | **PENDING** | No executed live-session evidence: no signed-in allowed, signed-out, wrong-holding, under-privileged or revoked-grant run against the real gateway for any Finance journey, and no Blitz/Web browser pass (viewport, keyboard/focus, reduced-motion, loading/empty/error/offline) — `rendered_tests` (22 passed above) proves test-renderer output only, and `live_http_tests` denied cases are loopback test-server level only. Missing lanes: (a) live Postgres/gateway round-trip per the `finance_live_round_trip_postgres` row, (b) signed-in browser pass on development Holding hosts per §6 recording allowed + denied outcomes per journey J01–J22, (c) renderer/browser matrix at narrow/medium/wide sizes. |
| Latest pushed family commit | `deb56e292c5c30d9f79d0ff602ca63a44b486520` | "finance ui: journey implementation [skip ci]" (2026-12-18 15:30:21 +0700, six files under `products/finance/ui/src/` + `tests/`), most recent `products/finance/ui` commit in `git log` under HEAD `ea1a7b2ab5` and an ancestor of `origin/codex/erpx-dioxus-foundation` (HEAD verified equal to origin at refresh). Supporting same-day commits: `0402b70446924c030c439f3635660bdff2d927b0` (14:36, finance ui) and `690fc3a8aab4b46ffc6f87616b14bdd266806482` (14:12, finance server review/gate fixes). HEAD itself (`ea1a7b2ab5`, forms ui) is not a finance commit; the Shell 16-variant wiring is pushed via `5081680d73` above. |

Supersession note: §7 above remains the record of the `6777bc0fd5` review (screen 68/69 with the merge-contract failure, no rendered harness, Shell stacking three screens). Three of its factual premises are now superseded by pushed code and later executed runs — the merge blocker is resolved (`REV2-FINANCE-25.log`), `rendered_tests` exists with executed greens (22 passed), and the Shell mounts 16 `FinanceScreen` variants at HEAD (`5081680d73`) — and this refresh records that supersession without rewriting the earlier text. The current blockers are different, not smaller: `screen_tests` is not green at the latest executed run (108 passed, 2 failed on the stale 10-tab assertions), the full crate is therefore not green at HEAD, `YearClosings` has no Shell variant, deep links still cover invoice/journal hrefs only, and no live PostgreSQL verdict, executed `erpx-ui` or launcher test run, live allowed/denied proof, or browser matrix exists in fleet logs.

**Updated recommendation: NO-GO for FINANCE certification, release, and §4 TypeScript retirement remains.** The executed evidence strengthens the review pack (lib 160, rendered 22 and live_http 3 green in the latest suite run; Shell wired 16/17 at pushed HEAD) but closes none of the live-evidence legs: the Postgres round-trip, finance-server suite at HEAD, `erpx-ui` finance tests, launcher tests, live allowed/denied proof, and browser matrix are all PENDING above with exact missing commands, and `screen_tests` must first be adjudicated to green (update the two `FinanceTab::ALL.len() == 10` assertions to the HEAD tab count of 12, then rerun `cargo test --locked -p erpx-finance-product-ui` in the container form above). GO only for submitting this refreshed pack to release review.

## 2026-12-17 lead acceptance update

REV-FINANCE-04 tokenized the stylesheet and added the reduced-motion guard (committed 3571ad297d34) and REV-FINANCE-05 independently passed every acceptance criterion: 88 unit + 28 integration passed, 0 failed (erpx-finance-product-ui, container, CARGO_BUILD_JOBS=2). P05-FINANCE-04 (Verify correctness) is done for the implemented slice. P05-FINANCE-05 stays in review. Design note: a read-only user still sees write buttons and is rejected on submit (server-authoritative, fail closed); client-side role hiding is a separate cross-cutting change. The 18 pre-existing server runtime failures remain tracked separately and are not covered by this UI acceptance.
