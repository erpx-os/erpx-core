//! Public special-branch source probes for the flow HTTP ingress.
//! Routing hints only; see `adapters::flow_special` for semantics.
pub use crate::adapters::flow_special::{
    FIELD_INVOICE_SOURCE, FIELD_JOURNAL_SOURCE, invoice_is_field_pg, is_field_invoice_source,
    is_field_journal_source, journal_is_field_pg, read_invoice_source_pg, read_journal_source_pg,
};
