//! Native POS attachment policy product probe read kind, retired from
//! `attachments-policy-facts.ts`, with the authoritative round-34 read-tail
//! statement accessor. The caller executes the selected statement on its own
//! open unit; binds stay retired.
pub use crate::adapters::read_tail_r34_reads::{
    sql, supported, ATTACHMENT_POLICY_PRODUCT,
};