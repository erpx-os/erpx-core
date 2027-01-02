//! Native Field executive route port. Composition mounts
//! `field_executive_router` on the private owner gateway and implements the
//! backend by validating the current session/company scope and calling the
//! existing owner Postgres candidates (`read_field_executive_candidates` /
//! `read_field_evidence_candidates`). No TypeScript reader is an alternative
//! authority for this route.
pub use crate::executive::adapters::executive_http::{
    FieldExecutiveBackend, FieldExecutiveFuture, FieldExecutiveRequest, FieldExecutiveState,
    FieldExecutiveTarget, field_executive_router,
};
pub use crate::executive::domain::executive::FieldExecutiveQuery;
