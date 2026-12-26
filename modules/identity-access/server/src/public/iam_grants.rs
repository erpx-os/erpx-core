//! Identity-owned IAM grant validation/insertion.
//!
//! Composition binds these to the people-payroll
//! `LifecycleReviewGrantPort` (`validate_grant` →
//! [`parse_iam_grant_input`] + [`validate_iam_grant`] over the
//! raw definition, `insert_grant` → parse + validate + [`insert_iam_grant`]
//! with a caller-generated `iam-{uuid}` id and source
//! passthrough) on the caller's Holding transaction. Distinct
//! from the people-grants preview/apply surface.
pub use crate::adapters::iam_grants::{
    CONTRACT_VERSION, IamGrantActor, IamGrantInput, IamGrantInsert, IamGrantRoleFact,
    insert_iam_grant,
    parse_iam_grant_input, validate_iam_grant,
};
