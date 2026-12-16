//! Public surface for the native Executive MCP endpoint stack.
//!
//! The lead mounts `executive_mcp_router` with a composition backend that
//! resolves the bearer principal and the Executive reads; Runtime owns the
//! Control token touch/audit writes (`PgExecutiveMcpControl`).
pub use crate::adapters::executive_mcp::{
    ExecutiveMcpAudit, ExecutiveMcpBackend, ExecutiveMcpFuture, ExecutiveMcpPrincipal,
    PgExecutiveMcpControl, executive_mcp_router, executive_mcp_router_with_origins,
};
pub use crate::adapters::executive_mcp_postgres::{
    DASHBOARD_IDS_SQL, ExecutiveMcpHoldingPools, ExecutiveMcpMetricEngine,
    ExecutiveMcpPrincipalGate, FailClosedMcpMetricEngine, FailClosedMcpPrincipalGate,
    PgExecutiveMcpBackend, StaticMcpHoldingPools, TOKEN_ACTIVE_SQL, TOKEN_BY_HASH_SQL,
};
pub use crate::application::executive_mcp::{
    ExecutiveMcpTools, McpAccessView, McpActor, McpToolFuture, execute_tool,
};
pub use crate::domain::executive_mcp::{
    BREAKDOWNS, Filters, LATEST_PROTOCOL_VERSION, METRIC_IDS, MODERN_PROTOCOL_VERSION,
    SUPPORTED_PROTOCOL_VERSIONS, TOOL_NAMES, TOOL_RESULT_BYTES, ToolArguments, annotations,
    bounded_executive_result, cursor_invalid, default_filters, invalid_arguments,
    metric_projection, negotiate_protocol_version, parse_cursor_offset, parse_filters_value,
    parse_tool_arguments, result_too_large, tool_description, tool_input_schema,
};
