//! Public surface for the campaign `link-cost` statement-commit builder.
//!
//! Composition resolves the session, finance authority and purchase
//! admission, builds the command here, and executes it on the
//! caller's connection through `link_campaign_cost_on_connection`
//! with the Finance guard and commit ports bound; both ports fail
//! closed until bound. No caller SQL is admitted.
pub use crate::workspace::adapters::link_cost::{
    CampaignCostLink, FINANCE_LINK_GUARD_SQL, LINK_COST_KIND, LINK_COST_OPERATION,
    MarketingCostLinkCommitPort, MarketingFinanceLinkGuard, PgMarketingFinanceLinkGuard,
    UnboundMarketingCostLinkCommitPort, UnboundMarketingFinanceLinkGuard,
    campaign_cost_link_command, link_campaign_cost_command, link_campaign_cost_on_connection,
};
