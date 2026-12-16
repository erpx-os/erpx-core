//! Native Legal lock-plan registry. The frozen lock statements live in the
//! Rust-bound JSON contract; TypeScript imports the same contract and executes
//! the selected statement on the caller's open unit.
pub use crate::adapters::native_lock_plan::{
    LEGAL_LOCK_ATTACHMENT_OWNER, LEGAL_LOCK_CANONICAL_ATTACHMENT, LEGAL_LOCK_COMPANY_ADVISORY,
    LEGAL_LOCK_DESTRUCTION_APPROVED, LEGAL_LOCK_DESTRUCTION_EXECUTING, LEGAL_LOCK_FILES_ADVISORY,
    LEGAL_LOCK_KINDS, LEGAL_LOCK_OWNER_SOURCES, LEGAL_LOCK_PACKAGE_OBLIGATIONS,
    LEGAL_LOCK_PLAN_SOURCES_JSON, LEGAL_LOCK_PORTAL_PURCHASE, LEGAL_LOCK_PORTAL_SOURCES,
    LEGAL_LOCK_QUEUED_AI, LEGAL_LOCK_QUEUED_PROCESSING, LEGAL_LOCK_RETENTION_EXECUTION,
    legal_lock_plan_bind_count, legal_lock_plan_sql,
};
