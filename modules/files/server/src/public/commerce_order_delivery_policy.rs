//! Files-owned commerce-order-delivery attachment policy and port.
//!
//! Pure decisions live in
//! `domain::commerce_order_delivery_policy`; the owner fact read is
//! the application port below, supplied by composition on the
//! caller's connection. Nothing here grants authority by itself:
//! the port implementation must execute the registered Commerce
//! plan `RD_POLICY_SALES_DELIVERY` verbatim binding
//! `(target_id, company_id)`, the caller must still validate the
//! registered Files policy entry, and the warehouse gate
//! (`inventory.prepare` + `inventory` module for writes) runs
//! before the owner read exactly as in TypeScript.
//! `authorize_commerce_order_delivery_attachment_target` returns
//! `Ok(None)` outside `commerce_order_delivery` so composition can
//! fall through to the next branch, exactly as in TypeScript.
pub use crate::application::commerce_order_delivery_policy::{
    CommerceOrderDeliveryFactsPort, authorize_commerce_order_delivery_attachment_target,
};
pub use crate::domain::commerce_order_delivery_policy::Operation as CommerceOrderDeliveryOperation;
pub use crate::domain::commerce_order_delivery_policy::{
    CommerceOrderDeliveryActor, CommerceOrderDeliveryFacts, CommerceOrderDeliveryScope,
    CommerceOrderDeliveryTargetKind, commerce_order_delivery_allowed,
    commerce_order_delivery_precheck, commerce_order_delivery_required_permission,
    commerce_order_delivery_scope, target_kind,
};
