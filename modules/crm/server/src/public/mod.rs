pub mod accounts;
pub mod accounts_http;
pub mod activities_http;
pub mod activities_native;
pub mod activity_source;
pub mod activity_workspace;
pub mod activity_workspace_http;
pub mod attachment_policy;
pub mod calendar_lead_facts;
pub mod collaboration_lead;
pub mod commands_http;
pub mod crm_case_event_history;
pub mod crm_marketing_analytics;
pub mod crm_marketing_report_http;
pub mod crm_plan_execute;
pub mod crm_route_command_http;
pub mod crm_route_http;
pub mod crm_work;
pub mod crm_work_http;
pub mod field_publication;
pub mod guest_history;
pub mod identities;
pub mod intake;
pub mod leads_http;
pub mod leads_intake_http;
pub mod leads_native;
pub mod native_command;
pub mod native_command_http;
pub mod native_lane_29;
pub mod native_read_access_sql;
pub mod native_read_lead_sql;
pub mod native_read_workspace_sql;
pub mod pipeline;
pub mod pipeline_http;
pub mod purchase_row_projection;
pub mod record_source_scope;
pub mod sales_projection;
pub mod sales_report;
pub mod sales_report_http;
pub mod vip_reward {
    pub use crate::domain::vip_reward::{RewardGrant, RewardError};
    pub use crate::application::vip_reward::{
        DenyingRewardAuthorizer, RewardAuthorizer, RewardEvidence, RewardFuture, RewardStore,
        grant_reward_with_store,
    };
    pub use crate::adapters::vip_reward::grant_reward;
}
pub mod workspace_detail;
