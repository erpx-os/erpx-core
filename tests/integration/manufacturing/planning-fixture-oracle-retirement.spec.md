# `retire.planning.fixture-oracle` — native-seeded replacement; suite re-run blocked

Status: **legacy oracle deleted; native-seeded fixture in place; acceptance deferred.**
Base: `9c0ddbdf2cf9e7a8e1794a937512457af982b8e9` on `codex/rust-backend-migration`.

## What changed (all inside the claimed `allowedPaths`)

- Deleted `tests/support/planning/legacy/**` (7 files: copied application,
  domain, resource/scenario adapters and Planning command sources).
- Added `tests/support/planning/native-seed/{scenarios,resources,planning-sources}.ts`:
  the same seeding statements, now documented as reproducing the exact rows
  and predicates the Rust Planning owner persists
  (`modules/planning/server/src/adapters/scenario.rs`, `resources.rs`,
  `capacity.rs`; proven by `tests/integration/planning/rust-planning-command-postgres.test.rs`).
  Application/domain logic is imported from production
  (`@erpx/planning-server/application/*`, `@erpx/planning-server/domain/*`)
  instead of test copies. Purchase gating, command replay and the atomic
  receipt/audit/outbox commit (`executeCommand` + owner-write flush) are retained.
- Capacity: the production adapter now resolves reads through the lane-36
  HTTP plan route, which a disposable integration database cannot serve.
  The seed therefore runs the production pure planner
  (`createCapacityPlanner`) over local reads identical to Rust
  `PgPlanningCapacity` (operations/calendar/allocated-minutes).
- `tests/support/planning/index.ts` rewritten as the native-seeded barrel
  (no `productionCommandSources` export; its former manufacturing consumer
  bundle was deleted, −620 LOC, consumers zero).
- `tests/unit/planning/production-services.test.ts` now imports the pure
  Planning application modules from `@erpx/planning-server/application/*`.
- Consumers unchanged by path (barrel): `tests/integration/manufacturing/production.test.ts`,
  `fixtures/shared/builders/business-worker-sources.ts`,
  `fixtures/shared/builders/engineering-business-browser.ts`. No remaining
  `support/planning/legacy` import exists (`grep -rn "support/planning/legacy" tests fixtures modules` → none).

## Retained legacy / scope notes

- `tests/support/planning/native-seed/**` — test-only seeding of Rust-persisted
  owner rows; removal condition: disposable suites gain a native Planning
  transport against their database, then seed through HTTP commands only.
- No production route, composition or Cargo file changed. No ledger change.

## Checks performed at base `9c0ddbdf2` + this slice

- `bun scripts/testing/rust-migration-work.ts validate` → `{"valid":true}`.
- `bunx vitest run tests/unit/planning/production-services.test.ts --config tests/config/vitest.unit.config.mts`
  → **152/152 passed**.
- `bunx tsc -p tests/config/tsconfig.json --noEmit` → no errors in
  `tests/support/planning`, `tests/unit/planning`, `fixtures/shared` or
  `tests/integration/manufacturing`; 8 pre-existing errors remain in unrelated
  dirty-WIP files (`modules/commerce`, `modules/procurement`,
  `tests/unit/maintenance`, `tests/unit/pms`).
- `bun run test:integration -- --suite=manufacturing.production.integration`
  → **blocked before execution**: `TEST_INVENTORY_MISMATCH` from the dirty
  working-tree catalogue (`tests/catalogue/suite-manifest.json` modified by
  other owners); direct vitest bypass also fails to select the file under the
  catalogue-driven include list. Not caused by this slice.

## Next action for the lead

1. Reconcile the test catalogue (outside this claim), then re-run
   `bun run test:integration -- --suite=manufacturing.production.integration`
   expecting the full native-seeded suite; record the check on the task.
2. Keep `acceptance:false`; full acceptance stays deferred.
