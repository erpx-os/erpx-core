//! Collaboration share of the guided-intake monthly quota guard.
pub use crate::adapters::guided_intake_quota::{
    ASSISTANT_QUOTA_MONTHLY_PREDICATE_SQL, SOCIAL_MONTHLY_USAGE_COUNT_SQL,
    CollaborationMonthlyQuotaStatement, GuidedIntakeQuotaError,
    collaboration_monthly_quota_guard, collaboration_monthly_usage_count,
};
