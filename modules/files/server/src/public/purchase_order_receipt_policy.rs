//! Files-owned dedicated purchase-order receipt attachment policy
//! and composition port.
//!
//! Pure decisions live in `domain::purchase_order_receipt_policy`;
//! the owner fact read is the application port below, supplied by
//! composition on the caller's connection over the specialized
//! `RD_POLICY_PURCHASE_ORDER` plan (real department — never the
//! generic descriptor plan). Nothing here grants authority by
//! itself: the port implementation must bind `(target_id,
//! company_id)`, the caller must still validate the registered
//! Files policy entry, and Commerce source/purchase hooks remain
//! composition's responsibility.
//! `authorize_purchase_order_receipt_attachment_target` returns
//! `Ok(None)` outside the receipt purposes so composition keeps
//! the TypeScript branch order (remaining-operational claims
//! earlier, generic fallback later).

pub use crate::application::purchase_order_receipt_policy::{
    PurchaseOrderReceiptFactsPort, authorize_purchase_order_receipt_attachment_target,
};
pub use crate::domain::purchase_order_receipt_policy::{
    PurchaseOrderReceiptActor, PurchaseOrderReceiptFacts, PurchaseOrderReceiptScope,
    PurchaseOrderReceiptTargetKind, purchase_order_receipt_allowed, purchase_order_receipt_scope,
    target_kind as purchase_order_receipt_target_kind,
};
pub use crate::domain::quality_hold_policy::Operation as PurchaseOrderReceiptOperation;
