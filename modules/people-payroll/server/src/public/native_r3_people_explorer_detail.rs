//! Native People explorer-detail owner ports, sqlx execution and router.
//! Composition mounts `router`/`router_with_ports` (see the lane report
//! for the exact PDA snippet); selection, authorize, pay-group and
//! level-history branches execute in Rust, cross-owner detail branches
//! are bound by composition through `PeopleExplorerPorts`.

pub use crate::adapters::native_r3_people_explorer_detail::*;
pub use crate::application::native_r3_people_explorer_detail::{
    PeopleExplorerFacts, PeopleExplorerFuture, PeopleExplorerPorts, PeopleExplorerSearch,
    people_explorer_detail,
};
pub use crate::domain::native_r3_people_explorer_detail::{
    PeopleExplorerActor, PeopleExplorerKind, PeopleExplorerTarget,
};
