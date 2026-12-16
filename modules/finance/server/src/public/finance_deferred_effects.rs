//! Owner-side deferred-effects flush for Finance book boundaries:
//! executes the three registered `SET CONSTRAINTS` statements
//! verbatim, in retained TS order, on the caller's connection.
//! Composition calls this after owner writes (e.g. package-grant
//! apply) and before post-write revalidation rechecks, so deferred
//! constraint triggers fire inside the unit while rollback is still
//! possible instead of only at COMMIT.
pub use crate::adapters::finance_deferred_effects::{
    FINANCE_DEFERRED_EFFECT_KINDS, flush_finance_deferred_effects,
};

/// Contract version of this owner-local port.
pub const CONTRACT_VERSION: &str = "finance.deferred-effects.v1";
