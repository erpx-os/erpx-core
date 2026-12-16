//! Public owner-local routing-attention HTTP router (exact browser path).
pub use crate::adapters::routing_attention_http::{
    RoutingAttentionHttpBackend, RoutingAttentionHttpCommand, RoutingAttentionHttpFuture,
    RoutingAttentionHttpRequest, RoutingAttentionHttpResponse, RoutingAttentionHttpTarget,
    parse_routing_attention_query, routing_attention_http_router,
};
