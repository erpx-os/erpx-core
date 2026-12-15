//! Public owner port for the native projects API dispatch
//! (`/api/v1/holdings/{holding_slug}/projects/{...path}`), the wave-2
//! companion to [`super::staff_api`]. Composition mounts the router and
//! supplies verified work authority plus the Projects/Operations owner
//! ports; no SQL and no authority decision lives in the transport.
pub use crate::adapters::staff_projects_api::{
    ProjectCommand, ProjectOperation, STAFF_PROJECTS_MAX_BODY, StaffProjectsActor,
    StaffProjectsAuthority, StaffProjectsFuture, StaffProjectsPorts, StaffProjectsScope,
    StaffProjectsTarget, execute_get, execute_post, parse_milestone, parse_milestone_transition,
    parse_project, parse_work_log, parse_work_log_decision, staff_projects_router,
};
