//! Native CRM attachment policy workspace reads: the fixed account and
//! opportunity attachment policy probe kinds retired from
//! `attachments-policy-facts.ts`, with their planned statements, plus the
//! workspace record-source and native-identity-existence probe kinds.
//! Only these items are exposed from the private adapter registry; the caller
//! executes the statement on its own open unit.
pub use crate::adapters::native_read_sql::{NativeReadStatement, read_statement};
pub use crate::adapters::native_read_workspace_sql::{
    CRM_RD_ATTACHMENT_ACCOUNT_POLICY, CRM_RD_ATTACHMENT_OPPORTUNITY_POLICY,
    CRM_RD_NATIVE_IDENTITY_EXISTS, CRM_RD_WORKSPACE_RECORD_SOURCE,
    READ_ATTACHMENT_ACCOUNT_POLICY, READ_ATTACHMENT_OPPORTUNITY_POLICY,
};