/**
 * Native-seeded Planning fixture for integration suites.
 *
 * The retired TypeScript Planning SQL writers were replaced by the native
 * Rust owner (see `tests/integration/planning/rust-planning-command-postgres.test.rs`
 * and the `tests/unit/planning/rust-planning-*.test.rs` suites). Disposable
 * PostgreSQL suites cannot serve the native private HTTP transport, so this
 * barrel seeds the exact owner rows the Rust commands persist
 * (`planning_scenarios`, `planning_recommendations`, scenario events,
 * capacity allocations, released Manufacturing orders, `production_resources`
 * and calendar rows) through the production Planning application/domain
 * modules, retaining purchase gating, command replay and the atomic
 * receipt/audit/outbox commit. Capacity is calculated by the production pure
 * planner over the same local reads the Rust `PgPlanningCapacity` runs.
 * Production code must never import this barrel.
 */
export {
  createPlanningScenario,
  cancelPlanningScenario,
  reviewPlanningRecommendation,
  productionWorkspace,
} from "./native-seed/scenarios";
export {
  saveProductionResource,
  saveProductionResourceCalendar,
} from "./native-seed/resources";
