# `migrate.manufacturing.production-lots` — cutover spec

Status: **native cutover complete; acceptance deferred.** No new writer code is
required: the blocking consumer landed before this spec was written.

## Blocker resolution

The recorded blocker required `migrate.manufacturing.order-material-lifecycle`
to consume `erpx_server_manufacturing::public::lots` before the TypeScript lot
writers could be deleted. That consumer exists and is `migrated` at
`3627d7986a0d41486911b2db18d8f2dba55d6c26` (same SHA implemented and pushed):

- `platform/composition/src/manufacturing_order_commands.rs` imports
  `public::lots::{plan_material_lots, post_material_lots, plan_output_lots,
  post_output_lots, ...}` and calls them on the issue/pass-QC paths.
- `platform/composition/src/manufacturing_order_http.rs` mounts the command router;
  `private_development_api.rs` exposes `/manufacturing/orders/:id/:action`.
- The production route sends `issue`, `pass-qc`, `cancel` and `scrap` to that
  native command and fails closed with 503 when it is unavailable; there is no
  TypeScript lot-writer fallback.

## Four cutover layers

1. **Owner package** — `modules/manufacturing/server/src/{domain,application,adapters,public}/lots.rs`
   (producer at `151c7daa379ae71ea9dbd5816717f4e5f4ada32b`).
2. **Native client and route** —
   `modules/manufacturing/ui/src/routes/api/v1/holdings/[holdingSlug]/production/route.ts`
   POST dispatches the lifecycle actions to the native axum order command.
3. **Presenter/consumer** — composition `manufacturing_order_commands.rs`
   consumes `public::lots`; no workplace presenter reads the deleted sources.
4. **Retirement** — `modules/inventory/server/src/{adapters,public}/manufacturing-lot-sources.ts`
   and `modules/manufacturing/server/src/adapters/lots.ts` are deleted at
   `3627d7986a`. No import of either module remains in `packages`, `apps` or
   `tests` (the former test-oracle bundle that held a copy was deleted,
   −620 LOC, consumers zero).

## KPI evidence

`3627d7986a` recorded `retirement:ts-writes` inventory **54 → 48** and
manufacturing **26 → 23** (nine writers removed). The later owner-wave cutover
`43ffc6a62c43bf89428606c6cb880370b17e0646` took the global TS write KPI to 0;
at the verified source `f48e2c363037444936676a4117f4a9dd6a911935` both owner
counts remain 0.

## Retained legacy

- `modules/manufacturing/server/src/application/production.ts` — fail-closed
  branch for the remaining non-native actions; removal task `retire.manufacturing`.
- `modules/manufacturing/server/src/application/lots.ts`, `domain/lots.ts` and
  `domain/lot-policy.ts` (100 LOC) — **deleted** in the retire-first round at
  base `c9f2af6d983428e4236281ece77b75f9c4bfc07f` (TS LOC delta −100; their
  `./application/lots`, `./domain/lots`, `./domain/lot-policy` package exports
  removed). Grep audit before deletion: zero production importers in
  `modules`/`apps`/`products`/`platform` (only self-references among the three
  files; no writes), native consumer `platform/composition` uses
  `public::lots::*`, and the 13-case Rust parity suite covers every assertion
  of the TS oracles. Remaining importers are test-only and outside this task's
  allowedPaths, hence lead-owned: `tests/unit/planning/production-services.test.ts`
  (`application/lots`), `tests/unit/shared.business-contracts/owner-isolation.test.ts`
  (`domain/lot-policy`); the former test-oracle bundle importer was deleted
  (−620 LOC, consumers zero). Lead to drop/repoint the remaining assertions to
  the native parity suite (bound to `retire.manufacturing`).
- `modules/manufacturing/server/src/adapters/manufacturing-read-tail-r31-sql.ts`
  (12 LOC, `manufacturingAllowedSelect`) — **deleted** in retire-first round 12
  at base `c9f2af6d983428e4236281ece77b75f9c4bfc07f` (TS LOC delta −12; no package
  export existed). Grep audit: zero production importers in
  `modules/manufacturing/server/src`; its former callers already use native
  `RD_ATTACHMENT_PURCHASE_ALLOWED_READ/WRITE` (`attachment-purchases.ts`) and
  `RD_PURCHASE_ASSIGNMENT_READ/WRITE/REVIEW` (`purchases.ts`) plans, covered by
  the Rust census test `purchase_plans_keep_the_census_statements`. The
  r31/r32 dedupe tests now assert the file's absence (r22 precedent) and the
  manufacturing SELECT count drops 34 → 33. Only remaining textual reference
  is a historical note in the lead-owned ledger.
- Former test-oracle bundle (8 files incl. `manufacturing-lot-sources.ts`) —
  **deleted** (−620 LOC, consumers zero); removal task `retire.manufacturing`.
- `manufacturingScopedCte`/`manufacturingActorScopeRows`/`manufacturingRowsSelect`
  in `adapters/manufacturing-read-sql-fragments.ts` (9 LOC) — **deleted** in
  retire-first round 13 at base `c9f2af6d983428e4236281ece77b75f9c4bfc07f` (TS LOC
  delta −9; SELECT KPI 28→25). Grep audit before deletion: zero production
  importers in `modules`/`apps`/`platform`/`products` (fragments file is not a
  package export); native consumers verified in `public/native_command.rs`
  (MATERIALIZED scope CTEs at the economics plan, `(SELECT ?::text company_id,…)
  production_scope` actor scopes, `SELECT * FROM manufacturing_specifications…`
  rows) and in `attachment-read.ts`/`package-obligations.ts` via
  `MANUFACTURING_RD_ATTACHMENT_ACTOR_CURRENT_*`/`MANUFACTURING_RD_PACKAGE_OBLIGATIONS_FACTS`.
  The r18/r20–r25/r30/r31 dedupe tests and the BOM-transport test now assert
  absence plus native-registry presence; retained helpers
  (r18/r32/r35/r37 emitters with live TS callers;
  `manufacturingExistsSelect` retired in round 15, r24 + fragments
  agg/probe helpers inlined in round 16 below) still need native
  scoped-source/metric-source/finance-journal RD plans before retirement.

## Verification

At verified source `f48e2c363037444936676a4117f4a9dd6a911935` (captured before
the checks; the concurrent coordinator advanced HEAD to `b0a7e1ea` during the
run):

- `cargo check -p erpx-manufacturing-server --offline` — passed (2 pre-existing
  unused-import warnings in wave-3 modules, no errors).
- `cargo test -p erpx-manufacturing-server --test manufacturing_lots --offline` —
  passed, 13/13.
- `bunx tsc --noEmit -p tsconfig.json` — passed, 0 errors.
- `bunx tsc -p tests/config/tsconfig.json --noEmit` — passed, 0 errors.

Re-verified 2026-12-11 at base `9c0ddbdf2cf9e7a8e1794a937512457af982b8e9`
(dirty tree; unrelated concurrent WIP preserved; worker run-r15 reproduced
the same results and confirmed `public::lots` consumption in
`platform/composition/src/manufacturing_order_commands.rs`):
`cargo check -p erpx-manufacturing-server --offline` passed (3 pre-existing
unused-import warnings in wave-3 modules);
`cargo test -p erpx-manufacturing-server --offline --test manufacturing_lots`
passed 13/13 (re-run by worker run-r16 at the same base with the same result).
The registered runner
(`bun scripts/testing/test.ts unit --suite manufacturing.rust-manufacturing-lots.unit`)
is blocked before selection by the pre-existing `TEST_INVENTORY_MISMATCH` from
other workers' unregistered test files, outside this task's allowedPaths;
pinpointed 2026-12-11 as the dirty-tree catalogue entry
`tests/unit/commerce/native-commerce-posting-fragments.test.ts` (present in the
modified suite manifest, untracked on disk so excluded by `committedTests`),
with no manufacturing path involved.
Root/test typecheck not re-run on the dirty tree; the deleted
`manufacturing-lot-sources.ts`/`adapters/lots.ts` modules remain absent with
no remaining production import.

Re-verified 2026-12-11 at base `c9f2af6d983428e4236281ece77b75f9c4bfc07f`
(dirty tree, unrelated concurrent WIP preserved): after removing three
pre-existing unused-import warnings in the manufacturing crate
(`production_profiles_http.rs`, `accounting_profile_wave3.rs`,
`owner_write_wave3.rs`), `cargo check -p erpx-manufacturing-server --offline`
passed with no manufacturing-crate warnings (2 warnings remain in the
platform-runtime dependency, outside this scope), and
`cargo test -p erpx-manufacturing-server --offline --test manufacturing_lots`
passed 13/13. The registered runner is still blocked before selection by
`TEST_INVENTORY_MISMATCH`, now listing seven unrelated unregistered files
(marketing/benefits/billing/inventory/operations/runtime test files, none
under `tests/**/manufacturing/**` or `modules/manufacturing/**`); resolving
it is catalogue/lead scope, not this task's allowedPaths. The stale
`public::lots` doc claiming TypeScript ownership/no HTTP ingress was
corrected to name the native composition consumer and mount.

Re-verified (verify-only round 3) 2026-12-11 at base
`c9f2af6d983428e4236281ece77b75f9c4bfc07f` (dirty tree, unrelated concurrent
WIP preserved; no edits to the three warning-removal files or `public/lots.rs`
in this round): `cargo check -p erpx-manufacturing-server --offline` passed
with no manufacturing-crate warnings (2 warnings remain in the
platform-runtime dependency, outside this scope);
`cargo test -p erpx-manufacturing-server --offline --test manufacturing_lots`
passed 13/13; `cargo test -p erpx-manufacturing-server --offline --lib wave3`
passed 16/16. Deleted `adapters/lots.ts`/`manufacturing-lot-sources.ts`
remain absent with no production import, and
`platform/composition/src/manufacturing_order_commands.rs` still consumes
`public::lots::{post_material_lots,post_output_lots}`. The registered runner
remains blocked before selection by the same seven unrelated
`TEST_INVENTORY_MISMATCH` files listed above (none under
`tests/**/manufacturing/**`); resolving it is lead/catalogue scope. Full
`cargo test -p erpx-manufacturing-server wave3` (all test targets) fails to
compile before selection on the lead-owned E0308 in
`tests/integration/manufacturing/rust-native-read-parity-postgres.test.rs:87`
(`planned.sql` `Cow<str>` vs `&str`); not fixed here per lead ownership.

Re-verified (verify-only round 4) 2026-12-11 at base
`c9f2af6d983428e4236281ece77b75f9c4bfc07f` (dirty tree, unrelated concurrent
WIP preserved; only this note edited in this round):
`cargo check -p erpx-manufacturing-server --offline` passed with no
manufacturing-crate warnings (2 warnings remain in the platform-runtime
dependency, outside this scope);
`cargo test -p erpx-manufacturing-server --offline --test manufacturing_lots`
passed 13/13; `cargo test -p erpx-manufacturing-server --offline --lib wave3`
passed 16/16. Deleted `adapters/lots.ts`/`manufacturing-lot-sources.ts`
remain absent with no production import, and
`platform/composition/src/manufacturing_order_commands.rs` still consumes
`public::lots::{post_material_lots,post_output_lots}`. Full
`cargo test -p erpx-manufacturing-server wave3` (all targets) still fails to
compile before selection on the lead-owned E0308 at
`tests/integration/manufacturing/rust-native-read-parity-postgres.test.rs:87`;
not fixed here per lead ownership.

Re-verified (verify-only round 5) 2026-12-11 at base
`c9f2af6d983428e4236281ece77b75f9c4bfc07f` (dirty tree, unrelated concurrent
WIP preserved; only this note edited in this round):
`cargo check -p erpx-manufacturing-server --offline` passed with no
manufacturing-crate warnings (2 warnings remain in the platform-runtime
dependency, outside this scope);
`cargo test -p erpx-manufacturing-server --offline --test manufacturing_lots`
passed 13/13; `cargo test -p erpx-manufacturing-server --offline --lib wave3`
passed 16/16. Deleted `adapters/lots.ts`/`manufacturing-lot-sources.ts`
remain absent with no production import, and
`platform/composition/src/manufacturing_order_commands.rs` still consumes
`public::lots::{post_material_lots,post_output_lots}`. Full
`cargo test -p erpx-manufacturing-server wave3` (all targets) still fails to
compile before selection on the lead-owned E0308 at
`tests/integration/manufacturing/rust-native-read-parity-postgres.test.rs:87`;
not fixed here per lead ownership.

Re-verified (verify-only round 6) 2026-12-11 at base
`c9f2af6d983428e4236281ece77b75f9c4bfc07f` (dirty tree, unrelated concurrent
WIP preserved; only this note edited in this round):
`cargo check -p erpx-manufacturing-server --offline` passed with no
manufacturing-crate warnings (2 warnings remain in the platform-runtime
dependency, outside this scope);
`cargo test -p erpx-manufacturing-server --offline --test manufacturing_lots`
passed 13/13; `cargo test -p erpx-manufacturing-server --offline --lib wave3`
passed 16/16. Deleted `adapters/lots.ts`/`manufacturing-lot-sources.ts`
remain absent with no production import, and
`platform/composition/src/manufacturing_order_commands.rs` still consumes
`public::lots::{post_material_lots,post_output_lots}`. Full
`cargo test -p erpx-manufacturing-server --offline wave3` (all targets) still
fails to compile before selection on the lead-owned E0308 at
`tests/integration/manufacturing/rust-native-read-parity-postgres.test.rs:87`
(`planned.sql` `Cow<str>` vs `&str`); not fixed here per lead ownership.

Re-verified (verify-only round 7) 2026-12-11 at base
`c9f2af6d983428e4236281ece77b75f9c4bfc07f` (dirty tree, unrelated concurrent
WIP preserved; only this note edited in this round):
`cargo check -p erpx-manufacturing-server --offline` passed with no
manufacturing-crate warnings (2 warnings remain in the platform-runtime
dependency, outside this scope);
`cargo test -p erpx-manufacturing-server --offline --test manufacturing_lots`
passed 13/13; `cargo test -p erpx-manufacturing-server --offline --lib wave3`
passed 16/16. Deleted `adapters/lots.ts`/`manufacturing-lot-sources.ts`
remain absent with no production import, and
`platform/composition/src/manufacturing_order_commands.rs` still consumes
`public::lots::{post_material_lots,post_output_lots}`. Full
`cargo test -p erpx-manufacturing-server --offline wave3` (all targets) still
fails to compile before selection on the lead-owned E0308 at
`tests/integration/manufacturing/rust-native-read-parity-postgres.test.rs:87`
(`planned.sql` `Cow<str>` vs `&str`); not fixed here per lead ownership.

Re-verified (verify-only round 8) 2026-12-11 at base
`c9f2af6d983428e4236281ece77b75f9c4bfc07f` (dirty tree, unrelated concurrent
WIP preserved; only this note edited in this round):
`cargo check -p erpx-manufacturing-server --offline` passed with no
manufacturing-crate warnings (2 warnings remain in the platform-runtime
dependency, outside this scope);
`cargo test -p erpx-manufacturing-server --offline --test manufacturing_lots`
passed 13/13; `cargo test -p erpx-manufacturing-server --offline --lib wave3`
passed 16/16. Deleted `adapters/lots.ts`/`manufacturing-lot-sources.ts`
remain absent with no production import, and
`platform/composition/src/manufacturing_order_commands.rs` still consumes
`public::lots::{post_material_lots,post_output_lots}`. Full
`cargo test -p erpx-manufacturing-server --offline wave3` (all targets) still
fails to compile before selection on the lead-owned E0308 at
`tests/integration/manufacturing/rust-native-read-parity-postgres.test.rs:87`
(`planned.sql` `Cow<str>` vs `&str`); not fixed here per lead ownership.

Re-verified (verify-only round 9) 2026-12-11 at base
`c9f2af6d983428e4236281ece77b75f9c4bfc07f` (dirty tree, unrelated concurrent
WIP preserved; only this note edited in this round):
`cargo check -p erpx-manufacturing-server --offline` passed with no
manufacturing-crate warnings (2 warnings remain in the platform-runtime
dependency, outside this scope);
`cargo test -p erpx-manufacturing-server --offline --test manufacturing_lots`
passed 13/13; `cargo test -p erpx-manufacturing-server --offline --lib wave3`
passed 16/16. Deleted `adapters/lots.ts`/`manufacturing-lot-sources.ts`
remain absent with no production import, and
`platform/composition/src/manufacturing_order_commands.rs` still consumes
`public::lots::{post_material_lots,post_output_lots}`. Full
`cargo test -p erpx-manufacturing-server --offline wave3` (all targets) still
fails to compile before selection on the lead-owned E0308 at
`tests/integration/manufacturing/rust-native-read-parity-postgres.test.rs:87`
(`planned.sql` `Cow<str>` vs `&str`); not fixed here per lead ownership.

Re-verified (verify-only round 10) 2026-12-11 at base
`c9f2af6d983428e4236281ece77b75f9c4bfc07f` (dirty tree, unrelated concurrent
WIP preserved; only this note edited in this round):
`cargo check -p erpx-manufacturing-server --offline` passed with no
manufacturing-crate warnings (2 warnings remain in the platform-runtime
dependency, outside this scope);
`cargo test -p erpx-manufacturing-server --offline --test manufacturing_lots`
passed 13/13; `cargo test -p erpx-manufacturing-server --offline --lib wave3`
passed 16/16. Deleted `adapters/lots.ts`/`manufacturing-lot-sources.ts`
remain absent with no production import, and
`platform/composition/src/manufacturing_order_commands.rs` still consumes
`public::lots::{post_material_lots,post_output_lots}`. Full
`cargo test -p erpx-manufacturing-server --offline wave3` (all targets) still
fails to compile before selection on the lead-owned E0308 at
`tests/integration/manufacturing/rust-native-read-parity-postgres.test.rs:87`
(`planned.sql` `Cow<str>` vs `&str`); not fixed here per lead ownership.

Retire-first round 11 at base `c9f2af6d983428e4236281ece77b75f9c4bfc07f`
(dirty tree, unrelated concurrent WIP preserved): deleted the three TS lot
oracle files above (−100 LOC) and their package exports.
`cargo check -p erpx-manufacturing-server --offline` passed (2 pre-existing
platform-runtime warnings, none in the manufacturing crate);
`cargo test -p erpx-manufacturing-server --offline --test manufacturing_lots`
passed 13/13; `cargo test -p erpx-manufacturing-server --offline --lib wave3`
passed 16/16; `bunx tsc --noEmit -p modules/manufacturing/server/tsconfig.json`
passed with 0 errors. Root `tsconfig.json` fails only on two pre-existing
unrelated finance `postJournalBatch` errors. Test-project tsc gains exactly
the three expected TS2307s from the out-of-scope test consumers listed under
Retained legacy (lead-owned repoint to the native parity suite, bound to
`retire.manufacturing`); full-crate `cargo test wave3` still fails before
selection on the lead-owned E0308 at
`tests/integration/manufacturing/rust-native-read-parity-postgres.test.rs:87`;
not fixed here per lead ownership.

Scope-limited `bunx tsc -p modules/manufacturing/ui/tsconfig.json --noEmit`
reports two errors in `modules/records/ui/src/components/record-supplement.tsx:51`
(`TS2345`/`TS2322`, `RecordTarget` union). That file is committed at HEAD outside
this task's allowedPaths, and no error is in a manufacturing path, so it does not
block this slice. `bun run structure:check` was not re-run here; the previously
recorded `TEST_INVENTORY_MISMATCH` from other workers' unregistered test files is
unchanged and does not list this spec's path.

Retire-first round 12 at base `c9f2af6d983428e4236281ece77b75f9c4bfc07f`
(dirty tree, unrelated concurrent WIP preserved): deleted
`adapters/manufacturing-read-tail-r31-sql.ts` (−12 TS LOC) and updated the
r31/r32 dedupe tests in `tests/unit/manufacturing/`.
`bunx vitest run tests/unit/manufacturing/read-tail-r31-dedupe.test.ts tests/unit/manufacturing/read-tail-r32-dedupe.test.ts`
passed (7/7 in the two real files; the runner also picked up stale copies
under ignored `.scratch/dev/`). `bunx tsc --noEmit -p modules/manufacturing/server/tsconfig.json`
passed. `cargo test -p erpx-manufacturing-server --offline --lib purchase_plans_keep_the_census_statements`
passed 1/1. Lead-owned E0308 at
`tests/integration/manufacturing/rust-native-read-parity-postgres.test.rs:87`
not touched.

Retire-first round 13 at base `c9f2af6d983428e4236281ece77b75f9c4bfc07f`
(dirty tree, unrelated concurrent WIP preserved): deleted the three dead
fragment helpers above (−9 TS LOC; SELECT KPI 28→25; fragment SELECTs 8→5) and
updated the r15–r37 dedupe tests plus `native-manufacturing-bom-transport.test.ts`
in `tests/unit/manufacturing/`.
`./node_modules/.bin/vitest run <23 touched files> --exclude '**/.scratch/**'`
passed (23 files; the `.scratch/dev/` stale copies excluded, as in round 12).
`./node_modules/.bin/tsc --noEmit -p modules/manufacturing/server/tsconfig.json`
passed. `cargo check -p erpx-manufacturing-server --offline` passed (2
pre-existing platform-runtime warnings, none in the manufacturing crate);
`cargo test -p erpx-manufacturing-server --offline --test manufacturing_lots`
passed 13/13. Lead-owned E0308 at
`tests/integration/manufacturing/rust-native-read-parity-postgres.test.rs:87`
not touched.

Retire-first round 14 at base `c9f2af6d983428e4236281ece77b75f9c4bfc07f`
(dirty tree, unrelated concurrent WIP preserved): deleted
`adapters/inventory-reservation-alert-sources.ts` +
`public/inventory-reservation-alert-sources.ts` (−9 TS LOC) and
`adapters/production-read-projections.ts` + `public/production-read-projections.ts`
(−7 TS LOC), their four `package.json` exports, and the dead
`nativeManufacturingLane28Configured` helper in `adapters/native-lane-28/client.ts`
(−7 TS LOC incl. blank line; its only callers were the updated unit test).
Total prod TS delta −23.
Grep audit before deletion: zero production importers in
`modules`/`apps`/`platform`/`products` for `inventoryReservationAlertSelect` /
manufacturing `productionReadProjection` (only the public re-exports and the two
test-support fixtures below). Native consumers verified:
`platform/composition/src/inventory_reservation_alerts.rs` `MANUFACTURING_ALERT`
(same `md5('manufacturing:'…)` id, `o.status='reserved'` and feature predicate,
INSERT…SELECT…ON CONFLICT DO NOTHING) for the reservation alerts;
`modules/planning/server/src/public/read_source.rs` `FRAGMENTS`
(`scenarioSpecification`/`executiveSpecification`/`routingOperations` inlined
verbatim, source `server-manufacturing/production-read-projections`) and
`modules/inventory/server/src/adapters/native_command_sql.rs`
`RD_PRODUCTION_AVAILABLE_MATERIAL_LOTS` (the `materialSpecification` join) for
the read projections; `platform/composition/src/manufacturing_order_commands.rs`
still consumes `public::lots::{post_material_lots,post_output_lots}` (lines
35/1464/1572). Remaining importers are test-support only and outside this task's
allowedPaths, hence lead-owned: `tests/support/inventory/reservation-alert-notice-fixture.ts`
(bound to `migrate.inventory.reservation-alert-worker`) and
`tests/support/planning/native-seed/planning-sources.ts` (bound to
`retire.manufacturing`); lead to repoint those fixtures to the native statements
above. Retained emitters proved non-deletable in this slice:
`manufacturing-read-tail-r18/r24/r32/r35/r37-sql.ts` and the
`manufacturing-read-sql-fragments.ts` helpers still have live TS callers
(`adapters/purchases.ts`, `metric-purchases.ts`,
`finance-record-sources.ts`, `executive-metric-projections.ts`) whose returned
SQL text/predicate is consumed by external callers; they need native
scoped-source/metric-source/finance-journal RD plans before retirement.
`manufacturingAccountKind` (`domain/accounting.ts`) is likewise retained: dead
in production but asserted by out-of-scope
`tests/unit/planning/production-services.test.ts`, lead-owned repoint.

Retire-first round 15 at base `c9f2af6d983428e4236281ece77b75f9c4bfc07f`
(dirty tree, unrelated concurrent WIP preserved): deleted
`manufacturingAccountKind` from `domain/accounting.ts` (−2 TS LOC incl.
blank line; zero production importers, sole assertion in out-of-scope
`tests/unit/planning/production-services.test.ts` is lead-owned repoint to
the native `accounting_profile_wave3` account validation, bound to
`retire.manufacturing`) and inlined+deleted the internal-only
`manufacturingExistsSelect` helper in
`adapters/manufacturing-read-sql-fragments.ts` (−10 TS LOC; its sole
remaining caller `manufacturingSelectedAssignmentExists` now emits the
identical `EXISTS(SELECT 1 FROM assignments selected WHERE …)` text
byte-for-byte; the six EXISTS-guard definitions it originally served plan
through native `MANUFACTURING_GUARD_*` RD plans). Total prod TS delta −12.
Updated `read-tail-r20/r27/r28/r29/r30/r31/r32-dedupe.test.ts` in
`tests/unit/manufacturing/` to assert absence, and corrected the pinned
owner SELECT KPI in all `read-tail-*-dedupe.test.ts` files from
25 to the actual 22 (round 14's `inventory-reservation-alert-sources.ts`
deletion held the last 3 SELECTs; round 15's inline is SELECT-neutral).
Retained emitters proved
non-deletable in this slice (live TS/external consumers still embed their
SQL text; each needs a native RD plan before retirement, lead-owned):
`manufacturing-read-tail-r18/r24/r32/r35/r37-sql.ts`,
`manufacturingJsonbAggSql`/`manufacturingIdSelect`/
`manufacturingNativeProductionProbe`/`manufacturingSelectedAssignmentExists`
in the fragments file, via `purchases.ts`/`native-manufacturing-read.ts`
(native probe/purchase-record plans)/`metric-purchases.ts`/
`finance-record-sources.ts`/`executive-metric-projections.ts` consumed by
collaboration/records/
planning/finance adapters. Native consumer verified unchanged:
`platform/composition/src/manufacturing_order_commands.rs` still consumes
`public::lots::{post_material_lots,post_output_lots}`; lead-owned E0308 at
`tests/integration/manufacturing/rust-native-read-parity-postgres.test.rs:87`
not touched.

Retire-first round 16 at base `c9f2af6d983428e4236281ece77b75f9c4bfc07f`
(dirty tree, unrelated concurrent WIP preserved): deleted
`adapters/manufacturing-read-tail-r24-sql.ts` (−12) after inlining its exact
`manufacturingProjectionFromSelect(projection, \`${manufacturingPurchaseScopedRows(alias)} ${tail}\`)`
composition at its sole remaining caller (`metric-purchases.ts`; the former
point-read caller is deleted, its successor being the in-file Records require
via `MANUFACTURING_RD_PURCHASE_WORKSPACE_RECORD` in `native-manufacturing-read.ts`);
inlined+deleted `manufacturingOperationAggSql` /
`manufacturingSpecificationLineAggSql` / `manufacturingSpecificationProductsAggSql`
from `adapters/manufacturing-read-sql-fragments.ts` (sole caller
`purchases.ts` specification-rows now calls `manufacturingJsonbAggSql`
directly with the expanded projection/order/from/where args, byte-identical)
and `manufacturingSelectedAssignmentExists` / `manufacturingNativeProductionProbe`
(their former sole caller is deleted; the probes now resolve through the
`MANUFACTURING_RD_NATIVE_PRODUCTION_PROBE` native plan in
`native-manufacturing-read.ts`, consumed by the in-file Records require);
fragments 33→18 (−15). Deleted dead `manufacturingPurchaseControls` from
`adapters/purchases.ts` (−1; zero prod/test callers — the
`ManufacturingPurchaseControls` type is retained) and its public barrel
export. Total prod TS delta −28; owner SELECT KPI neutral at 22 (fragments
SELECTs 5→2 offset by the inline literals in purchases; the former point-read
caller now resolves via the native plans above).
Updated `read-tail-r20/r24/r25/r37-dedupe.test.ts` and
`native-manufacturing-bom-transport.test.ts` to assert absence plus
inline/`manufacturingJsonbAggSql` presence, preserving every byte oracle
through the expanded JsonbAgg args / local scoped render. Retained emitters
still need native RD plans before retirement: `manufacturing-read-tail-r18/r32/r35/r37-sql.ts`
and fragments `manufacturingJsonbAggSql`/`manufacturingIdSelect`, via
`purchases.ts`/`metric-purchases.ts`/`finance-record-sources.ts`/
`executive-metric-projections.ts` consumed by collaboration/records/
planning/finance adapters (the former point-read surface now resolves via
the in-file Records require over `MANUFACTURING_RD_PURCHASE_WORKSPACE_RECORD`). Native consumer verified
unchanged: `platform/composition/src/manufacturing_order_commands.rs` still
consumes `public::lots::{post_material_lots,post_output_lots}`.
Checks: `./node_modules/.bin/vitest run <5 touched files>` passed 38/38;
remaining manufacturing dedupe/transport files passed 94/94 (20 files);
`-p modules/manufacturing/server/tsconfig.json` passed; test-project tsc
shows only pre-existing out-of-scope errors (planning/support/finance/brand/
pms from the dirty tree, none in manufacturing paths from this slice);
`cargo check -p erpx-manufacturing-server --offline` passed (2 pre-existing
platform-runtime warnings);
`cargo test -p erpx-manufacturing-server --offline --test manufacturing_lots`
passed 13/13. Lead-owned E0308 at
`tests/integration/manufacturing/rust-native-read-parity-postgres.test.rs:87`
not touched.

Retire-first round 17 at base `c9f2af6d983428e4236281ece77b75f9c4bfc07f`
(dirty tree, unrelated concurrent WIP preserved): deleted the last five
retained emitter files — `manufacturing-read-sql-fragments.ts` (18),
`manufacturing-read-tail-r18-sql.ts` (16), `r32-sql.ts` (12), `r35-sql.ts` (11),
`r37-sql.ts` (11) = −68 — after relocating each sole/multi-caller helper
byte-identically into its dominant caller: `manufacturingJsonbAggSql` /
`manufacturingIdSelect` / `manufacturingProjectionFromSelect` /
`manufacturingPurchaseRecordBranchSelect` (exported) into `purchases.ts`
(metric now imports the latter two from purchases),
`manufacturingSumSelect` local in `finance-record-sources.ts`,
`manufacturingMetricBreakdownSelect` local in
`executive-metric-projections.ts`. Net prod TS delta −70 (2894→2824 in
`modules/manufacturing/server/src`); owner SELECT KPI neutral at 22 (relocated
definitions replace the deleted files' SELECTs). No production reference to
any deleted emitter file remains; the SQL text itself is unchanged at every
call site, so external consumers (collaboration/records/planning/finance
embedding `manufacturingMetricSource`/`manufacturingFinanceRecordSources`
text) still need native RD plans before that text can be retired — the
former source-read-scope surface is already native via
`nativeRecordsManufacturingSourceFragment` (`RECORDS_FRAG_MANUFACTURING_*`
kinds) in Records — lead-owned `retire.manufacturing`. Updated the
r17–r37 dedupe tests and `native-manufacturing-bom-transport.test.ts` in
`tests/unit/manufacturing/` to assert absence plus relocated-definition/call
presence, preserving every byte oracle (r35/r37 finance-file SHA pin
recomputed; r37 purchases SELECT count 2→6 for the relocated definitions).
Checks: `./node_modules/.bin/vitest run <22 dedupe/transport files>`
passed 100/100 and the 3 remaining manufacturing unit files passed 32/32;
`-p modules/manufacturing/server/tsconfig.json` passed; test-project tsc
shows only pre-existing out-of-scope errors (none referencing the round-17
files); `cargo check -p erpx-manufacturing-server --offline` passed
(2 pre-existing platform-runtime warnings);
`cargo test -p erpx-manufacturing-server --offline --test manufacturing_lots`
passed 13/13; `--lib wave3` passed 16/16. Native consumer verified
unchanged: `platform/composition/src/manufacturing_order_commands.rs` still
consumes `public::lots::{post_material_lots,post_output_lots}`. Lead-owned
E0308 at `tests/integration/manufacturing/rust-native-read-parity-postgres.test.rs:87`
not touched.

Retire-first round 18 at base `c9f2af6d983428e4236281ece77b75f9c4bfc07f`
(dirty tree, unrelated concurrent WIP preserved): deleted the zero-production-caller
TS wrappers `prepareManufacturingPostingProfile` / `decideManufacturingPostingProfile`
from `adapters/accounting.ts` (−5 incl. their now-unused schema/native-profile
imports) and their barrel export in `public/posting-profiles.ts` (−1); total prod
TS delta −6 (2824→2818 in `modules/manufacturing/server/src`). Grep audit before
deletion: no production importer in `modules`/`apps`/`products`/`platform` — the
posting-setup UI route already writes through `nativeAccountingProfileCommand`
(axum wave-3) and only reads `manufacturingPostingProfiles` + the two schemas.
`tests/integration/manufacturing/production.test.ts` (in scope) repointed its
eight create/review sites to `nativeManufacturingProfile('create'|'review', …)`
directly, preserving every status/receipt/version assertion. Remaining importer
is the out-of-scope mock entries in `tests/unit/planning/production-services.test.ts`
(lead-owned: drop the inert prepare/decide mock fns; test-project tsc shows no
error for them). Checks: `tsc -p modules/manufacturing/server/tsconfig.json` passed;
test-project tsc shows only pre-existing out-of-scope errors (none in this slice);
vitest `native-manufacturing-read-transport` + `native-manufacturing-bom-transport`
passed 29/29; `cargo check -p erpx-manufacturing-server --offline` passed
(2 pre-existing platform-runtime warnings);
`cargo test -p erpx-manufacturing-server --offline --test manufacturing_lots`
passed 13/13. Native lots consumer verified unchanged:
`platform/composition/src/manufacturing_order_commands.rs` still consumes
`public::lots::{post_material_lots,post_output_lots}`. Lead-owned E0308 at
`tests/integration/manufacturing/rust-native-read-parity-postgres.test.rs:87`
not touched.

Retire-first round 19 at base `c9f2af6d983428e4236281ece77b75f9c4bfc07f`
(dirty tree, unrelated concurrent WIP preserved): deleted seven never-called
repository methods from the live `ManufacturingProductionRepository` interface
in `application/production.ts` (`materialStock`, `lockIssueStock`,
`guardIssueStock`, `prepareStockIssue`, `guardIssueDate`,
`prepareOutputStock`, `guardOutputDate`; −7 TS LOC) and the unused
`holdingResources` import line plus the unused `planningPurchaseResourceRows`
import name in `adapters/purchases.ts` (−1 TS LOC). Total prod TS delta −8
from this slice (2818→2810 in `modules/manufacturing/server/src` before
concurrent WIP in the shared dirty tree). Grep audit before deletion:
each method name occurs exactly once in the live application (its interface
declaration; the issue/pass-qc/scrap/cancel branches fail closed with
`NATIVE_MANUFACTURING_REQUIRED` before any of them is reached), no in-scope
test references them, and the implementations live in the commerce/inventory
owners' `productionCommandSources` (out of scope; now excess spread members
of the live repository, retained for their own owners). The former legacy
test oracle kept its own application/interface copy and is now deleted
(−620 LOC, consumers zero); the six manufacturing-owner methods it shared via
`productionCommandSources` (`materialReservation`,
`guardCurrentMaterialReservation`, `lastReportActor`, `guardIndependentPass`,
`lastOutputReportActor`, `prepareReservationRelease`) and the live interface
entries for them were retained until that oracle was deleted (round 20
below; bound to `retire.manufacturing`), as are the inert
`activeChart`/`guardInventoryMapping`/`guardAccountCategory` accounting
interface entries asserted only by the out-of-scope planning mock. Retained
SQL-text emitters still need native RD plans before retirement. Native lots
consumer verified unchanged: `platform/composition/src/manufacturing_order_commands.rs`
still consumes `public::lots::{post_material_lots,post_output_lots}`.
Lead-owned E0308 at
`tests/integration/manufacturing/rust-native-read-parity-postgres.test.rs:87`
not touched.

Retire-first round 19 at base `c9f2af6d983428e4236281ece77b75f9c4bfc07f`
(dirty tree, unrelated concurrent WIP preserved): inlined the one-line
`clearCommandAssertions` forwarder in `adapters/purchases.ts` to the workflow
`clearWorkflowCommandAssertions` statement it wrapped (already imported there;
sole other caller `adapters/attachment-purchases.ts` now imports it directly),
de-exported internal-only `runOwnerUnitEffects` /
`manufacturingPurchaseSpecificationRows` / `manufacturingPurchaseOrderRows` /
`manufacturingPurchaseRecordRows` in `purchases.ts`, and removed the three row
names from `public/purchases.ts`. Prod TS delta for this slice −6
(`purchases.ts` 143→136, `attachment-purchases.ts` 32→33 for the new import;
owner total 2818→2805 in the shared dirty tree also includes a concurrent −7
`application/production.ts` interface trim outside this slice). Grep audit
before deletion: zero production importers of `clearCommandAssertions` outside
the two adapters, and zero external production consumers of the three row
names (internal composition via `manufacturingPurchaseScopedRows` unchanged,
byte-identical SQL text; r37 spec/order-row hash coverage now via the
scoped-rows entry). SELECT KPI neutral at 22. Retained emitters still need
native RD plans before retirement: `manufacturingJsonbAggSql` /
`manufacturingIdSelect` / `manufacturingProjectionFromSelect` /
`manufacturingPurchaseRecordBranchSelect` in `purchases.ts` and the
metric/record/finance SQL-text surfaces, plus the test-only
`adapters/native-accounting-profile.ts` client (172 LOC; sole consumer is the
in-scope integration suite via the out-of-scope `tests/support` accounting
config — repointing it to the UI wave-3 transport is lead-owned).
Checks: `tsc -p modules/manufacturing/server/tsconfig.json` passed; vitest
`tests/unit/manufacturing` passed 132/132 (25 files, incl. updated r37);
`cargo check -p erpx-manufacturing-server --offline` passed (2 pre-existing
platform-runtime warnings); `cargo test -p erpx-manufacturing-server
--offline --test manufacturing_lots` passed 13/13. Native lots consumer
verified unchanged: `platform/composition/src/manufacturing_order_commands.rs`
still consumes `public::lots::{post_material_lots,post_output_lots}`.
Lead-owned E0308 at
`tests/integration/manufacturing/rust-native-read-parity-postgres.test.rs:87`
not touched.

Retire-first round 20 at base `c9f2af6d983428e4236281ece77b75f9c4bfc07f`
(dirty tree, unrelated concurrent WIP preserved): deleted the nine remaining
dead members from the live repository interfaces — `materialReservation`,
`guardCurrentMaterialReservation`, `lastReportActor`, `guardIndependentPass`,
`lastOutputReportActor`, `prepareReservationRelease` from
`ManufacturingProductionRepository` (`application/production.ts`, −6) and
`activeChart`, `guardInventoryMapping`, `guardAccountCategory` from
`ManufacturingAccountingRepository` (`application/accounting.ts`, −2; the
`activeChart` segment shared line 1). Prod TS delta −8 (2805→2797 in
`modules/manufacturing/server/src`). Grep audit before deletion: scripted
body-usage scan shows both live application bodies call exactly the remaining
interface members and nothing else (`r.<member>` set == interface set in both
files after deletion); the issue/pass-qc/scrap/cancel branches still fail
closed with `NATIVE_MANUFACTURING_REQUIRED` before any removed member could
be reached. Implementations are deliberately retained: the six production
methods stay in `adapters/production-command-sources.ts`; the legacy oracle
declared its own interface copy in the former test bundle, now deleted
(−620 LOC, consumers zero; bom-transport report-actor assertions read the
impl file directly), and the three
accounting methods stay in the commerce/finance `manufacturingAccountingSources`
spreads (now excess spread members of the live repository, harmless at
runtime). The only new test-project tsc errors are two TS2353 excess-property
reports in the out-of-scope `tests/unit/planning/production-services.test.ts`
mock (`activeChart` line 18, `lastReportActor`/`lastOutputReportActor` facts
line 500), lead-owned: drop those inert mock members, bound to
`retire.manufacturing` (same precedent as rounds 11/15). Tests in scope needed
no change: no in-scope test references the removed members. Retained emitters
still need native RD plans before retirement: `manufacturingJsonbAggSql` /
`manufacturingPurchaseRecordBranchSelect` / `manufacturingIdSelect` /
`manufacturingProjectionFromSelect` in `purchases.ts` (also imported as
oracles by in-scope tests) and the metric/record/finance SQL-text surfaces,
plus the test-only `adapters/native-accounting-profile.ts` client (172 LOC;
sole consumer is the in-scope integration suite via the out-of-scope
`tests/support/native-account-sso.ts` config — repointing to the UI wave-3
transport needs that support-config change and actor-shape parity, lead-owned).
Checks: `tsc -p modules/manufacturing/server/tsconfig.json` passed; vitest
`tests/unit/manufacturing` passed 132/132 (25 files, `.scratch` excluded);
`cargo check -p erpx-manufacturing-server --offline` passed (2 pre-existing
platform-runtime warnings, none in the manufacturing crate);
`cargo test -p erpx-manufacturing-server --offline --test manufacturing_lots`
passed 13/13; test-project tsc shows only pre-existing out-of-scope errors plus
the two expected planning-mock TS2353s above (none in manufacturing paths from
this slice). Native lots consumer verified unchanged:
`platform/composition/src/manufacturing_order_commands.rs` still consumes
`public::lots::{post_material_lots,post_output_lots}`. Lead-owned E0308 at
`tests/integration/manufacturing/rust-native-read-parity-postgres.test.rs:87`
not touched.

Retire-first round 20 at base `c9f2af6d983428e4236281ece77b75f9c4bfc07f`
(dirty tree, unrelated concurrent WIP preserved): inlined the single-use
`remainingOperationalAttachmentTargetVersionGuard` /
`remainingOperationalAttachmentRecordVersionStep` helpers into
`OperationalAttachmentManufacturingFacts` (`adapters/attachments-operational-facts.ts`
47→9) and `ownerVersionGuard` / `ownerVersionStep` into
`attachmentServiceManufacturingFacts` (`adapters/attachments-service-facts.ts`
34→9), deleting the sole-entry `versionOwners`/`allowedTargets`/
`recordVersionTables` maps (their descriptor/422 branches were unreachable:
the sole allowed target is the sole table entry in each file). Prod TS delta
−63 (owner tree 2797→2734 in `modules/manufacturing/server/src`); SELECT KPI
neutral (no SQL text changed — the same native RD guard kinds
`MANUFACTURING_GUARD_ATTACHMENT_SPECIFICATION_VERSION` /
`MANUFACTURING_GUARD_ATTACHMENT_ORDER_VERSION` and caller-unit write plans
`MANUFACTURING_WRITE_SPECIFICATION_VERSION_STEP` /
`MANUFACTURING_WRITE_ORDER_VERSION_STEP` are called with identical args, and
non-supported targets still return null). Native consumers verified:
`modules/files/server/src/adapters/attachments/remaining-operational-policy.ts`
(`OperationalAttachmentManufacturingFacts`) and
`modules/files/server/src/adapters/attachments/service.ts`
(`attachmentServiceManufacturingFacts`) unchanged;
`platform/composition/src/manufacturing_order_commands.rs` still consumes
`public::lots::{post_material_lots,post_output_lots}`. Tests:
`tests/unit/manufacturing/native-manufacturing-guard-context.test.ts` gained
two behavioral cases (null for unsupported targets with no prepare; guard
plans through the stubbed native transport with the exact kind/scope;
versionStep prepares the exact native UPDATE) preserving every assertion
oracle. Checks: `tsc -p modules/manufacturing/server/tsconfig.json` passed;
vitest `tests/unit/manufacturing` passed 134/134 (25 files, incl. the 2 new
cases; 132 before this round); `cargo check -p erpx-manufacturing-server
--offline` passed (2 pre-existing platform-runtime warnings);
`cargo test -p erpx-manufacturing-server --offline --test manufacturing_lots`
passed 13/13. Test-project tsc shows only the pre-existing out-of-scope
errors from rounds 11–19 (planning/support/finance/brand fixtures, none
referencing the round-20 files). Retained emitters still need native RD
plans before retirement: `manufacturingJsonbAggSql` /
`manufacturingIdSelect` / `manufacturingProjectionFromSelect` /
`manufacturingPurchaseRecordBranchSelect` in `purchases.ts` and the
metric/record/finance SQL-text surfaces, plus the test-only
`adapters/native-accounting-profile.ts` client (172 LOC; repointing its
sole in-scope integration consumer to the UI wave-3 transport needs the
out-of-scope `tests/support/native-account-sso.ts` WAVE3 config — lead-owned).
Lead-owned E0308 at
`tests/integration/manufacturing/rust-native-read-parity-postgres.test.rs:87`
not touched.

Retire-first round 21 at base `c9f2af6d983428e4236281ece77b75f9c4bfc07f`
(dirty tree, unrelated concurrent WIP preserved): deleted the single-entry
`descriptors` map (incl. its unread read/write permission fields) in
`adapters/attachments-policy-facts.ts` (−1; the sole `production_run` case now
calls the native aliased-descriptor plan directly, null preserved otherwise);
inlined `manufacturingJournalLineSum` into its debit/credit sites in
`adapters/finance-record-sources.ts` (−5 incl. comment; `manufacturingSumSelect`
definition retained, SQL byte-identical, SELECT KPI neutral at 22); deleted the
always-null `referenceAtOverride` local in
`adapters/executive-metric-projections.ts` (−1, inlined as `null`); de-exported
six internal-only types with zero production/test callers
(`NativeManufacturingBoundary`, `PostingReferencesFacts`,
`NativeManufacturingPlan`, `ManufacturingOwnerWriteKind`,
`NativeManufacturingOwnerWriteError`, `NativeOwnerWriteMarker`; 0 LOC).
Prod TS delta −7 (2734→2727 in `modules/manufacturing/server/src`; a concurrent
writer's attachments-facts compaction in the same shared tree brought the
session-start 2797 to 2734 before this slice and is not claimed here).
Updated `read-tail-r16/r17/r18/r35/r37-dedupe.test.ts` (JournalLineSum absence +
expanded SumSelect sites; finance SHA pins recomputed to the round-21 hash).
Retained emitters still need native RD plans before retirement:
`manufacturingJsonbAggSql` / `manufacturingPurchaseRecordBranchSelect` /
`manufacturingIdSelect` / `manufacturingProjectionFromSelect` in `purchases.ts`
and the metric/record/finance SQL-text surfaces, plus the test-only
`adapters/native-accounting-profile.ts` client (lead-owned repoint). Checks:
`tsc -p modules/manufacturing/server/tsconfig.json` passed; vitest on the nine
touched/consumer suites (r16/r17/r18/r35/r37 dedupe, guard-context,
bom-transport, read-transport, lane-28) passed 76/76 (`.scratch` excluded);
`cargo check -p erpx-manufacturing-server --offline` passed (2 pre-existing
platform-runtime warnings); `cargo test ... --test manufacturing_lots` passed
13/13. Native lots consumer verified unchanged:
`platform/composition/src/manufacturing_order_commands.rs` still consumes
`public::lots::{post_material_lots,post_output_lots}` (lines 32-35, 1464, 1572).
Lead-owned E0308 at
`tests/integration/manufacturing/rust-native-read-parity-postgres.test.rs:87`
not touched.

Retire-first round 22 at base `c9f2af6d983428e4236281ece77b75f9c4bfc07f`
(dirty tree, unrelated concurrent WIP preserved): inlined the single-use
`profiles` / `contextKey` helpers and the `leases` lock sequence into
`manufacturingPostingProfiles` (`adapters/posting-profiles.ts` 42→38, −4;
same native `RD_ACCOUNTING_PROFILES_SOURCE` read, same sha256 contextKey
inputs via retained `authorityImage`, same lock/batch order) and inlined the
single-use `ENV` / `RESERVED_PORTS` constants in
`adapters/native-lane-28/client.ts` (−2; env key and reserved-port set
unchanged at their sole use sites). Prod TS delta −6 (2727→2721 in
`modules/manufacturing/server/src`); owner SELECT KPI neutral at 22 (no SQL
literal added or removed). No in-scope test pinned the removed helper names,
so no dedupe-test change was needed. Retained emitters still need native RD
plans before retirement: `manufacturingJsonbAggSql` /
`manufacturingPurchaseRecordBranchSelect` / `manufacturingIdSelect` /
`manufacturingProjectionFromSelect` in `purchases.ts` and the
metric/record/finance SQL-text surfaces (inlining their multi-site helpers
would raise the textual SELECT KPI, so they stay until RD plans replace the
surfaces), plus the test-only `adapters/native-accounting-profile.ts` client
(lead-owned repoint). Checks: `tsc -p modules/manufacturing/server/tsconfig.json`
passed; vitest `tests/unit/manufacturing` passed 134/134 (25 files);
`cargo check -p erpx-manufacturing-server --offline` passed (2 pre-existing
platform-runtime warnings); `cargo test -p erpx-manufacturing-server
--offline --test manufacturing_lots` passed 13/13. Native lots consumer
verified unchanged:
`platform/composition/src/manufacturing_order_commands.rs` still consumes
`public::lots::{post_material_lots,post_output_lots}`. Lead-owned E0308 at
`tests/integration/manufacturing/rust-native-read-parity-postgres.test.rs:87`
not touched.

Retire-first round 21 at base `c9f2af6d983428e4236281ece77b75f9c4bfc07f`
(dirty tree, unrelated concurrent WIP preserved): deleted
`adapters/attachment-read-sources.ts` (−21) after inlining its three helpers
byte-identically into its sole production caller `adapters/attachment-read.ts`
(+13 net: `isManufacturingAttachmentReadTarget` exported there,
`manufacturingAttachmentReadSourceLocks`/`manufacturingAttachmentReadSourceImage`
private), removed the `./adapters/attachment-read-sources` package export, and
repointed `public/attachment-read.ts` (`isManufacturingAttachmentReadTarget`)
to the adapter. Touched-file prod TS delta −8; owner tree 2727→2713 measured
across the slice including concurrent drift. Grep audit before deletion: zero
production importers outside manufacturing (sole external consumer
`modules/files/server` attachments service imports only
`public/attachment-read`, unchanged); native consumers verified —
`MANUFACTURING_RD_ATTACHMENT_SPECIFICATION_IMAGE`/`_SCENARIO_IMAGE`/`_ORDER_IMAGE`
and `MANUFACTURING_LOCK_ATTACHMENT_SOURCES` plan through the Rust registry in
`public/native_command.rs`, `manufacturingPurchaseSourceReadLocks` unchanged.
Updated `read-tail-r18/r20/r21/r22/r24/r25/r27-dedupe.test.ts` and
`native-manufacturing-bom-transport.test.ts` to read `attachment-read.ts` and
assert the retired file's absence, preserving every kind/absence oracle;
SELECT KPI neutral at 22 (no SQL text moved — native plans carry it).
Retained emitters still need native RD plans before retirement:
`manufacturingJsonbAggSql`/`manufacturingIdSelect`/
`manufacturingProjectionFromSelect`/`manufacturingPurchaseRecordBranchSelect`
in `purchases.ts` and the metric/record/finance SQL-text surfaces, plus the
test-only `adapters/native-accounting-profile.ts` client (172 LOC; repointing
its sole in-scope integration consumer to the UI wave-3 transport needs the
out-of-scope `tests/support/native-account-sso.ts` WAVE3 config — lead-owned).
Stale `apps/manufacturing/turbo.json` `@source` entries for the deleted file
are lead-owned regen (outside allowedPaths). Checks:
`tsc -p modules/manufacturing/server/tsconfig.json` passed; vitest
`tests/unit/manufacturing` passed 134/134 (25 files, `.scratch` excluded);
`cargo check -p erpx-manufacturing-server --offline` passed (2 pre-existing
platform-runtime warnings); `cargo test -p erpx-manufacturing-server
--offline --test manufacturing_lots` passed 13/13. Native lots consumer
verified unchanged: `platform/composition/src/manufacturing_order_commands.rs`
still consumes `public::lots::{post_material_lots,post_output_lots}`.
Lead-owned E0308 at
`tests/integration/manufacturing/rust-native-read-parity-postgres.test.rs:87`
not touched.

Retire-first round 23 at base `c9f2af6d983428e4236281ece77b75f9c4bfc07f`
(dirty tree, unrelated concurrent WIP preserved): deleted the redundant
`void eventScope;` statement in `native-command-commit.ts` and its
never-read `flushEffects` result collection (`Promise<SqlResult[]>` →
`Promise<void>`; both call sites already discarded it, `SqlResult` import
dropped) (−3); inlined the single-use `MAX_READ_SQL`/`MAX_GUARD_SQL`
constants at their sole sites in `native-manufacturing-read.ts`
(`16 * 1024` default, `24576` guard bound unchanged) (−3); inlined the
two-caller `approvedSpecGuard`/`independentQcGuard` helpers into
`guardScenarioSpecification`/`guardRecommendationSpecification`/
`guardIndependentPass`/`guardIndependentFail` in
`production-command-sources.ts` (identical native guard kinds/args) (−2);
deleted the misplaced duplicate doc comment above `post` in
`native-owner-write.ts` (−1). Prod TS delta −9 (2713→2704 in
`modules/manufacturing/server/src`, measured across this slice only);
owner SELECT KPI neutral at 22 (no SQL literal added or removed). Updated
the `COMMAND_CALLER_SHA256` pins in `read-tail-r35/r37-dedupe.test.ts` to
the recomputed hash of `production-command-sources.ts`. Retained emitters
still need native RD plans before retirement:
`manufacturingJsonbAggSql`/`manufacturingIdSelect`/
`manufacturingProjectionFromSelect`/`manufacturingPurchaseRecordBranchSelect`
in `purchases.ts` and the metric/record/finance SQL-text surfaces, plus the
test-only `adapters/native-accounting-profile.ts` client (172 LOC;
lead-owned repoint — needs out-of-scope `tests/support/native-account-sso.ts`
WAVE3 config). Checks: `tsc -p modules/manufacturing/server/tsconfig.json`
passed; vitest `tests/unit/manufacturing` passed 134/134 (25 files,
`.scratch` excluded); `cargo check -p erpx-manufacturing-server --offline`
passed (2 pre-existing platform-runtime warnings);
`cargo test -p erpx-manufacturing-server --offline --test manufacturing_lots`
passed 13/13. Native lots consumer verified unchanged:
`platform/composition/src/manufacturing_order_commands.rs` still consumes
`public::lots::{post_material_lots,post_output_lots}` (lines 32-35, 1464,
1572). Lead-owned E0308 at
`tests/integration/manufacturing/rust-native-read-parity-postgres.test.rs:87`
not touched.

Retire-first round 24 at base `c9f2af6d983428e4236281ece77b75f9c4bfc07f`
(dirty tree, unrelated concurrent WIP preserved): inlined the single-use
`currentPlanningSpecification` into its sole call in
`withManufacturingPurchasedCommand` (`adapters/purchases.ts`, −5; identical
`MANUFACTURING_RD_PURCHASE_APPROVED_SCENARIO`/`_RECOMMENDATION` probe, kind
guard and 409 preserved at the call site), inlined
`manufacturingAttachmentReadSourceLocks` into its sole batch in
`adapters/attachment-read.ts` (−3; same
`manufacturingPurchaseSourceReadLocks(database,true)` +
`MANUFACTURING_LOCK_ATTACHMENT_SOURCES` lock order), inlined the wave3
`client()` config read into `nativeAccountingProfileCommand` (−5 incl.
blank line; same `ERPX_NATIVE_MANUFACTURING_WAVE3_CONFIG` read, undefined
when unset), and de-exported the internal-only
`nativeManufacturingWave3Configuration` and both `directHttp` transports
(bom/planning UI clients; 0 LOC). Prod TS delta −13 (6776→6763 in
`modules/manufacturing/server/src` + `modules/manufacturing/ui/src`);
owner SELECT KPI neutral at 22 (no SQL literal added or removed). Grep
audit before deletion: the removed helper names have zero production/test
consumers outside their defining files (remaining mentions are Rust doc
comments in the SHA-pinned `native_command.rs` and historical notes
above); `directHttp`/`nativeManufacturingWave3Configuration` likewise
occur only in their defining files (sole callers are the in-file client
defaults/config read). Retained emitters still need native RD plans
before retirement: `manufacturingJsonbAggSql`/`manufacturingIdSelect`/
`manufacturingProjectionFromSelect`/`manufacturingPurchaseRecordBranchSelect`
in `purchases.ts` and the metric/record/finance SQL-text surfaces, plus
the test-only `adapters/native-accounting-profile.ts` client (lead-owned
repoint) and the oracle-only `productionCommandSources` methods retained
for the `tests/support` legacy oracle (lead-owned repoint, bound to
`retire.manufacturing`). Checks: `tsc -p modules/manufacturing/server/tsconfig.json`
passed with no errors; `tsc -p modules/manufacturing/ui/tsconfig.json`
shows no manufacturing errors (brand dirty-WIP errors only);
vitest `tests/unit/manufacturing` passed 134/134 (25 files, `.scratch`
excluded); `cargo check -p erpx-manufacturing-server --offline` passed
(2 pre-existing platform-runtime warnings);
`cargo test -p erpx-manufacturing-server --offline --test manufacturing_lots`
passed 13/13. Native lots consumer verified unchanged:
`platform/composition/src/manufacturing_order_commands.rs` still consumes
`public::lots::{post_material_lots,post_output_lots}` (lines 35, 1464,
1572). Lead-owned E0308 at
`tests/integration/manufacturing/rust-native-read-parity-postgres.test.rs:87`
not touched.

Retire-first round 25 at base `11a218e9bd4ce583b1c218d40344304ed67c9c6e`
(dirty tree, unrelated concurrent WIP preserved): deleted the six dead
`productionCommandSources` methods retained since round 20 for the former
test oracle — `materialReservation`, `guardCurrentMaterialReservation`,
`lastReportActor`, `guardIndependentPass`, `lastOutputReportActor`,
`prepareReservationRelease` — plus the now-unused `latestReportActor`
helper (`adapters/production-command-sources.ts` 64→55, −9). The oracle
bundle is gone, so the retention reason no longer holds: a member-level
grep audit (manufacturing/commerce/inventory/files/finance/planning
production, `tests/support`, in-scope unit/integration) shows zero callers
for all six (live application bodies call `currentReportActor` /
`guardIndependentFail` only; issue/pass-qc/scrap/cancel fail closed with
`NATIVE_MANUFACTURING_REQUIRED` in `application/production.ts` before any
removed member could be reached, and the planning scenario body calls
none of them). Prod TS delta −9 (owner tree 2435→2426 in
`modules/manufacturing/server/src`); owner SELECT KPI neutral at 10 (no
SQL literal added or removed — the deleted methods planned through the
native registry, which is unchanged). Updated
`native-manufacturing-bom-transport.test.ts` report-actor describe to
assert the latest-actor TS callers' absence while keeping the
byte-identical `RD_REPORT_ACTOR_LATEST`/`RD_REPORT_ACTOR_VERSION`
registry pins and the live `currentReportActor` →
`report-actor-version` pin; recomputed the `COMMAND_CALLER_SHA256` pins
in `read-tail-r35/r37-dedupe.test.ts` (prior pin was already stale at
HEAD after the scrap-branch deletion). The native-accounting-profile
repoint needs no action in this slice: `adapters/native-accounting-profile.ts`
is already deleted and the in-scope integration consumer already imports
`nativeAccountingProfileCommand` from the UI wave-3 transport
(`tests/integration/manufacturing/production.test.ts`). Retained with no
TS caller, Rust-owned for the lead to classify under `retire.manufacturing`:
the `RD_MATERIAL_RESERVATION`, `RD_REPORT_ACTOR_LATEST` and
`GUARD_CURRENT_MATERIAL_RESERVATION` registry entries in
`public/native_command.rs` and the `order.reservation-release` owner-write
kind in `domain/owner_write_wave3.rs` (the `guard-independent-qc` kind
stays live via `guardIndependentFail`). Checks:
`tsc -p modules/manufacturing/server/tsconfig.json` passed; vitest on the
five touched/consumer suites (bom-transport, r20/r35/r37 dedupe,
read-transport) passed 43/43; full `tests/unit/manufacturing` vitest
directory run 141 passed / 13 failed with this slice vs 139/15 at the
same dirty tree with the slice stashed (zero regressions; the slice fixes
the two stale r35/r37 SHA pins; remaining failures are pre-existing —
stale SELECT-KPI pins expecting 12/22 vs actual 10 in r19/r24/r25/r28/
r32/r36/r38/r39, guard-context cases, r38/r39/r40 cross-owner pins against
concurrent dirty-tree edits, and `.rs` files the directory run collects
as vitest suites); `cargo check -p erpx-manufacturing-server --offline`
passed (2 pre-existing platform-runtime warnings);
`cargo test -p erpx-manufacturing-server --offline --test manufacturing_lots`
passed 13/13; planning consumer
`tests/unit/planning/production-services.test.ts` 148/149 with the sole
failure the pre-existing native-unavailable surface case recorded at
HEAD. Native lots consumer verified unchanged:
`platform/composition/src/manufacturing_order_commands.rs` still consumes
`public::lots::{post_material_lots,post_output_lots}` (lines 35, 1464,
1572).

Retire-first round 26 (registry classification for the four entries retained
at round 25): deleted all four — `RD_MATERIAL_RESERVATION`,
`RD_REPORT_ACTOR_LATEST`, `GUARD_CURRENT_MATERIAL_RESERVATION` from
`public/native_command.rs` (PLANS 86→84, GUARDS 10→9) plus their TS allowlist
members in `adapters/native-manufacturing-read.ts`, and
`order.reservation-release` from `domain/owner_write_wave3.rs`,
`adapters/owner_write_wave3_postgres.rs` (`kind_sql` arm) and the
`native-owner-write.ts` union. Callerless proof: exact-wire grep over
modules/apps/platform/products/tests finds no producer or caller (TS
`materialReservation`/`lastReportActor`/`guardCurrentMaterialReservation`/
`prepareReservationRelease` deleted in round 25; live TS uses plural
`material-reservations` and `report-actor-version`); Rust production code
referenced the kinds only through registry dispatch and tests. Native-covered:
`platform/composition/src/manufacturing_order_commands.rs` executes the
order+product reservation read with inline currency check (Issue pre-read,
lines 1001–1026), the latest-report-actor query (lines 876, 1194), the
current-reservation predicate as the Issue consume guard (lines 1371–1385),
and the reservation release on Cancel (lines 1352–1365) — none via these
registry kinds. `guard-independent-qc` stays live via `guardIndependentFail`
(round 25). Updated pins: `native_command.rs` count/SQL tests,
`native_command_sql.rs` optional-branch test, both owner-write registry
tests, `native-manufacturing-bom-transport.test.ts` (latest-actor absence
pins), `read-tail-r22-dedupe.test.ts` (PLANS.len() 84).

Producer parity suite `manufacturing.rust-manufacturing-lots.unit`
(`tests/unit/manufacturing/rust-manufacturing-lots.test.rs`, 13 cases) is registered
in `tests/catalogue/suite-manifest.json` and the owner Cargo manifest.

## Next action for the lead

Bind `migrate.manufacturing.production-lots` to `retire.manufacturing` and record
it as integrated/migrated against `3627d7986a` (or as closed by the already
migrated `migrate.manufacturing.order-material-lifecycle`), with the checks
above. Keep `acceptance:false`; full acceptance stays deferred.
