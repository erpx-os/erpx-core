//! Public surface for the exact-path `POST .../crm` dispatch ingress.
//!
//! Composition mounts `crm_route_command_http_router` behind the existing
//! identity, lead-intake and lead-command backends, so the retained Next
//! `POST /crm` classification (identity, lead create, native lead/
//! opportunity actions, fail-closed remainder) is owned natively at its
//! exact path.
pub use crate::adapters::crm_route_command_http::{
    CrmRouteCommandHttpTarget, crm_route_command_http_router,
};
pub use crate::domain::crm_route_command::{CrmRouteCommand, crm_route_command};
