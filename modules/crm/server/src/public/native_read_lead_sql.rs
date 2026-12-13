//! Native CRM lead purchase-opportunity existence read kind for the point
//! gate. Only this item is exposed from the private adapter registry; the
//! caller resolves it through `read_statement` in
//! [`super::native_read_workspace_sql`] and executes the statement on its
//! own open unit.
pub use crate::adapters::native_read_lead_sql::CRM_RD_PURCHASE_OPPORTUNITY_EXISTS;
