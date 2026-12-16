//! Native PMS feature-availability ports: scheduled-feature predicate
//! string generators, the `productionFeatureGuard` lock/guard
//! statement builders and the pure production route/module decision
//! cores. Pure rendering/decisions only; executes nothing and grants
//! nothing. Environment (NODE_ENV, deployment env, oasis-demo env and
//! the sealed engineering context) is read inside the env wrappers at
//! call time; callers keep their own binds, reads and transactions.
pub use crate::adapters::feature_availability::{
    FeatureAvailabilityError, ProductionFeatureStatement, ProductionRouteGate,
    active_rollout_predicate, active_rollout_predicate_with_artifact,
    assert_production_feature_route_with, assert_production_module_enabled_with,
    assert_production_module_enabled_with_oasis, enabled_production_modules_with,
    engineering_applies, is_pilot_module, is_registered_engineering_feature, is_registered_module,
    is_release_module, oasis_demo_staging_enabled, oasis_demo_staging_enabled_with,
    production_feature_guard, production_feature_guard_with, production_route_gate,
    scheduled_feature_predicate,
};
pub use crate::adapters::feature_availability_pg::{
    PgFeatureAvailability, PgFeatureAvailabilityError, assert_production_feature_route_pg,
    assert_production_module_enabled_pg, execute_production_feature_guard,
    feature_availability_business_error, isolated_engineering_verification, rollout_active,
    rollout_enabled_modules,
};
