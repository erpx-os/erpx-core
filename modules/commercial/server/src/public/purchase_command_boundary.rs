//! Native Company purchase-command boundary; owner authority stays separate.
pub use crate::adapters::purchase_command_boundary::{
    PURCHASE_AFTER_STEP, PURCHASE_BEFORE_STEP, PURCHASE_SHADOW_OBSERVATION_FIELDS,
    PurchaseCommandBoundary, PurchaseCommandReceipt, PurchaseCommandScope,
    lock_company_purchase_advisory_sources, lock_company_purchase_read_sources,
    lock_holding_purchase_read_sources, lock_portal_purchase_writer_fence,
    purchase_command_failure,
};
pub use crate::adapters::purchased_capability_sql::PurchaseShadowCheckedObservation;
