//! Public per-count source-access port for Work Projection
//! stock-count rows.
//!
//! Composition resolves the aggregate `supply.counts` axes as today,
//! prepares [`CountPurchaseAxesResolver`] facts for the union of
//! count capabilities on its Holding connection, binds
//! [`MarkedCountAuthorityPort`], then overrides each row's purchase
//! axes with [`count_source_access_pg`] / [`count_source_accesses_pg`]
//! facts (see the adapter docs for the exact retained contract).
pub use crate::adapters::count_source_access::{
    CONTRACT_VERSION, COUNT_CAPABILITY, CountAxesContext, CountCapabilityAxes,
    CountPurchaseAxesResolver, CountSourceAccessFacts, CountSourceAccessKind,
    PreparedCountPurchaseAxes, QUALITY_DISPOSAL_CAPABILITIES, UnavailableCountPurchaseAxesResolver,
    aggregate_marked_count_axes, aggregate_standard_count_axes, count_source_access_pg,
    count_source_accesses_pg,
};
pub use crate::adapters::marked_count_authority::MarkedCountAuthorityPort;
