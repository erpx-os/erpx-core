//! Native Marketing campaign/lead/engagement reads and commands.
pub use crate::lead_candidates::adapters::crm_handoff::{
    CrmLeadHandoffPort, crm_lead_input, handoff_candidate_on_connection,
};
pub use crate::lead_candidates::adapters::lead_candidate::PgMarketingLead;
pub use crate::lead_candidates::adapters::lead_candidate_use_cases::{
    MarketingAuditEntry, MarketingCrmHandoffPort, MarketingLeadRepository, MarketingOutboxEntry,
    MarketingReceiptEntry, MarketingStoredReceipt, asset_profiles, create_asset, create_campaign,
    create_candidate, handoff_candidate, lead_candidates, lead_detail, record_engagement,
    review_asset,
};
pub use crate::lead_candidates::domain::lead_candidate::{
    ASSET_LIMIT, CANDIDATE_LIMIT, HISTORY_LIMIT, MarketingAssetAction, MarketingAssetCreateInput,
    MarketingAssetProfile, MarketingAssetProfiles, MarketingAssetReviewInput,
    MarketingAssetReviewRow, MarketingCampaignCreateInput, MarketingCommandReceipt,
    MarketingCrmLeadRequest, MarketingCrmLeadResult, MarketingEngagementRow, MarketingLeadAction,
    MarketingLeadActionInput, MarketingLeadActor, MarketingLeadCandidateInput,
    MarketingLeadCandidateRow, MarketingLeadDetail, crm_request,
};
