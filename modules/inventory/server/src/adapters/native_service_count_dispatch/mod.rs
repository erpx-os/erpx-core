//! Native owner slice for the service-writer dispatch behind the
//! stock-counts catch-all: `GET {id}` generic-detail and
//! `POST {id}` update / `POST {id}/{action}` generic-action when
//! the persisted writer is the service initial-physical chain.
//!
//! `domain` owns the retained TS route predicates and the generic
//! `countSchema`/`countActionSchema` body shapes (unknown keys
//! stripped, unlike the strict initial-physical schemas);
//! `postgres` owns the retained `serviceCountWriterOwner` probe
//! over the registered marker/row/proof plans. There is no router
//! here by design: the generic `{id}` paths already have exactly
//! one Rust registration each (the wired count reads and the
//! composition generic count commands), so composition branches
//! inside those handlers on [`WriterOwner`] — service ids go to
//! the field-service facts (`service_count_generic_detail`) and
//! commands, everything else keeps the generic path unchanged.
//! The retained TypeScript route stays live until composition
//! binds the branch.

pub mod domain;
pub mod postgres;

pub use domain::{
    GenericActionInput, ServiceCountCommand, ServiceCountRead, WriterOwner, input_invalid,
    parse_generic_action_input, parse_service_update_input, service_command_route,
    service_detail_route, workspace_not_found,
};
pub use postgres::{
    ServiceCountScope, classify_service_count_writer_pg, persisted_statement,
    source_proof_statement, source_row_statement,
};
