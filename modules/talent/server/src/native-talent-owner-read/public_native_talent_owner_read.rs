//! Stable owner surface for the native Talent owner-read route (W1).
//!
//! Domain allow-list and errors, the read-only query/port, the pooled
//! Postgres reader, the caller-unit connection executor and the axum
//! router constructors. Composition mounts the router with an owner
//! pool; nothing here prepares SQL in TypeScript or falls back to a TS
//! reader. Lock and deferred-guard kinds are deliberately absent:
//! they remain caller-unit planned statements (W2), never route reads.

pub use crate::native_talent_owner_read::native_talent_owner_read::{
    PgTalentOwnerRead, TalentOwnerReadTarget, execute_on_connection, router, router_for_holdings,
    router_with_reader,
};
pub use crate::native_talent_owner_read::application_native_talent_owner_read::{
    OwnerReadFuture, OwnerReadQuery, TalentOwnerRead,
};
pub use crate::native_talent_owner_read::domain_native_talent_owner_read::{
    MAX_BIND_LEN, OWNER_READ_KINDS, OwnerReadActor, apply_actor, company_bind_indexes, invalid,
    owner_read_binds, unavailable, validate_values,
};
