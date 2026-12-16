//! Public owner port for the native staff presentation read
//! (`GET /api/v1/holdings/{holding_slug}/work/staff-presentation`).
//! Composition mounts the router and supplies verified work authority and
//! the Holding-bound owner readers through the traits below; no SQL and no
//! authority decision lives in the transport.
pub use crate::adapters::staff_presentation::{
    STAFF_PRESENTATION_ROUTE, StaffActorContext, StaffPresentationAuthority,
    StaffPresentationFuture, StaffPresentationReader, StaffPresentationRequest,
    StaffPresentationTarget, StaffPresentationWire, StaffProjectSelection, StaffWorkspaceScope,
    project_selection, staff_presentation, staff_presentation_router, workspace_base,
};
