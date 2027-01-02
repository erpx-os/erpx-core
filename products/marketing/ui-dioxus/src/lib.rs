pub mod asset_port;
pub mod campaign_create;
pub mod feature_engagement;
pub mod feature_lead_candidates;
pub(crate) mod port;
pub(crate) mod screens;
pub(crate) mod shared;

pub use asset_port::{
    ASSET_JSON_LIMIT, ASSET_KINDS, ASSET_PAGE_LIMIT, AssetAction, AssetReadiness, AssetReceipt,
    AssetRow, CreateAsset, HttpMarketingAssetPort, MarketingAssetPort, ReviewAsset,
    asset_action_ready, asset_preview_lines, asset_preview_of, asset_readiness, assets_of,
    build_create_asset, build_review_asset, create_asset_key, create_asset_receipt_of,
    review_asset_key, review_asset_receipt_of,
};

pub use feature_engagement::{
    CostPort, EngagementAccess, EngagementEntryState, EngagementJourney, EngagementReportEntry,
    campaign_cost_allowed, engagement_can_record, engagement_cleared, engagement_entry_state,
    engagement_entry_visible, engagement_journey_record_enabled, engagement_journey_route,
    engagement_record_allowed, engagement_report_href, engagement_rows, engagement_shell_route,
    port_scope,
};

pub use feature_lead_candidates::{
    CandidateAccess, CandidateHandoff, LeadCandidatesPanel, candidate_first_touch_line,
    candidate_handoff, candidate_href, candidate_visible, capture_ready, handoff_href,
    handoff_line,
};
pub use campaign_create::MarketingCampaignCreatePanel;

pub use port::{
    CANDIDATE_PAGE_LIMIT, CampaignCostReceipt, CampaignReceipt, CandidateReceipt, CandidateRow,
    CaptureCandidate, CreateCampaign,
    EngagementError, EngagementEvent, EngagementReceipt, EngagementRoi, Fut,
    HandoffCandidate, HandoffReceipt, HttpMarketingEngagementPort, LinkCampaignCost,
    MarketingCampaignCostPort, MarketingCampaignCreatePort, MarketingCandidateHandoffPort,
    MarketingEngagementPort,
    MarketingLeadCandidatePort, RecordEngagement, TimelinePage,
    build_capture_candidate, build_create_campaign, build_link_campaign_cost, campaign_receipt_of,
    candidate_receipt_of, campaign_cost_receipt_of,
    candidates_of, capture_candidate_key,
    append_timeline, build_record_engagement, engagement_meta, engagement_roi_lines,
    engagement_title, record_engagement_key, roi_basis_points, timeline_page_of,
    TIMELINE_PAGE_LIMIT,
};
pub use screens::{
    AssetPort, MarketingAssetsPanel, asset_create_allowed, asset_decision_allowed,
};
