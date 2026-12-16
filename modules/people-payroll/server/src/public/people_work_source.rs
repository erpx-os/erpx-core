//! Owner-local people-work source read for the enforced
//! `filterPeopleLifecycleWork` stage shared by the retirement and
//! people-lifecycle work ports.
//!
//! Composition binds this on its Holding transaction: resolve the
//! package enforcement mode, call [`people_work_source_access`] with
//! the projected [`PeopleWorkSourceActor`] and the work item ids
//! (disabled/shadow modes and empty lists return `None`), convert
//! the returned facts with
//! [`PeopleWorkSourceFact::to_retirement`] /
//! [`PeopleWorkSourceFact::to_lifecycle`], and finish each port's
//! filter stage with its pure rewrite function.

pub use crate::adapters::people_work_source::{
    PeopleWorkSourceActor, PeopleWorkSourceFact, assemble_people_work_source_sql,
    people_work_source_access, people_work_source_binds, people_work_source_variant,
};
