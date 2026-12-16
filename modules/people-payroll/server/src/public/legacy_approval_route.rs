//! Owner-local legacy approval route computation for the
//! workflow legacy-init write.
//!
//! [`legacy_approval_route`] is the retained `requestRoute`
//! computation (expense department-head arm and leave
//! manager+HR arm) executed owner-side over the registered
//! staff/role/head/manager-authority reads, producing the
//! workflow-shaped route (`LegacyApprovalRouteFact` fields map
//! 1:1 onto the workflow init route). Blocked verdicts return as
//! data with the retained messages. See the adapter module for
//! the census and the composition sequence (detection -> route ->
//! workflow init call).
pub use crate::adapters::legacy_approval_route::{
    LegacyApprovalRouteCheckFact, LegacyApprovalRouteFact, LegacyApprovalRouteStepFact,
    legacy_approval_route, legacy_reporting_chain, legacy_route_engagement_check,
    legacy_route_head_check,
};
