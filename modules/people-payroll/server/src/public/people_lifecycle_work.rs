//! Owner-local people-lifecycle work-rows port for Work Projection.
//!
//! Composition/WP binding skips the job for beta actors and applies
//! the production `identity_access` module gate itself, projects the
//! authorized context onto [`PeopleLifecycleWorkActor`], binds
//! [`PeopleLifecycleReviewPort`] to the identity-access
//! `pc_lifecycle_work_reviews` control-plan execution on the same
//! connection, calls [`read_people_lifecycle_work_items`] on the
//! Holding transaction, and then applies the enforced people-work
//! purchase filter stage ([`filter_people_lifecycle_items`] over the
//! source-read map it resolves on the same connection; `None` in
//! disabled/shadow mode). The retained presentation is
//! [`people_lifecycle_work_items`].

pub use crate::adapters::people_lifecycle_work::{
    CONTRACT_VERSION, NoPeopleLifecycleReviewPort, PEOPLE_LIFECYCLE_WORK_TYPE,
    PeopleLifecycleCaseRow, PeopleLifecycleOperationRow, PeopleLifecycleReviewFuture,
    PeopleLifecycleReviewPort, PeopleLifecycleReviewRow, PeopleLifecycleSourceFact,
    PeopleLifecycleTaskRow, PeopleLifecycleWorkActor, PeopleLifecycleWorkItem,
    filter_people_lifecycle_items, people_lifecycle_work_items, read_people_lifecycle_work_items,
};
