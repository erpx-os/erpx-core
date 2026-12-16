//! Files-owned commerce-fulfillment attachment policy and composition port.
//!
//! Pure decisions live in `domain::commerce_fulfillment_policy`; the
//! owner fact read is the application port below, supplied by
//! composition on the caller's connection. Nothing here grants
//! authority by itself: the port implementation must execute the
//! registered Commerce fulfillment read (`RD_POLICY_FULFILLMENT`
//! via `read_statement` in
//! `erpx_commerce_server::public::native_commerce_read_sql`) with
//! binds `[target_id, company_id]`, and the caller must still
//! validate the registered Files policy entry.
//! `authorize_commerce_fulfillment_attachment_target` returns
//! `Ok(None)` outside `commerce_fulfillment` so composition can
//! fall through to the next branch, exactly as in TypeScript.
pub use crate::application::commerce_fulfillment_policy::{
    CommerceFulfillmentFactsPort, authorize_commerce_fulfillment_attachment_target,
};
pub use crate::domain::commerce_fulfillment_policy::Operation as CommerceFulfillmentOperation;
pub use crate::domain::commerce_fulfillment_policy::{
    CommerceFulfillmentActor, CommerceFulfillmentFacts, CommerceFulfillmentScope,
    CommerceFulfillmentTargetKind, commerce_fulfillment_required_permission,
    commerce_fulfillment_scope, target_kind,
};
