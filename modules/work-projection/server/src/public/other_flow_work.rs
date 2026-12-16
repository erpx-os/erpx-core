//! Native Work Projection `otherFlowWork` source port.
//!
//! Composition binds [`OtherFlowWorkProbe`] implementations (owner
//! rows, enriched flow facts, reference access) on the caller's
//! Holding connection and calls [`other_flow_work`]; Work Projection
//! owns the beta/kind-skip/reference/admission gates and the fact
//! mapping. An unbound probe fails loud with
//! `WORK_PROJECTION_SOURCE_UNBOUND` so the snapshot degrades this
//! source by its `otherFlowWork` label instead of publishing an
//! empty result.
pub use crate::adapters::other_flow_work::{
    OTHER_FLOW_KINDS, OtherFlowKind, OtherFlowResolved, OtherFlowWorkActor, OtherFlowWorkProbe,
    OtherFlowWorkRow, other_flow_admits, other_flow_item, other_flow_participant, other_flow_queue,
    other_flow_skipped, other_flow_work,
};
