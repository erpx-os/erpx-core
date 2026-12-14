//! Customer 360 action witness; caller retains session and owner authority.
pub use crate::adapters::portal_action_source::{
    PortalActionSourceFacts, PortalActionWitness, lock_portal_action_sources,
    read_portal_action_source,
};
