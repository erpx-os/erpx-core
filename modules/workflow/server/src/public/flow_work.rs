//! Public Work enrichment decoration ports.
//!
//! Composition resolves one [`EnrichedFlowFact`] per snapshot item
//! (via the flow-resolution batch or a pre-attached flow) and applies
//! [`decorate_batch`] at snapshot assembly; this module owns no reads.
pub use crate::domain::flow_work::{
    EXEMPT_KINDS, EnrichCategory, EnrichQueue, EnrichedFlowFact, EnrichedPrimary, FlowHistoryFact,
    FlowViewFacts, WorkEnrichItem, decorate, decorate_batch, flow_participant,
    flow_work_action_kind, is_exempt, other_flow_admits, work_flow_kind,
};
