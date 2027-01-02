//! Native Learning owner.
//!
//! The qualified slice is the reviewed course catalogue, eligible-worker
//! assignment, the assigned learner's start/completion evidence, reviewer
//! waiver/cancellation, the completion certificate/eligibility handoff,
//! reviewer certificate revocation, Company/branch/department-scoped
//! workspace/detail reads (including the exact `.../learning` GET `?id=` and
//! POST `entity` dispatch) with the retained purchase-controls preflight,
//! projection and redaction fused into those root reads, the retained TS
//! POST command purchase admission fused into the course/assignment/
//! certificate commands, bounded
//! current/historical eligibility handoff facts, the native Benefits
//! consumption receipt writer/read model, and Files/Records evidence binding
//! for completion/waiver certificates.
//!
mod catalogue;
mod eligibility;
mod executive;
mod http;
mod plan;
mod purchases;
mod records;
mod work;
pub mod public;
