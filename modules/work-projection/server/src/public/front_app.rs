//! Public owner port for the Front catch-all pure gates. Composition mounts
//! the router and supplies brand/role authority; these functions only decide
//! the app kind, allowed operations, location scope, and path shapes.

pub use crate::domain::front_app::{
    FRONT_PMS_OPERATIONS, FRONT_PMS_SECTIONS, FRONT_POS_OPERATIONS, FrontAppKind,
    FrontWorkspaceScope, front_cookie_name, front_location_scope, front_operation_allowed,
    front_pms_section_allowed, front_route_for_location, front_visible_location,
    front_visible_path, legacy_session_cookie, local_path_from_destination,
};
pub use crate::domain::front_app::{
    FrontAssignmentFact, FrontAssignmentScopeKind, FrontResolvedScope, FrontScopeKind,
    FrontSelectionFact, front_assignment_applies, front_read_permission, front_role_options,
    front_selected_assignment,
};
