# `migrate.manufacturing.production-oracles` — precise cutover / blocker spec

Status: **implementation committed and pushed; migration gate blocked; acceptance deferred.**
This slice is a test-oracle relocation only — it does not change a production writer,
a native route or a presenter. The gate cannot close until the owner's TypeScript
writes are retired by `retire.manufacturing`.

> OCW770 re-scope at `a9c56a619ea31648a31c0693429ea46194a2d223` (2026-12-13): the
> `18.6` client assertion below is fixed in `production.test.ts` (now accepts any
> `18.x`, matching `tests/support/postgres-templates.ts:61-64`). The remaining
> native issue/pass-QC rewrite is **re-scoped, not done**: it needs paths outside
> this claim (see the OCW770 section at the end of this file).

## Identity and source

- Task: `migrate.manufacturing.production-oracles`, goal `G3`, owner `manufacturing`,
  workstream `S08`, plan `docs/production-plan.md#rust-migration-current`.
- Claim held for this verification: `runId=run-20261123-e`, `agentId=worker-manuO`
  (do not mutate ledger or push; no claim was modified in this run).
- Implemented and pushed SHA (identical): `d5318121503beef1a515acf009f60a6fe40f3e0b`
  (`test(manufacturing): native-order production oracles`, 10 files, 752 insertions,
  13 deletions). It is an ancestor of HEAD.
- HEAD at first read: `8785f0f3f801919cbad372acdc6145b1f487184a`; the lead
  advanced HEAD and the verified remote to
  `a5598fdd59a8a172530955a6fd31a9f81cdeac8c` on `codex/rust-backend-migration`
  before this spec was finished (no source change by this worker).
- Ledger revision 6037→6041 during reads; `validate` returned `{"valid":true}`.

## What the slice changed (all inside the held paths)

- `tests/integration/manufacturing/production.test.ts` — production cases now
  import native `@erpx/manufacturing-server/public/production` directly
  (`changeManufacturingOrder`, `productionDetail`); the former test-only oracle
  bundle was deleted (−620 LOC, consumers zero). Inventory count and initial
  physical stock imports still come from
  `../../support/manufacturing/legacy-count/*`.
- `tests/support/manufacturing/legacy-count/{inventory-counts,manufacturing-initial-physical-stock-count}.ts`
  — test-only copies kept so the suite keeps exercising the original legacy
  behavior without importing the production TS modules.

No file under `modules/manufacturing/ui/**` or
`modules/manufacturing/server/src/**` was changed by this slice.

## Four cutover layers — not applicable to this slice

The production route was already cut over to the native order command by
`migrate.manufacturing.order-material-lifecycle` and
`migrate.manufacturing.production-lots` (see
`tests/unit/manufacturing/production-lots-cutover.spec.md`): the Next route POST
dispatches issue/pass-QC/cancel/scrap to the native axum command and fails closed
with 503; no TypeScript lot-writer fallback remains. This packet only relocates
test oracles, so it introduces no new owner package, native client, route or
presenter change. No workplace presenter reads the relocated sources.

## Blocker: retirement KPI cannot go strictly lower

The coordinator migration gate rejects `migrated` without a passed retirement
check whose `after < before` (`RETIREMENT_KPI_REQUIRED`,
`scripts/testing/rust-migration-work.ts:384`); a non-zero `after` also requires a
covering `retire.<owner>*` task (`RETIRE_TASK_REQUIRED`, line 408).

- The KPI glob is `packages/server-*/src/**/*.ts`. Files under `tests/support/**`
  are **not counted**. Moving oracles into `tests/support` therefore leaves the
  owner count flat for this slice: its own `retirement:ts-statements` delta is 0.
- Measured counts (ts-statements = INSERT/UPDATE/DELETE/SELECT in the owner glob):
  - at implemented SHA `d5318121`: manufacturing **185** statements / **23** writes;
  - at HEAD `a5598fdd5` (and already at `8785f0f3f`): manufacturing **160**
    statements / **0** writes; the drop came from other workers' owner-wave
    cutovers, not from this slice.
  - global `ts-writes` at HEAD is 0.
- `retire.manufacturing` is the deferral target. Its current ledger state is
  `blocked` (recovered handoff: lease `run-d` expired; WIP preserved), with a last
  recorded owner `retirement:ts-writes` **23 → 19** at `321242f3b` and a next action
  noting native cutover still awaits its mount. It owns the deletion of the
  remaining production TS writers that will produce the strictly-lower count.

## Retained legacy

- Former 8-file legacy production bundle — **deleted** (−620 LOC, consumers
  zero); the suite imports native `@erpx/manufacturing-server/public/production`.
  `tests/support/manufacturing/legacy-count/**` — test-only oracle copies;
  removal condition: replace with native-seeded fixtures when
  `retire.manufacturing` deletes the corresponding production TS modules.
- No production TS writer is retained by this slice; the owner writers are the
  scope of `retire.manufacturing`.

## Verification

Passed at the implemented SHA `d5318121` (already recorded in the ledger checks):

- `ERPX_TEST_PG_BIN=/opt/homebrew/opt/postgresql@18/bin bun run test:integration -- --suite=manufacturing.production.integration` — **40/40**.
- `bunx tsc --noEmit -p tsconfig.json` — passed.
- `bunx tsc -p tests/config/tsconfig.json --noEmit` — passed.
- `bun run structure:check` — passed.
- `bunx vitest run tests/unit/planning/production-services.test.ts tests/unit/manufacturing/native-manufacturing-bom-transport.test.ts` — **164/164**.

Re-run at `8785f0f3f` (still current for these checks at `a5598fdd5`; all failures traced to concurrent WIP
or missing lane environment, not to this slice):

- `bun scripts/testing/rust-migration-work.ts validate` — `{"valid":true}`.
- `bun run structure:check` — **fail**, `TEST_INVENTORY_MISMATCH` for nine
  unregistered test files owned by Finance/POS/Work Projection/Shared-runtime
  workers (paths not in this claim).
- `bun run test:integration -- --suite=manufacturing.production.integration` —
  **fail**, same catalogue validation error before any test executes. Bypassing
  the validator with the harness vitest config reproduced all **40** cases failing
  in fixture setup on `NATIVE_COMMERCE_WAREHOUSE_UNAVAILABLE`
  (`ERPX_NATIVE_COMMERCE_WAVE2_CONFIG` is absent from local env; it is only
  supplied by `scripts/testing/boot-suite-composition.ts:415` for a different
  suite). This is the same pre-existing lane-env gap recorded on
  `retire.manufacturing`.
- `bunx tsc --noEmit -p tsconfig.json` and `bunx tsc -p tests/config/tsconfig.json --noEmit`
  — **fail** on unrelated concurrent WIP:
  `modules/commerce/server/src/adapters/native-quality-product.ts:206` (`TS2322`)
  and `tests/unit/assets/native-assets-transport.test.ts:81` (`TS2783`).
- Targeted unit suites via `tests/config/vitest.unit.config.mts` — **161/162
  passed**; the single failure is a fail-closed 503 from a missing native config,
  not an oracle assertion (recorded 164/164 at `d5318121` under a configured lane).
- Latent env drift to note: `tests/integration/manufacturing/production.test.ts:1208`
  still asserts `pg_dump --version` contains `18.6`, while the installed client is
  18.7 (the operator already relaxed `tests/support/postgres-templates.ts` to
  accept 18.x in uncommitted WIP). Align this assertion when the lane env is
  restored; not changed in this verification to avoid overlapping other WIP.

## Next action for the lead

1. Do **not** transition this packet to `migrated`. Record
   `retireTaskId=retire.manufacturing` on `migrate.manufacturing.production-oracles`
   and keep it `in_progress`/`blocked`; keep `acceptance:false`.
2. Resolve `retire.manufacturing`'s own blocker (native cutover mount), let it
   delete the owner TS writers and record a strictly-lower `retirement:ts-statements`
   check (target `after: 0`), then attach to this packet a fresh passed retirement
   check with `before > after` at the post-retirement implementation SHA before
   closing it.
3. Before re-running catalogue-gated checks, have the lead reconcile the other
   workers' unregistered test files, restore the native Commerce lane env, and
   align the `18.6` client-version assertion; then re-confirm 40/40 and 164/164.
4. Full acceptance stays deferred to `A1` after `G5`.

## OCW770 re-scope at `a9c56a619` (2026-12-13) — native issue/pass-QC not driven yet

Outcome for this bounded lane (`migrate.manufacturing.production-oracles`, allowlist
`tests/integration/manufacturing/**`, `tests/unit/planning/**`, `tests/support/**`,
`modules/manufacturing/ui/**`, `modules/manufacturing/server/src/**`):
**re-scoped, not completed.** No ledger, Git, composition, gateway or catalogue file
was touched.

What changed in this lane:

- `tests/integration/manufacturing/production.test.ts:1264` — `pg_dump`/`pg_restore
  --version` now asserts `/\(PostgreSQL\) 18\.\d+/` instead of the literal `18.6`;
  installed client is 18.7 (`/opt/homebrew/opt/postgresql@18/bin/pg_dump --version`).
  This is the latent drift flagged above; the template gate already accepts any
  `18.x` (`tests/support/postgres-templates.ts:61-64`).
- This spec — re-scope record only. Purchase/supply coverage is unchanged: the
  suite still imports `tests/support/manufacturing/legacy-count/**` (14 imports).
- `tests/support/manufacturing/legacy-count/inventory-counts.ts` — the `can*Counts`
  helpers were re-exported but never imported locally (`TS2304` at `:106,149,152,213`);
  they are now imported from `@erpx/inventory-server/domain/counts` and re-exported
  as local bindings.
- `tests/support/manufacturing/legacy-count/manufacturing-initial-physical-stock-count.ts`
  — `manufacturingInitialPhysicalStockCountImage` is no longer exported by the
  inventory adapter (privatized in `44da979706`); the support copy now defines the
  same helper locally via `nativeInventoryReadFirst` (relative-import precedent:
  `tests/support/inventory/legacy-transit-writer.ts:2`).

Why the remaining cases cannot be rewritten to native inside this claim:

- At `a9c56a619` the suite has 38 `it(` cases. Native-owned action literals are
  used throughout (`issue` ×16, `pass-qc` ×14, `cancel` ×7, `scrap` ×2), alongside
  retained TS actions (`reserve` ×18, `report` ×16, `fail-qc` ×4, `rework` ×2,
  `complete-operation` ×3). The retained application fails closed for the native
  four: `modules/manufacturing/server/src/application/production.ts:89-98` throws
  `503 NATIVE_MANUFACTURING_REQUIRED`; the unit oracle asserts the same at
  `tests/unit/planning/production-services.test.ts:504-506` and `:337-340`.
- The live route dispatches those four over HTTP:
  `modules/manufacturing/ui/src/routes/api/v1/holdings/[holdingSlug]/production/route.ts:79-95`
  via `nativePlanningCommand`, whose client requires `ERPX_NATIVE_PLANNING_CONFIG`
  (`modules/manufacturing/ui/src/public/native-planning-workspace-page.ts:64-68`)
  and an actor with `authority` + `iam` (`:45-55`, `:82-102`). The test proxy in
  `tests/support/native-account-sso.ts` publishes many native configs but **not**
  `ERPX_NATIVE_PLANNING_CONFIG` (only `ERPX_NATIVE_MANUFACTURING_*` at `:378`,
  `:425-439`), and fixture actors from `expenseFixture` carry no such session
  authority (the suite already fabricates one only for the wave-3 profile call at
  `production.test.ts:19-25`).
- The native HTTP command is composition-owned and company-pinned:
  `platform/composition/src/manufacturing_order_commands.rs:2004-2011` rejects any
  session company != the registered target company `MANUFACTURING_SCOPE_REQUIRED`;
  targets are mounted from the static `financeJournalReads` config
  (`platform/composition/src/private_development_api.rs:12463-12472`), which the
  test proxy registers as `acme-co` (`tests/support/native-account-sso.ts:171`),
  while suite fixtures use ephemeral companies. Fixing that (disposable-company
  target, suite in `COMPOSITION_SUITES`, planning-config publication, real fixture
  sessions) needs `platform/composition/**` and `scripts/testing/**` — outside
  this allowlist, so per the lane rules this lane STOPs there.
- The registered suite cannot run at `a9c56a619` regardless:
  `bun run test:integration -- --suite=manufacturing.production.integration` fails
  in catalogue validation (`TEST_INVENTORY_MISMATCH`,
  `scripts/testing/catalogue.ts:239`) because the dirty tree carries another
  worker's uncommitted POS suite in `tests/catalogue/suite-manifest.json`
  (+98 lines) whose file `tests/unit/pos/native-pos-work-reads-transport.test.rs`
  is untracked and filtered out of discovery (`catalogue.ts:86-88`). Direct-vitest
  bypass also fails at startup (`No test files found` + vite
  `code.charCodeAt is not a function` masking the underlying startup error) for
  both `production.test.ts` and `business-scheduled-production.test.ts`.
- `COMPOSITION_SUITES` in `scripts/testing/test.ts:110` excludes this suite, so
  `ERPX_TEST_NATIVE_COMPOSITION=1` fails closed unsupported (`test.ts:197`);
  the suite only gets the account-proxy cohort (`test.ts:244`).

Checks run in this lane (see the lane `REPORT.md` for exact output):

- `bun scripts/testing/rust-migration-work.ts validate` — `{"valid":true}`.
- `bun run test:integration -- --suite=manufacturing.production.integration` —
  blocked before execution by the catalogue mismatch above (outside allowlist).
- Direct integration vitest bypass — blocked at startup as above.
- `tests/unit/planning/production-services.test.ts` via the unit config —
  **148/149 passed**; the one failure is pre-existing and unrelated
  (`production-services.test.ts:180`, "`headers` was called outside a request
  scope" instead of the expected native-unavailable 503; the same 148/149 is
  recorded in commit `795cf2e273`).

Next action for the lead (all outside this lane's allowlist):

1. Reconcile the POS catalogue WIP, then re-run the registered suite and fix the
   integration startup masking error in the harness.
2. Decide the native-drive mechanism for disposable fixture companies: either
   teach the composition manufacturing-order target to accept the session company
   (instead of the static `acme-co` pin), or register this suite in
   `COMPOSITION_SUITES` with a per-suite binary/config. Then publish
   `ERPX_NATIVE_PLANNING_CONFIG` in the test proxy, mint real fixture sessions
   (precedent `fixtureNativeSession`, `tests/support/helpers/expense-fixture.ts:207-221`),
   and rewrite only the `issue`/`pass-qc`/`cancel`/`scrap` calls in
   `production.test.ts` to that transport, keeping the legacy-count
   purchase/supply cases unchanged.
3. Keep `acceptance:false`; do not transition this packet to `migrated` until
   `retire.manufacturing` lands a strictly lower retirement check (above).

## OCW909 re-scope at `ce700c810068ae51ae05abcae71944288573610c` (2026-12-13)

Outcome for this bounded lane: **re-scoped with the 148/149 unit failure fixed
in-lane; registered suite NOT green for three outside-allowlist reasons, each
now pinpointed.** HEAD verified equal to the lane base
`ce700c810068ae51ae05abcae71944288573610c` before editing. Purchase/supply
coverage is untouched: `production.test.ts` was not edited, so the
`tests/support/manufacturing/legacy-count/**` imports and the retained
`reserve`/`report`/`fail-qc`/`rework`/`complete-operation` TS actions keep
their exact current coverage.

What changed in this lane (both inside the held paths):

- `tests/unit/planning/production-services.test.ts` — the pre-existing 148/149
  failure is fixed. The dedicated-page test at `:180` called the page outside a
  Next request scope, so `headers()` (`page.tsx:13`) threw the raw
  `next-dynamic-api-wrong-context` error instead of the expected
  `503 NATIVE_MANUFACTURING_UNAVAILABLE`. The file now mocks `next/headers`
  (the precedent used by dozens of unit suites, e.g.
  `tests/unit/manufacturing/native-manufacturing-bom-transport.test.ts:5`) and
  mocks the native posting-prerequisites adapter boundary
  (`nativeManufacturingPostingPrerequisites`, which the catch-all GET at
  `route.ts:14` now calls directly) onto the same hoisted port mock the
  Finance prerequisites port already used. Result: **149/149**.

Why the registered suite is still not green (all outside this allowlist):

1. **The ephemeral test binary cannot be rebuilt at HEAD.** The account proxy
   spawns `target/debug/erpx-server` (`tests/support/native-account-sso.ts:176`).
   A plain default-feature build overwrites it without the `private-api`
   subcommand (`platform/composition/src/main.rs:162`, gated on
   `private-field-api`; the probe/rebuild guard exists only in
   `scripts/testing/boot-suite-composition.ts:394-436`, not in the account
   proxy). Rebuilding with `--features private-field-api` (or
   `private-development-api`) at `ce700c81` **fails with 5× E0308** in
   `platform/composition/src/pms_import_http.rs:330,605,730,937,986` — that file
   is composition-owned and outside this claim. As an environment repair only
   (ignored build output, no source change), the binary was restored from a
   snapshot build of `32368be485`; it contains the
   `runtime/control-plane-read-port` route the original 14:16 binary lacked
   (the first registered run failed at `production.test.ts:105` →
   `planRuntimeControlPlane` `RUNTIME_CONTROL_PLANE_READ_FAILED`, because the
   stale binary 404s that route). The lead must fix `pms_import_http.rs` and
   rebuild with `--features private-field-api`; until then the test binary
   necessarily skews from HEAD sources.
2. **Catalogue validation is red from concurrent lanes.**
   `bun run test:integration -- --suite=manufacturing.production.integration`
   and `bun run structure:check` now fail at
   `scripts/testing/catalogue.ts:239` with `TEST_INVENTORY_MISMATCH` for
   `tests/unit/pos/owner-projection-fragments-native.test.ts` and
   `tests/unit/pos/read-tail-r47-addon-dedupe.test.ts` (other workers'
   unregistered files; `tests/catalogue/**` is forbidden here). The first run
   of this lane (~15:54) passed catalogue and reached execution; the mismatch
   appeared afterwards from concurrent WIP in the shared checkout.
3. **Native issue/pass-QC dispatch is still composition-blocked.** The suite
   calls the TS application (`modules/manufacturing/server/src/application/production.ts:89-98`,
   503 `NATIVE_MANUFACTURING_REQUIRED` for the native four). Driving the native
   HTTP command additionally needs: `ERPX_NATIVE_PLANNING_CONFIG` publication
   (not present in `tests/support/native-account-sso.ts`; client at
   `modules/manufacturing/ui/src/public/native-planning-workspace-page.ts:64-68`),
   real session-cookie proof (`account_inbound_http.rs:68`), and — fatally —
   the registered-company pin: `selected_company_target` returns the sole
   `acme-co` target (`platform/composition/src/http_scope.rs:14-51`), then
   `platform/composition/src/manufacturing_order_commands.rs:2004-2011`
   rejects any session company ≠ that target, while fixtures use ephemeral
   `expense-<uuid>` companies (`fixtures/expenses/company.ts:6`). Admitting
   the session company under `Profile::Test` (the wave3 allow-default
   precedent) is a `platform/composition/**` change, outside this claim, so
   per the lane rules this part STOPs here. `COMPOSITION_SUITES`
   (`scripts/testing/test.ts:110`) also excludes this suite.

Diagnostic evidence (not a registered-suite result): with the restored
snapshot binary and harness-equivalent env, a direct vitest run of
`production.test.ts` executed all 40 cases (2 passed / 38 failed); failures
are dominated by fixture-setup native planning errors (23×
`NativeCommerceReadError` unavailable, 7× `CROSS_DATABASE_TRANSACTION`, 3×
commerce read could not be planned) consistent with binary/source skew from
blocker 1. The two passes are the source-lease observation case and the
1059 orphan-marker case. This run does not establish suite parity either way.

Checks run in this lane (see the lane `REPORT.md`):

- `bun scripts/testing/rust-migration-work.ts validate` — `{"valid":true}`.
- `tests/unit/planning/production-services.test.ts` — **149/149** (was 148/149).
- Registered suite — blocked by catalogue mismatch (blocker 2) after an
  initial run that reached execution and failed in `beforeAll` migration
  planning on the stale binary (blocker 1).
- `cargo build -p erpx-platform-composition --bin erpx-server` (default
  features) — succeeded; with `--features private-field-api` /
  `private-development-api` — **fails**, 5× E0308 `pms_import_http.rs`
  (blocker 1). Snapshot build of `32368be485` with `private-field-api` —
  succeeded, binary restored to `target/debug/erpx-server`.
- `tsc` (root and tests project) — fail on pre-existing other-owner errors
  (75 tests-project errors, 3 root errors at last count; none in this lane's
  edited file).
- `bun run structure:check` — blocked by the same catalogue mismatch.

Next action for the lead (all outside this lane's allowlist):

1. Fix `platform/composition/src/pms_import_http.rs` (5× E0308), rebuild
   `erpx-server` with `--features private-field-api`, and consider porting
   the `binaryLacksPrivateApi` probe from `boot-suite-composition.ts:394`
   into `tests/support/native-account-sso.ts` so a default-feature overwrite
   fails loudly instead of masking as suite-startup 503s.
2. Reconcile the POS catalogue WIP, then re-run the registered suite.
3. Decide the Test-profile company admission for
   `manufacturing_order_http_router` (session company instead of the static
   `acme-co` pin), publish `ERPX_NATIVE_PLANNING_CONFIG` in the test proxy,
   mint real fixture sessions, and only then rewrite the
   `issue`/`pass-qc`/`cancel`/`scrap` calls in `production.test.ts`.
4. Keep `acceptance:false`; do not transition this packet to `migrated` until
   `retire.manufacturing` lands a strictly lower retirement check.

## R9 W134 re-verification at `0286e157d6b1` (2026-12-14) — still composition-blocked, retire gate cleared

Outcome for this lane: **zero code edits; re-verified still blocked by the one
composition-owned pin. Purchase/supply coverage unchanged** (12 dynamic
`legacy-count` imports in `production.test.ts` untouched; retained
`reserve`/`report`/`fail-qc`/`rework`/`complete-operation` TS actions untouched).

Cleared since OCW909 (verified in the ledger and tree at `0286e157d6b1`):

- `retire.manufacturing.eng-segment-mirror-residual` — `migrated` at
  `8b8f43d02625e92a5d574ccb54ae856b98854258` (the park predecessor).
- `retire.manufacturing` — `migrated` at
  `8d44135efc6b6b5cfef4c2a25ece4201e5edf93f` ("zero-residual reconciliation; no
  TypeScript SQL remains in its allowedPaths"). Census agrees:
  `modules/manufacturing/server/src/**/*.ts` carries **0 real SQL statements /
  0 writes** (the only regex hits are an `UPDATE`-prefix guard in
  `adapters/native-manufacturing-plan.ts:114` and a comment in
  `adapters/native-manufacturing-read.ts:327`); `executeCommand` occurs once,
  in a comment (`adapters/native-command-commit.ts:32`, "not used").
- `pms_import_http.rs` E0308 — fixed by `9879d0caee` (OCW903); no order-command
  file changed since OCW909 (`git log 048428a11a..HEAD` over
  `manufacturing_order_commands.rs` / `manufacturing_order_http.rs` /
  `http_scope.rs` is empty).

Still blocked (unchanged, all outside this allowlist):

- The suite still drives `changeManufacturingOrder` from
  `@erpx/manufacturing-server/public/production` (`production.test.ts:14`);
  the retained application fails closed for the native four
  (`application/production.ts` throws `503 NATIVE_MANUFACTURING_REQUIRED` for
  `issue`/`pass-qc`/`scrap`/`cancel`), so the registered suite cannot go green
  through this path by construction.
- The HTTP drive needs `ERPX_NATIVE_PLANNING_CONFIG` (client
  `ui/.../native-planning-workspace-page.ts:64-68`, requires actor
  `authority`+`iam`), which `tests/support/native-account-sso.ts` still does
  not publish (only `ERPX_NATIVE_MANUFACTURING_*` at `:382,443,453`), plus real
  fixture sessions — and fatally the company pin:
  `manufacturing_order_commands.rs:2004` rejects any session company ≠ the
  static target company (`expected_company = self.company`, `:1973`), selected
  via `http_scope.rs:selected_company_target`, while fixtures use ephemeral
  companies. Admitting the session company under `Profile::Test` is a
  `platform/composition/**` change; `COMPOSITION_SUITES`
  (`scripts/testing/test.ts:110`) still excludes this suite. Publishing the
  planning config alone (in-allowlist) cannot green anything without that
  admission, so this lane stops at the same boundary as OCW770/OCW909.

Checks run in this lane (zero edits before checks; census before = after):

- `bun scripts/testing/rust-migration-work.ts validate` — `{"valid":true}`.
- `bun scripts/testing/test.ts unit tests/unit/planning/production-services.test.ts`
  — **149/149 passed**.
- `cargo test -p erpx-manufacturing-server --lib` — **233 passed, 0 failed**.
- Registered `manufacturing.production.integration` suite — **not run**: the
  native-four cases fail closed at the TS application by construction (above),
  so a run cannot establish parity until the composition admission lands.

Next action for the lead (single unblock, one composition slice): admit the
session company under `Profile::Test` in the manufacturing order router
(`manufacturing_order_commands.rs:2004` pin), publish
`ERPX_NATIVE_PLANNING_CONFIG` in the test proxy, register the suite in
`COMPOSITION_SUITES`, mint real fixture sessions, then rewrite only the
`issue`/`pass-qc`/`cancel`/`scrap` calls in `production.test.ts`. Keep
`acceptance:false`. The `retire.manufacturing` strictly-lower retirement check
is now available to attach (0 statements / 0 writes) once the suite is green.
