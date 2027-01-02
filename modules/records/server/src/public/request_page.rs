//! Native Records request-page options shaping.
pub use crate::adapters::request_page::{PgRequestPageRepository, PgStaffScope};
pub use crate::adapters::request_page_http::{ActorPort, RequestPageApplication};
pub use crate::application::request_page::{
    RequestPageFuture, RequestPageRepository, StaffScopePort,
};
pub use crate::domain::request_page::{
    CONTRACT_VERSION, KINDS, RequestPageActor, RequestPageFacts, configuration_invalid,
    intake_kind_invalid, options_wire, request_invalid, unavailable, validate_kind,
};
