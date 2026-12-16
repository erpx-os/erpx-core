//! Files-owned purchase-receipt attachment policy and composition port.
//!
//! Pure decisions live in `domain::purchase_receipt_policy`; the owner
//! fact read is the application port below, supplied by composition
//! on the caller's connection. Nothing here grants authority by
//! itself: the port implementation must bind `(target_id,
//! company_id)` against the registered Commerce plan
//! `RD_POLICY_PURCHASE_RECEIPT` (`commerce_rd_policy_purchase_receipt`),
//! the caller must still validate the registered Files policy entry,
//! and the dual-permission precedence quirk (`primary ||
//! commerce.purchase` for reads and writes alike) is preserved
//! exactly as in TypeScript. `authorize_purchase_receipt_attachment_target`
//! returns `Ok(None)` outside `purchase_receipt` so composition can
//! fall through to the next branch, exactly as in TypeScript.
pub use crate::application::purchase_receipt_policy::{
    PurchaseReceiptFactsPort, authorize_purchase_receipt_attachment_target,
};
pub use crate::domain::purchase_receipt_policy::Operation as PurchaseReceiptOperation;
pub use crate::domain::purchase_receipt_policy::{
    PurchaseReceiptActor, PurchaseReceiptFacts, PurchaseReceiptScope, PurchaseReceiptTargetKind,
    purchase_receipt_allowed, purchase_receipt_primary_permission, purchase_receipt_scope,
    target_kind,
};
