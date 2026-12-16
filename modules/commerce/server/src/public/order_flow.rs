//! Owner-local order-flow port for Workflow flow reads (`order`).
//!
//! Composition binds [`require_order_flow_read`] (with a
//! [`CommercePurchaseAccessPort`] over the Commercial catalogue)
//! against the Workflow order resolver's purchase guard, and
//! [`read_order_flow_facts`] against its per-item commerce reads:
//! record, service-order witness and pending/ready/stock-GL
//! fulfillment witnesses, plus the decoration inputs
//! (`kind`/`state` on the record, [`commerce_flow_can_act`]).
pub use crate::adapters::order_flow::{
    CommerceEnforcementMode, CommerceFlowActor, CommerceHistoryDenial, CommerceOrderFlowFacts,
    CommerceOrderFlowRecord, CommercePurchaseAccessPort, CommercePurchasedAccess,
    PgCommerceOrderFlowFacts, commerce_flow_can_act, commerce_flow_manage_blocked,
    commerce_flow_new_work, commerce_kind_capability, read_order_flow_facts,
    require_order_flow_read,
};

/// Contract version of this owner-local port.
pub const CONTRACT_VERSION: &str = "commerce.order-flow.v1";
