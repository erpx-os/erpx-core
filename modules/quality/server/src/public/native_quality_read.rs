//! Native committed Quality read contract.
//!
//! The owner executes the allow-listed statement on the registered Holding
//! pool and returns the typed rows; consumers transport only the bounded read
//! request and the owner rows.
pub use crate::adapters::native_quality_read::*;
pub use crate::adapters::native_quality_read_sql::{
    RD_ALERT_HOLD_ID, RD_ATTACH_SPEC_CAS, RD_ATTACHMENT_DESCRIPTOR,
    RD_ATTACHMENT_SPEC_SCOPE, RD_HOLD_EXISTS, RD_LEGACY_ATTACHMENT_SCOPE,
    RD_RECORD_SOURCE_RELEVANT_RECORDS, RD_RECORD_SOURCE_VISIBLE_RECORDS, RD_SPEC_EXISTS,
    data_statement, plan_statement, read_plan_statement,
};
