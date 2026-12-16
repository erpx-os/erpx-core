//! Owner-local Rust port of the beta `acceptMember` transaction
//! (verified gate, token-hash invitation, replay and reviewed-grant
//! guards, member facts and acceptance audit). Composition resolves the
//! Account session user and calls `PgAccountJoin::accept_member`.
pub use crate::adapters::account_join_postgres::{
    JoinUser, PgAccountJoin, ReviewedGrant, ReviewedInvitation, require_verified,
};
