# P05-SUPPLY scope definition

The [queue](../queue.json) tracks `P05-SUPPLY-01` through `P05-SUPPLY-05`, all `planned` at the time of writing. This document defines the SUPPLY family for `P05-SUPPLY-01` only. It changes no code, queue state or Cargo file. The [P05 row](../../../../GOAL.md) in `GOAL.md` requires each family to trace real user journeys to legacy intent, test allowed and denied roles, and verify data round trips. A scaffold or screenshot alone cannot close a product.

Sources read for this definition: the delivery-sequence table in `GOAL.md`, the Foundation pointers and stream table in `docs/production-plan.md`, every `supply` row in `docs/status/foundation/intents/sales.csv`, `docs/status/foundation/delivery/p03.md` for style, and the current Next.js tree under `apps/supply/`, `products/supply/ui/`, `platform/workplace/` and `modules/inventory|procurement|quality|commerce/`.

Two source gaps are recorded up front because they bound what this scope can claim:

- There is no dedicated P05 section in `docs/production-plan.md`. That file is the Rust migration plan. Its Foundation section points to `GOAL.md` and the queue, and its stream table places `procurement` and `quality` in stream S05 with `sales`. The P05 five-task shape therefore comes from `GOAL.md` and the queue, not from a P05 chapter in the plan.
- There is no `contracts/next/` directory in this tree. `contracts/` holds only `contracts/modules/backend-modules.json`, `contracts/modules/ui-modules.json` and `contracts/plugins/`. Next.js behaviour for this family is therefore evidenced by the routes and presenters cited below, not by a contracts-next document. No BEHAVIOUR claim in this scope rests on a contracts-next file.

## 1. Family-to-owner mapping

The production-plan owner table maps three server owners to the `supply` group: `inventory` (5 workflows), `procurement` (5) and `quality` (4), each currently `0/5`, `0/5` and `0/4` verified. The product under delivery is `supply`: one Next app, one product UI package, and shared workplace presenters. The `commerce` owner is a retained dependency of this family, not part of the family boundary: the purchase-order list screen and the posting-setup page read and write through `@erpx/commerce-server`. Stream S04 in `docs/production-plan.md` groups `commerce`, `inventory` and `finance` for stock and accounting seams, while the owner table maps `inventory` to `supply`. Both statements are kept here; the seam order in S04 governs Commerce–Inventory–Finance transactions, and the product boundary for P05-SUPPLY remains the `supply` app and product below.

| Part | Path | Role today |
| --- | --- | --- |
| App (host) | `apps/supply/` (`@erpx/app-supply`) | Next host. App-owned entries re-export product or workplace payloads. Depends on `@erpx/product-supply-ui`, `@erpx/platform-workplace`, `@erpx/work-projection-server`, `@erpx/platform-contracts`. |
| Product UI | `products/supply/ui/` (`@erpx/product-supply-ui`) | Page assembly for every holding-scoped SUPPLY route, plus three native-transport helpers in `src/lib/`: `native-inventory-command.ts`, `native-stock-transit.ts`, `native-supply-posting-prerequisites.ts`. |
| Workplace presenters | `platform/workplace/src/routes/holdings/[holdingSlug]/` | Shared screens the product pages delegate to: `purchasing/orders/_screen.tsx`, `purchasing/suppliers/_screen.tsx`, `inventory-quality/products/_screen.tsx`, `inventory-quality/stock/_screen.tsx`, `inventory-quality/warehouses/_screen.tsx`, and `_presenters/` screens for procurement RFQs, supplier bills, quality, stock counts, stock transfers and stock transit. |
| Inventory owner | `modules/inventory/server/`, `modules/inventory/ui/` | Stock positions, products, warehouses, lots, movements, reorder policies, counts, transfers, transit, landed-cost reads. UI components include count/transfer editors, reorder console and transit console. |
| Procurement owner | `modules/procurement/server/`, `modules/procurement/ui/` (`@erpx/procurement-server`) | RFQs, purchase orders lifecycle, supplier bills and matching, supplier promises and batches. UI includes procurement editor, RFQ console, supplier-bill and supplier-promise consoles. |
| Quality owner | `modules/quality/server/`, `modules/quality/ui/` (`@erpx/quality-server`) | Quality records, inspection and cancellation. UI includes quality console, tool, draft boundary, purchase context and cancellation history. |
| Commerce (retained dependency) | `modules/commerce/server/`, `modules/commerce/ui/` (`@erpx/commerce-server`) | Purchase-order presentation (`commercePage`, `commercePermissions`), posting setup (`commercePostingSetup`) and purchase controls used by SUPPLY list and setup screens. Finance posting prerequisites are supplied through the product native helper above. |
| Rust crates | `modules/inventory/server/Cargo.toml`, `modules/procurement/server/Cargo.toml`, `modules/quality/server/Cargo.toml` | `erpx-server-inventory`, `erpx-server-procurement` and `erpx-server-quality` are registered in `platform/composition/src/module_assembly.rs`. The backend module contract in `contracts/modules/backend-modules.json` lists all three owners. `contracts/modules/ui-modules.json` lists no SUPPLY entry. |
| Intent map | `docs/status/foundation/intents/sales.csv` | Holds all 81 `supply` intent rows. No other file in `docs/status/foundation/intents/` has a `supply` owner: the directory holds `account.csv`, `finance.csv`, `it.csv`, `people.csv`, `pms.csv`, `pos.csv` and `sales.csv` only. |

App routes mirror product routes one-to-one. `apps/supply/src/app/holdings/[holdingSlug]/purchasing/page.tsx` re-exports `@erpx/product-supply-ui/routes/holdings/[holdingSlug]/purchasing/page`, and likewise for every nested list, detail, `[recordSection]` and `@record` parallel-route page. The only app-only page found is the stock register: `apps/supply/src/app/holdings/[holdingSlug]/inventory-quality/stock/register/page.tsx` re-exports `@erpx/inventory-ui/routes/.../stock/register/page` directly, with no product page behind it. There is no `apps/supply/src/app/api/` tree; SUPPLY has no app-route API handlers of its own.

## 2. User-journey inventory

Every journey below traces to a `supply` intent row in `docs/status/foundation/intents/sales.csv` and to a route file verified present in `apps/supply/` and `products/supply/ui/`. List-page delegations were read individually. Detail, section and `@record` pane pages were verified present for every row and read on samples (`purchasing/orders/[id]/page.tsx`, `inventory-quality/records/product/[id]/page.tsx`); both samples confirm the same pattern: the product page delegates to a workplace presenter and rejects any `[recordSection]` other than the served section with `notFound()`. Claims for unread detail bodies are limited to route existence and that sampled pattern.

All holding-scoped journeys share one intent permission: "signed-in member of the target holding authorised for supply, inventory and purchasing". The allow case is that the authorised member views the target holding's data. The deny case is that a signed-out or other-holding actor sees none of that data. The failure case is an error state with no partial data, or not-found without exposing the record. The intent map draws no finer role split inside the family; the one finer check found in code is noted on the supplier-bills journey. Entry journeys have their own permissions, stated per row.

| Journey | Intent source (`sales.csv`, owner `supply`) | Current Next implementation |
| --- | --- | --- |
| App shell and sign-in | Root layout shell; anonymous sign-in page | `apps/supply/src/app/layout.tsx` re-exports `@erpx/platform-workplace/routes/layout`; `apps/supply/src/app/login/page.tsx` re-exports `@erpx/platform-workplace/routes/login/page`. The shell renders chrome only; no holding data. |
| Holding shell | Holding layout shell frames all holding pages for the target holding only | `apps/supply/src/app/holdings/[holdingSlug]/layout.tsx`, present with the nested pages below. Signed-out or other-holding actors cannot reach holding pages through it. |
| Workspace entry and launch | App-root workspace entry; product-entry workspace entry; GET/POST launch handler | `apps/supply/src/app/page.tsx` and `apps/supply/src/app/product-entry/page.tsx` re-export `@erpx/platform-workplace/entries/workspace`; `apps/supply/src/app/launch/route.ts` re-exports `@erpx/platform-workplace/routes/launch/route` (`GET`, `POST`). Signed-out visitors go to sign-in; cross-holding requests receive no workspace data. |
| Work-role picker | Signed-in GET work-role picker | `apps/supply/src/app/choose-work-role/page.tsx` re-exports `@erpx/platform-workplace/routes/choose-work-role/page`. Signed-out visitors see no roles; lookup failure grants no surface. |
| Account continuation | GET account-continue handler | `apps/supply/src/app/account/continue/route.ts` exports `accountContinueRequest` from `@erpx/work-projection-server/public/account-switcher`. Expired or cross-holding continuation is rejected without entering the workspace. |
| Purchasing workspace index | Purchasing workspace list (1 row) | `products/supply/ui/src/routes/holdings/[holdingSlug]/purchasing/page.tsx` renders `DestinationIndex` with `path="purchasing"`. |
| Purchase orders | List, detail, requested-section, each also in the record pane (5 rows) | List: product page delegates to `platform/workplace/.../purchasing/orders/_screen.tsx` with `view=purchase`; that screen reads through `@erpx/commerce-server` (`commercePage`, `commercePermissions`) after `requireWorkContext`. Detail sample delegates to `_presenters/commerce/screen`. |
| Suppliers | Suppliers list (1 row) | Product page delegates to `platform/workplace/.../purchasing/suppliers/_screen.tsx` with `view=parties`, `kind=supplier`. |
| Requests for quotation | List, detail, requested-section, each also in the record pane (5 rows) | List delegates to `platform/workplace/.../_presenters/procurement-rfqs/screen`. Owner UI: `modules/procurement/ui/src/components/procurement-rfq-console.tsx`. |
| Supplier bills | List, detail, requested-section, each also in the record pane (5 rows) | List delegates to `platform/workplace/.../_presenters/supplier-bills/screen`, which reads `supplierBillWorkspace` and `nativeSupplierBillPolicy` from `@erpx/procurement-server` and gates capture on `finance.write`. The intent rows state the coarser supply permission only; this `finance.write` gate is code evidence, not intent evidence. Owner UI: `supplier-bill-console.tsx`. |
| Landed costs | List, detail, requested-section, each also in the record pane (5 rows) | List renders `DestinationIndex` with `path="purchasing/landed-costs"`. Inventory server holds landed-cost read adapters (`native_landed_cost_detail`, `native_landed_options`). |
| Purchasing setup and posting setup | Purchasing setup list; purchasing posting setup list (2 rows) | `purchasing/setup/page.tsx` re-exports `setup/posting/page.tsx`, which reads `commercePostingSetup` from `@erpx/commerce-server` and `nativeSupplyPostingPrerequisites` from `products/supply/ui/src/lib/native-supply-posting-prerequisites.ts`, then renders `CommercePostingSetup`. |
| Inventory and quality workspace index | Inventory and quality workspace list (1 row) | Product page renders `DestinationIndex` with `path="inventory-quality"`. |
| Stock overview and register | Stock overview list; stock register list (2 rows) | Stock overview delegates to `platform/workplace/.../inventory-quality/stock/_screen.tsx` with `view=stock`. Register is app-only (see section 1) via `@erpx/inventory-ui`. |
| Products and product record | Inventory products list; product record and requested section, each also in the record pane (5 rows) | List delegates to `platform/workplace/.../inventory-quality/products/_screen.tsx` with `view=products`. Detail sample renders `DestinationIndex` after validating the section against `@erpx/records-ui` record sections. |
| Warehouses and warehouse record | Warehouses list; warehouse record and requested section, each also in the record pane (5 rows) | List delegates to `platform/workplace/.../inventory-quality/warehouses/_screen.tsx` with `view=warehouses`. |
| Stock position record | Record, requested section, each also in the record pane (4 rows) | Route present under `inventory-quality/records/stock_position/[id]/` in both app and product trees, plus `@record` pane twin. |
| Inventory lot record | Record, requested section, each also in the record pane (4 rows) | Route present under `inventory-quality/records/inventory_lot/[id]/` in both trees, plus `@record` pane twin. |
| Inventory movement record | Record, requested section, each also in the record pane (4 rows) | Route present under `inventory-quality/records/inventory_movement/[id]/` in both trees, plus `@record` pane twin. |
| Reorder policy record | Record, requested section, each also in the record pane (4 rows) | Route present under `inventory-quality/records/reorder_policy/[id]/` in both trees, plus `@record` pane twin. Owner UI includes `inventory-reorder-console.tsx`. |
| Goods in transit | List, detail, requested-section, each also in the record pane (5 rows) | List delegates to `platform/workplace/.../_presenters/stock-transit/screen`. Product transport helper: `products/supply/ui/src/lib/native-stock-transit.ts`. Owner UI includes `transit-console.tsx`. |
| Stock transfers | List, detail, requested-section, each also in the record pane (5 rows) | List delegates to `platform/workplace/.../_presenters/stock-transfers/screen`. Owner UI includes transfer editor, boundary and purchase-context components; transport helper `native-inventory-command.ts`. |
| Stock counts | List, detail, requested-section, each also in the record pane (5 rows) | List delegates to `platform/workplace/.../_presenters/stock-counts/screen`. Owner UI includes count editors and `use-count-command.ts`. |
| Quality records | List, detail, requested-section, each also in the record pane (5 rows) | List delegates to `platform/workplace/.../_presenters/quality/screen`. Owner UI: `modules/quality/ui/src/components/quality-console.tsx` and companions. |

The 81 rows divide as 8 entry/shell rows and 73 holding-data rows. Every holding-data row exists in four to five variants (list or record, detail, requested section, and record-pane twins). The `@record` parallel routes under `apps/supply/src/app/holdings/[holdingSlug]/@record/` are the pane twins. No write journey appears in the intent map: all 81 `supply` rows are GET loads or entry handlers. Write behaviour exists in code (count, transfer, supplier-bill, RFQ and quality command hooks under `modules/inventory/ui/src/lib/` and `modules/procurement/ui/src/lib/`) but has no intent row. That absence is a gap to close in `P05-SUPPLY-04`, not evidence that writes are out of scope.

Intent gaps and conflicts recorded instead of resolved:

- No `supply.csv` intent file exists; SUPPLY intent lives inside `sales.csv` alongside `sales` (87), `manufacturing` (31), `assets` (28), `service` (24) and `projects` (21) rows. A Dioxus scope that reads only a same-named intent file will miss the family.
- The intent permission is uniform across all 73 data rows. It cannot distinguish buyer, warehouse, quality-inspector or finance-capture roles. The supplier-bills presenter already enforces `finance.write` for capture, which the intent map does not state. Role cases for `-02` to `-04` must be taken from code and named per surface, not from the intent permission string alone.
- `docs/production-plan.md` stream S05 names `sales`, `procurement` and `quality` but not `inventory`; stream S04 names `inventory` with `commerce` and `finance`. The owner table maps `inventory` to `supply`. This scope follows the owner table and the `supply` product boundary, and treats S04 as the transaction-seam constraint.

## 3. Dioxus scope for `-02` to `-05`

`GOAL.md` fixes the order: scope (`-01`), standalone use (`-02`), Shell integration (`-03`, queue title "Open in ERPX"), correctness (`-04`, "Verify correctness"), release review (`-05`, "Submit for release review"). A scaffold or screenshot alone cannot close any of them. The surfaces below are the journeys in section 2; nothing is added that has no intent row or route today.

## P05-SUPPLY-02 — Standalone use

- [ ] One Dioxus business UI serves the SUPPLY app standalone, with the same holding-scoped routes as `apps/supply/`: `purchasing` (workspace, orders, suppliers, RFQs, supplier bills, landed costs, setup/posting) and `inventory-quality` (workspace, stock, register, products, warehouses, records, transfers, transit, counts, quality), including detail, requested-section and record-pane forms.
- [ ] Entry parity standalone: sign-in page, work-role picker, launch redirect, account continuation, product entry and holding shell behave as the eight entry intent rows state, through the signed-in browser path only.
- [ ] Data round trips: each list, detail and section GET returns the holding's records through the owning Rust server (`inventory`, `procurement`, `quality`, with `commerce` purchase presentation behind its port); each existing write (count, transfer, RFQ, supplier-bill capture/match, quality draft/cancel, posting setup) persists, replays idempotently where the current command hooks require it, and reads back in the same UI. The three product native helpers (`native-inventory-command`, `native-stock-transit`, `native-supply-posting-prerequisites`) define the current transport expectations: loopback-only native base, held-out reserved ports, fail-closed configuration errors.
- [ ] Allowed role case: a signed-in member of the target holding authorised for supply, inventory and purchasing views and works within that holding only.
- [ ] Denied cases: signed-out visitor reaches sign-in and sees no holding data; other-holding actor is denied with no partial data; unknown or cross-holding record shows not-found or error without exposing the record; supplier-bill capture additionally requires `finance.write`, as the current presenter enforces.

## P05-SUPPLY-03 — Shell integration ("Open in ERPX")

- [ ] The same Dioxus UI opens inside the ERPX Shell with company, branch and role independent per window, per `GOAL.md`: a window opened for one holding and role must not leak context into another window or into standalone use.
- [ ] Deep links from Shell Tiles/Inbox and from retained Next links resolve to the same holding-scoped routes above, including record-pane links; retired Console branding must not appear, consistent with the development cutover recorded in `AGENTS.md`.
- [ ] Role-allowed start pages: the work-role picker choices in Shell match the standalone picker; a role without supply authority is offered no SUPPLY surface.
- [ ] Round-trip proof in Shell: open a purchase order, RFQ, stock record and quality record from Shell, perform the current write where the role allows it, and read the result back in both Shell and standalone views of the same holding.

## P05-SUPPLY-04 — Correctness

- [ ] Intent parity audit: all 81 `sales.csv` supply rows pass against the Dioxus UI with allowed, denied and failure cases exercised per row, including record-pane twins and requested sections.
- [ ] Write-path audit (fills the intent gap in section 2): every current command hook under `modules/inventory/ui/src/lib/`, `modules/procurement/ui/src/lib/` and `modules/quality/ui/src/components/` has a named Dioxus round trip or an explicit exclusion with a retained consumer. No write is silently dropped because the intent map omits it.
- [ ] Denied-role matrix beyond the uniform intent permission: supply-authorised member, member without `finance.write`, other-holding member, signed-out visitor, each against supplier-bill capture, posting setup and quality cancellation at minimum.
- [ ] Data integrity: version-checked writes, receipt replay and cross-owner handoffs (goods receipt to supplier bill to Finance posting prerequisites; transit receipt to stock position) read back consistently across Inventory, Procurement, Quality, Commerce and Finance. S04 seam order (Commerce–Inventory–Finance) is preserved; SUPPLY does not duplicate Commerce accounting or Inventory stock writers.
- [ ] Responsive and accessibility states per `GOAL.md`: narrow, medium and wide layouts, keyboard focus, reduced motion, loading, empty, error and offline states inspected on the actual flows, not screenshots alone.

## P05-SUPPLY-05 — Release review

- [ ] Per-product readiness evidence for SUPPLY only: journey results from `-04`, retained-consumer list from section 4 with retirement state, known issues, and support instructions. Readiness is recorded separately from approval; `P05-SUPPLY-05` submits for review and does not publish or deploy.
- [ ] Install and compatibility evidence required by `P08` for this product (independent installation without rebuilding Core, N and N−1 API compatibility) is referenced, not re-proven here.
- [ ] No legacy SUPPLY route is retired by this task. Retirement follows section 4.

## 4. Retained TypeScript consumers and retirement criteria

Retained TypeScript must keep working until its replacement is proven. `GOAL.md` states the rule directly: "Retire a legacy route only after proving its replacement." SERVER TS files today: `modules/inventory/server/src` 157 TS and 248 Rust files; `modules/procurement/server/src` 72 TS and 90 Rust; `modules/quality/server/src` 47 TS and 66 Rust. Files importing the owner server packages across `modules/`, `products/`, `platform/` and `apps/`: `@erpx/inventory-server` 198 files, `@erpx/procurement-server` 87, `@erpx/quality-server` 60, and for the dependency `@erpx/commerce-server` 346. Inventory importers concentrate in `modules/inventory` itself (104), then `modules/commerce` (21), `modules/finance` (15) and `platform/workplace` (12). Any Dioxus cutover that changes an owner payload must re-verify these consumers, not only the SUPPLY screens.

- [ ] Commerce consumers: `modules/commerce/server/src/adapters/` reads inventory counts, transfers, transit, consumption and initial-physical stock through inventory sources. These keep working against the retained inventory server until the S04 seam is re-proven natively.
- [ ] Finance consumers: finance posting and supplier-payment paths consume procurement supplier-bill and inventory landed-cost facts. The supplier-bill match fact (`finance_supplier_bill_match.rs` beside TS sources in `modules/procurement/server/src/public/`) must round-trip before any TS retirement.
- [ ] Workplace and product presenters: the `_screen.tsx` and `_presenters/` screens in section 2, and the three `products/supply/ui/src/lib/native-*.ts` transport helpers, remain the serving path until the Dioxus UI proves the same journeys.
- [ ] Cross-owner UI consumers: sales initial-stock pages, records source presentation, collaboration notifications and quality source backdrops import inventory or quality packages. They are retained consumers of this family even though they render outside the SUPPLY app.

Retirement criteria, applied per route or symbol, never per family:

1. The Dioxus replacement passes the same journey from section 2 against the same holding data, allowed and denied cases included.
2. Data round trip is proven: writes persist and read back identically through the replacement, with replay safety where the current command requires it.
3. Every retained TS consumer of the changed payload is re-run or explicitly re-pointed; the zero-caller claim is shown by search, not asserted.
4. The legacy route or symbol is removed only after 1–3 pass, and the removal is recorded with before/after counts. A route file with several methods stays until every retained method has a replacement.

## 5. Entry criteria for `-02`, blockers and risks

`-02` (standalone use) may start only when all of the following hold:

- [ ] **P04-READY gate passed.** `GOAL.md` P04 requires "reviewed P04-READY evidence before dispatching product implementation". In the queue, `P04-READY` ("Certify the shared base for per-app teams") is `planned`, as are its inputs `P04-LOGIN`, `P04-SHELL` and `P04-LOCAL`. Until P04-READY is reviewed, SUPPLY implementation stays undispatched; this `-01` scope definition is the only P05-SUPPLY work that may proceed, and it proceeds as documentation only.
- [ ] This scope (section 2 journeys, section 4 consumers) is accepted as the `-01` output, with its recorded gaps carried as `-04` obligations.
- [ ] The S04 Commerce–Inventory–Finance transaction order is frozen for the slices `-02` touches, per stream S04 in `docs/production-plan.md`.

Blockers and risks:

- P04-READY is planned, not passed. Dispatching `-02` early would build product UI on an uncertified shared base (first-administrator bootstrap, branch/organisation login, offline expiry, role Tiles/Inbox, deep links, window isolation, macOS Local/Server/LAN modes).
- The intent map has no write journeys and no per-surface roles. `-04` must therefore derive role cases from code; treating the uniform intent permission as the full role model would under-test supplier-bill capture and posting setup.
- The purchase-order surface is owned in presentation by Commerce, not Procurement. A SUPPLY-only rewrite that ignores the Commerce dependency will strand the orders list and posting setup.
- The stock register has no product page; it is served app-to-inventory-UI directly. Route-parity checks that only diff `apps/supply/` against `products/supply/ui/` will miss it.
- Large retained TS surface (section 4 counts). Payload changes without consumer re-verification can break Commerce, Finance, POS, Manufacturing and Records paths that import inventory facts.

## 6. Reproduce

Run from the repository root. Each command confirms a behaviour claim in this document against today's tree; none requires a running service, database or Cargo build.

```bash
# Queue state: P04 gate and P05-SUPPLY tasks still planned
python3 -c "import json; d=json.load(open('docs/status/foundation/queue.json')); print([t for t in d['tasks'] if t['id']=='P04-READY' or t['id'].startswith('P05-SUPPLY')])"

# Intent source: 81 supply rows, all in sales.csv; no supply.csv exists
python3 -c "import csv; rows=[r for r in csv.DictReader(open('docs/status/foundation/intents/sales.csv')) if r['owner']=='supply']; print(len(rows))"
ls docs/status/foundation/intents/

# Owner mapping and app/product route parity
grep -n "inventory | supply\|procurement | supply\|quality | supply" docs/production-plan.md
find apps/supply/src/app -name "page.tsx" | sort
find products/supply/ui/src/routes -name "page.tsx" | sort

# Representative delegations read for section 2
cat "products/supply/ui/src/routes/holdings/[holdingSlug]/purchasing/orders/page.tsx"
cat "products/supply/ui/src/routes/holdings/[holdingSlug]/purchasing/supplier-bills/page.tsx"
cat "products/supply/ui/src/routes/holdings/[holdingSlug]/inventory-quality/quality/page.tsx"
cat "apps/supply/src/app/holdings/[holdingSlug]/inventory-quality/stock/register/page.tsx"

# Retained TS consumers (counts in section 4)
grep -rl "@erpx/inventory-server" --include="*.ts" --include="*.tsx" modules/ products/ platform/ apps/ | wc -l
grep -rl "@erpx/procurement-server" --include="*.ts" --include="*.tsx" modules/ products/ platform/ apps/ | wc -l
grep -rl "@erpx/quality-server" --include="*.ts" --include="*.tsx" modules/ products/ platform/ apps/ | wc -l

# Gaps recorded in this scope
ls contracts/
grep -n "S05" docs/production-plan.md | head -n 3
```
