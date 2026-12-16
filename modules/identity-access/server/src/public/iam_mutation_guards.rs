//! Stable public surface for the native Identity IAM mutation fence port.
//!
//! Operations batches these owner statements on its own connection; no SQL is
//! accepted from the caller.

pub use crate::adapters::iam_mutation_guards::{
    IamGuardActor, IamGuardFacts, IamGuardStatement, iam_mutation_guards,
};
