//! Public surface for the Manufacturing posting-setup family owner cores
//! (`profiles` view, `existing/confirm`, chart/account/period/rate).
//!
//! Composition supplies the session/scope, Finance authority, purchased
//! admission, locks, transactions, reference snapshots, writer cores and
//! receipt/commit ports behind these traits, and hashes the contextKey
//! preimages; consumers never import domain or application internals.
pub use crate::adapters::posting_setup_family_postgres::{
    CHARTS_SQL, FamilyActor, PgPostingFamilyCommand, RECEIPT_RECORD_SQL,
};
pub use crate::application::posting_setup_family::{
    ExistingConfirmRepository, FamilyCommandRepository, FamilyFuture, FamilySnapshot,
    confirm_existing, create_prerequisite, posting_profiles_view,
};
pub use crate::domain::posting_setup_family::{
    ExistingConfirmFacts, ExistingConfirmRequest, FamilyReferences, FamilyRequest, FamilyState,
    PostingKind, ProfilesFacts, build_profiles_view, created_reference_matches,
    guard_before_create, guard_existing_confirm, profiles_context_preimage, profiles_unavailable,
    unchanged_before_creation, validate_existing_confirm, validate_family_request,
};
