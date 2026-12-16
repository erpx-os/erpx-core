//! Owner-local lifecycle IAM review command port.
//!
//! Composition binds [`LifecycleReviewGrantPort`] to the
//! identity-access `validateIamGrant`/`insertIamGrant` owner
//! functions and calls [`apply_lifecycle_review`] from the IAM
//! review dispatch on the caller's Holding transaction
//! (asserting the IAM-owner transaction as retained). The
//! fail-loud [`NoLifecycleReviewGrantPort`] refuses grant-kind
//! reviews in unbound compositions. Read-side lifecycle work
//! rows stay in `people_lifecycle_work` untouched.
pub use crate::adapters::lifecycle_review::{
    CONTRACT_VERSION, GRANT_KIND, LifecycleReviewActor, LifecycleReviewDecision,
    LifecycleReviewFuture, LifecycleReviewGrantPort, LifecycleReviewInput,
    NoLifecycleReviewGrantPort, apply_lifecycle_review,
};
