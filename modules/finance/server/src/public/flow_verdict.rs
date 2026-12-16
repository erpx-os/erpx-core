//! Owner-local native-branch verdicts for the browser flow brokers.
//!
//! Composition binds `journal_is_native_pg` / `invoice_is_native_pg`
//! in the selected-company units of the journal/invoice brokers.
pub use crate::adapters::flow_verdict::{invoice_is_native_pg, journal_is_native_pg};
