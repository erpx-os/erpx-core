//! Native CRM access-guard read kinds for the point gate: the
//! assignment-allowed commerce-read and reference-allowed PMS-read probes.
//! Only these items are exposed from the private adapter registry; the
//! caller resolves them through `read_statement` in
//! [`super::native_read_workspace_sql`] and executes the statement on its
//! own open unit.
pub use crate::adapters::native_read_access_sql::{
    CRM_RD_ASSIGNMENT_ALLOWED_COMMERCE_READ, CRM_RD_REFERENCE_ALLOWED_PMS_READ,
};
