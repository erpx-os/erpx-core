pub mod campaign_create;
pub mod feature_engagement;
pub mod feature_lead_candidates;
pub(crate) mod port;
pub(crate) mod screens;

pub use feature_engagement::{
    EngagementAccess, EngagementEntryState, EngagementJourney, EngagementReportEntry,
    engagement_entry_state, engagement_entry_visible, engagement_journey_record_enabled,
    engagement_journey_route, engagement_report_href, engagement_shell_route,
};

pub use feature_lead_candidates::{
    CandidateAccess, CandidateHandoff, LeadCandidatesPanel, candidate_first_touch_line,
    candidate_handoff, candidate_href, candidate_visible, capture_ready, handoff_href,
    handoff_line,
};
pub use campaign_create::MarketingCampaignCreatePanel;

pub use port::{
    CANDIDATE_PAGE_LIMIT, CampaignReceipt, CandidateReceipt, CandidateRow, CaptureCandidate,
    CreateCampaign, EngagementError, EngagementEvent, EngagementReceipt, EngagementRoi, Fut,
    HttpMarketingEngagementPort, MarketingCampaignCreatePort, MarketingEngagementPort,
    MarketingLeadCandidatePort, RecordEngagement, TimelinePage,
    build_capture_candidate, build_create_campaign, campaign_receipt_of, candidate_receipt_of,
    candidates_of, capture_candidate_key,
    append_timeline, build_record_engagement, engagement_meta, engagement_roi_lines,
    engagement_title, record_engagement_key, roi_basis_points, timeline_page_of,
    TIMELINE_PAGE_LIMIT,
};
pub use screens::{
    engagement_can_record, engagement_cleared, engagement_record_allowed, engagement_rows,
    port_scope,
};
