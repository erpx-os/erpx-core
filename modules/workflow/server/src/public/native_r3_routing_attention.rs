//! Public native R3 routing-attention route
//! (`GET /api/v1/holdings/{holdingSlug}/routing-attention`).
pub use crate::adapters::native_r3_routing_attention::{
    PgPorts, PgRoutingAttentionBackend, RoutingActorOf, RoutingAttentionTarget, RoutingHttpBackend,
    RoutingHttpFuture, RoutingHttpRequest, RoutingHttpResponse, RoutingPortsOf, page_rows,
    parse_routing_attention_query, ports_of, routing_actor_of, routing_attention_router,
};
pub use crate::domain::native_r3_routing_attention::{
    DEFAULT_LIMIT, FLOW_KINDS, FlowKind, MAX_AFTER, MAX_LIMIT, MIN_LIMIT, PAGE_SIZE, RoutingActor,
    RoutingFlow, RoutingFuture, RoutingItem, RoutingPage, RoutingPorts, RoutingQuery, RoutingRow,
    require_routing_manager, routing_attention,
};
