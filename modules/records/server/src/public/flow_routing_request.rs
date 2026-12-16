//! Owner-local source-request reads for Workflow flow resolution.
//!
//! Composition binds `read_definitions_request` (and the company-wide
//! `read_workflow_requests` snapshot read) against the invoice
//! definitions branch for `invoice` records whose source is a
//! commerce fulfillment. For the Finance invoice payment-flow
//! facade (`erpx-finance-server`, `InvoicePaymentExternalFactsPort`),
//! composition binds this read as the linked-request arm 1:1:
//! `DefinitionsRequestFact` is field-for-field the workflow
//! `InvoiceRequestFact` (`requester_user_id`, `created_by`,
//! `approval_json`), `source_id: None` binds SQL null and reads
//! `None` exactly like the retained miss, and `approval_json`
//! (`TEXT NOT NULL DEFAULT '{}'`) passes through verbatim.
pub use crate::adapters::flow_routing_request::{
    DefinitionsRequestFact, WorkflowRequestFact, read_definitions_request, read_workflow_requests,
};

/// Contract version of this owner-local port.
pub const CONTRACT_VERSION: &str = "records.flow-routing-request.v1";
