//! Files-owned Marketing-campaign attachment policy and composition
//! port.
//!
//! Pure decisions live in `domain::marketing_campaign_policy`; the
//! owner fact read is the application port below, supplied by
//! composition on the caller's connection. Nothing here grants
//! authority by itself: the port implementation must execute the
//! registered Marketing attachment-fact read
//! (`RD_ATTACHMENT_FACT_CAMPAIGN`) with its exact binds
//! `(target_id, company_id)`, and the caller must still validate
//! the registered Files policy entry. The Marketing attachment
//! purchase witness remains composition's responsibility.
//! `authorize_marketing_campaign_attachment_target` returns
//! `Ok(None)` outside `marketing_campaign` so composition can fall
//! through to the next branch, exactly as in TypeScript.
pub use crate::application::marketing_campaign_policy::{
    MarketingCampaignFactsPort, authorize_marketing_campaign_attachment_target,
};
pub use crate::domain::marketing_campaign_policy::Operation as MarketingCampaignOperation;
pub use crate::domain::marketing_campaign_policy::{
    MARKETING_MODULE, MarketingCampaignActor, MarketingCampaignFacts, MarketingCampaignScope,
    MarketingCampaignTargetKind, marketing_campaign_precheck,
    marketing_campaign_required_permission, marketing_campaign_scope, target_kind,
};
