//! Public surface for the native CRM attachment-policy reads.
//!
//! Composition assembles the actor, Company scope and serializable unit
//! behind `AttachmentPolicyHttpBackend` and calls `PgAttachmentPolicy` with
//! the bounded wire facts; the router and PostgreSQL adapter are
//! owner-owned and have no TypeScript plan/execute fallback.
pub use crate::adapters::attachment_policy_http::{
    AttachmentPolicyAccountReadRequest, AttachmentPolicyHttpBackend, AttachmentPolicyHttpFuture,
    AttachmentPolicyHttpResponse, AttachmentPolicyHttpTarget,
    AttachmentPolicyOpportunityReadRequest, attachment_policy_http_router,
};
pub use crate::adapters::attachment_policy_postgres::{
    ACCOUNT_POLICY_SQL, AccountPolicyFacts, AccountPolicyRow, OPPORTUNITY_POLICY_SQL,
    OpportunityPolicyFacts, OpportunityPolicyRow, PgAttachmentPolicy,
};
