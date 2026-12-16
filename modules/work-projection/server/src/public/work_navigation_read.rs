//! Native Work Projection navigation read contract.
pub use crate::adapters::work_navigation_read::{
    NativeWorkNavigationRequest, UNAVAILABLE_WORK_OWNER_FACTS_WITH_BOTH_PROBES,
    UNAVAILABLE_WORK_OWNER_FACTS_WITH_EXPENSE_PROBE,
    UNAVAILABLE_WORK_OWNER_FACTS_WITH_ROUTING_PROBE, UNAVAILABLE_WORK_OWNER_FACTS_WITHOUT_PROBES,
    read_native_work_navigation, read_work_navigation_snapshot, unavailable_work_owner_facts,
};
pub use crate::domain::work_navigation::{
    WorkAttentionFact, WorkNavigationFact, WorkViewAvailabilityFact,
};
