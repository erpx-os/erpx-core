//! Postgres-backed owner reader handle for the native Talent owner read.
//!
//! The pool is the only state; statement execution lives in `exec`,
//! which opens one owner unit per request through this handle.

use erpx_platform_runtime_server::public::postgres::DatabasePool;

/// Postgres-backed owner reader. Constructed per registered Holding
/// target with that holding's pool by composition.
pub struct PgTalentOwnerRead {
    pub(crate) pool: DatabasePool,
}

impl PgTalentOwnerRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}
