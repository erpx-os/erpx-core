//! Native Agent AI-quota command HTTP ingress and owner-local router.
pub use crate::quota::adapters_quota_http::{
    AgentQuotaHttpBackend, AgentQuotaHttpFuture, AgentQuotaHttpKind, AgentQuotaHttpRequest,
    AgentQuotaHttpResponse, AgentQuotaHttpTarget, agent_quota_http_router,
};
