//! Native Customer 360 timeline activity read ports and PostgreSQL adapter.
//!
//! Read-only native replacement for the retained TypeScript
//! `customerTimelineEvents` projection over the same federated sources.
pub use crate::timeline::adapters::FinalRootEventSources;
pub use crate::timeline_activity::adapters::PgCustomerTimelineActivityRead;
pub use crate::timeline::application::{
    CustomerTimelineFuture, CustomerTimelineSupportEntitlement,
};
pub use crate::timeline_activity::application::{
    CustomerTimelineActivityRepository, customer_timeline_activity,
};
pub use crate::timeline::domain::{CustomerTimelineActor, CustomerTimelineView};
pub use crate::timeline_activity::domain::{
    CustomerTimelineActivityQuery, CustomerTimelineActivityRow, MAX_ACTIVITY_ROWS,
};
