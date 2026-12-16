//! Native marketing-attribution report: domain reduction and the
//! access-gated repository port composition binds to the existing
//! `crm_rd_analytics_*` read plans.
pub use crate::application::crm_marketing_analytics::{
    MarketingAnalyticsFuture, MarketingAnalyticsRepository, crm_marketing_analytics,
};
pub use crate::domain::crm_marketing_analytics::{
    MarketingAnalyticsAccess, MarketingAnalyticsFilters, MarketingCandidateRow, MarketingCostRow,
    MarketingLeadRow, MarketingSourceRows, MarketingTouchRow, marketing_report,
};
