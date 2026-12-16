//! Native Records request-preview (named-route) assembly and people read.
pub use crate::adapters::request_preview::{
    LEGAL_NAMES_KIND, LEGAL_NAMES_SQL, legal_names_binds, read_named_route_people,
};
pub use crate::domain::request_preview::{
    CONTRACT_VERSION, ELIGIBLE_REVIEWER, ApprovalRouteFacts, NamedPerson, RouteStepFacts,
    assemble_named_route, encode_uri_component, request_invalid, route_user_ids, unavailable,
};
