//! Public surface for the campaign `link-cost` statement-commit builder.
//!
//! Composition resolves the session, finance authority and purchase
//! admission, builds the command here, and executes it through
//! `PgMarketingCommitBackend`; no caller SQL is admitted.
pub use crate::adapters::link_cost::{
    CampaignCostLink, LINK_COST_KIND, LINK_COST_OPERATION, campaign_cost_link_command,
};
