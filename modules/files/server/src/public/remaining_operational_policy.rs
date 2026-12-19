//! Files-owned remaining-operational attachment policy and composition ports.
//!
//! Pure decisions live in `domain::remaining_operational_policy`; owner
//! fact reads and version guard/step execution are the application ports
//! below, supplied by composition on the caller's connection. Nothing
//! here grants authority by itself: each port implementation must retain
//! its owner's visibility witness and bind `(target_id, company_id)`, and
//! the caller must still validate the registered Files policy entry.
//! `authorize_remaining_operational_attachment_target` returns `Ok(None)`
//! outside the nine covered families so composition can fall through to
//! the next internal policy, exactly as in TypeScript.
pub use crate::application::remaining_operational_policy::{
    CommerceOrderFactsPort, EcommerceListingFactsPort, InventoryQualitySpecFactsPort,
    InventoryTransferFactsPort, ManufacturingSpecFactsPort, MarketingAssetFactsPort,
    ModuleScopedFactsPort, RemainingOperationalVersionPort, SupplierBillMatchFactsPort,
    VersionGuard,
    authorize_remaining_operational_attachment_target,
    remaining_operational_attachment_record_version_step,
    remaining_operational_attachment_target_version_guard,
};
pub use crate::domain::remaining_operational_policy::Operation as RemainingOperationalOperation;
pub use crate::domain::remaining_operational_policy::{
    InventoryTransferFacts, MarketingAssetFacts, ModuleScopedTarget, OperationalTargetFacts,
    PurchaseOrderFacts, RemainingOperationalActor, RemainingOperationalPolicy,
    RemainingOperationalScope, RemainingOperationalTargetKind, ecommerce_listing_precheck,
    ecommerce_listing_scope, inventory_quality_spec_precheck, inventory_quality_spec_scope,
    inventory_transfer_scope, manufacturing_spec_precheck, manufacturing_spec_scope,
    marketing_asset_precheck, marketing_asset_scope, module_scoped_precheck, module_scoped_scope,
    module_scoped_target, purchase_order_precheck, purchase_order_scope,
    remaining_operational_policies, signed_quote_precheck, signed_quote_scope,
    supplier_bill_match_precheck, supplier_bill_match_scope, target_kind,
};
