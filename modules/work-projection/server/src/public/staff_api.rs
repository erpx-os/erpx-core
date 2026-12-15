//! Public owner port for the native staff/approvals API dispatch
//! (`/api/v1/holdings/{holding_slug}/staff/{...path}` and
//! `.../approvals/{...path}`). Composition mounts the router and supplies
//! verified work authority plus the Collaboration/Operations/Workflow
//! owner ports; no SQL and no authority decision lives in the transport.
pub use crate::adapters::staff_api::{
    RerouteInput, STAFF_API_MAX_BODY, StaffApiActor, StaffApiAuthority, StaffApiFuture,
    StaffApiPorts, StaffApiResource, StaffApiTarget, execute_get, execute_post, parse_reroute,
    staff_api_router,
};
