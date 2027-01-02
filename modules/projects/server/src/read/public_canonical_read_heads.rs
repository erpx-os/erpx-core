//! Native Projects canonical read-head contract consumed by the delegated
//! adapters. The frozen fragments live in Rust-owned JSON; TypeScript reads
//! the same contract through its native port and carries no fragment token.
pub use crate::read::adapters_canonical_read_heads::{
    assignment_authority_read, evaluation_current, evaluation_visible_head, evidence_head,
    fact_union_arm, fact_union_milestone_tail, fact_union_task_tail, member_exists, not_exists_row,
    point_read, purchase_source_head, record_native_identity, record_relevant_exists, scope_bind,
    select_body, select_projection_from, CANONICAL_READ_HEADS_JSON,
};
