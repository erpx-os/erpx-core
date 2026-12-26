//! Public owner port for the Front catch-all authority legs:
//! verified session, account-access/selection reads and writes,
//! selected-work actor facts, and the native session-preference
//! transaction over the composition-bound command port. Composition
//! binds one [`PgFrontAuthority`] (see its `bind`/`with_parts`) and
//! maps these owner facts onto the work-projection Front ingress.

pub use crate::adapters::front_authority::{
    front_has_permission, front_has_permission_in_edition, FrontAccessFacts, FrontActorFacts,
    FrontAssignmentFact,
    FrontPreferenceChange, FrontPreferenceFacts, FrontPreferenceReply, FrontSelectReply,
    FrontSelectionFact, FrontWorkspaceFact, PgFrontAuthority,
};
