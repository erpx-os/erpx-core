//! Native People explorer-detail owner ports, sqlx execution and router.
//! Composition mounts `router`/`router_with_ports` (see the lane report
//! for the exact PDA snippet); selection, authorize, directory options,
//! private person, pay-group, lifecycle and level-history branches
//! execute in Rust, cross-owner detail branches are bound by composition
//! through `PeopleExplorerBindings` via `bounded_people_explorer_ports`.

pub use crate::adapters::native_r3_people_explorer_detail::*;
pub use crate::application::native_r3_people_explorer_detail::{
    AdministrationAccessPort, AppointmentOverviewPort, BrandProfilesPort, GpoRulesPort,
    OrganizationOverviewPort, PeopleExplorerBindings, PeopleExplorerDetailRequest,
    PeopleExplorerFacts, PeopleExplorerFuture,
    PeopleExplorerPorts, PeopleExplorerSearch, StaffSettingsPort, WorkforcePurchaseControlsPort,
    people_explorer_detail,
};
pub use crate::domain::native_r3_people_explorer_detail::{
    PeopleExplorerActor, PeopleExplorerKind, PeopleExplorerTarget,
};
