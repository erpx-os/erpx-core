//! Stable public export for the native service-writer dispatch
//! behind the stock-counts catch-all. Composition branches inside
//! the wired generic count read/command handlers on
//! `classify_service_count_writer_pg`; this crate never edits
//! composition.

pub use crate::adapters::native_service_count_dispatch::{
    GenericActionInput, ServiceCountCommand, ServiceCountRead, ServiceCountScope, WriterOwner,
    classify_service_count_writer_pg, input_invalid, parse_generic_action_input,
    parse_service_update_input, persisted_statement, service_command_route, service_detail_route,
    source_proof_statement, source_row_statement, workspace_not_found,
};
