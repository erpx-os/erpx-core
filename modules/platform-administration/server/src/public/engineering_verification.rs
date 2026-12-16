//! Native Platform Administration engineering-verification context and
//! predicate string generators. The context is captured from the
//! sealed on-disk attestation under the process environment; the
//! predicate string is evaluated by PostgreSQL in the caller's
//! transaction.
pub use crate::adapters::engineering_verification::{
    EngineeringVerificationContext, engineering_verification_context,
    engineering_verification_context_from_env, engineering_verification_context_from_env_and_entry,
    engineering_verification_predicate, engineering_verification_predicate_with_context,
    is_engineering_verification_origin,
};
pub use crate::adapters::native_service_child::{
    NativeServiceChildSnapshot, capture_native_service_child_snapshot,
};
