//! Composition ports for remaining-operational attachment authorization.
//!
//! Rust port of the TypeScript `OperationalAttachmentUnit` seam in
//! `application/attachments/remaining-operational-policy.ts`. Files owns
//! the permission/operation/purpose/status/scope decisions in
//! `crate::domain::remaining_operational_policy`; the owning modules own
//! the fact reads and the version guard/step SQL. Every port is called on
//! the caller's already-open connection inside its transaction — no port
//! opens a pool, commits, or returns SQL. Composition
//! (platform/composition) supplies the implementations; this module never
//! depends on composition types.
use crate::domain::remaining_operational_policy::{
    InventoryTransferFacts, MarketingAssetFacts, Operation, OperationalTargetFacts,
    PurchaseOrderFacts, RemainingOperationalActor, RemainingOperationalScope,
    RemainingOperationalTargetKind, ecommerce_listing_precheck, ecommerce_listing_scope,
    inventory_quality_spec_precheck, inventory_quality_spec_scope, inventory_transfer_scope,
    manufacturing_spec_precheck, manufacturing_spec_scope, marketing_asset_precheck,
    marketing_asset_scope, module_scoped_precheck, module_scoped_scope, purchase_order_precheck,
    purchase_order_scope, signed_quote_precheck, signed_quote_scope, supplier_bill_match_precheck,
    supplier_bill_match_scope, target_kind,
};
use std::{future::Future, pin::Pin};
use erpx_platform_shared_server::public::BusinessError;

/// Inventory fact read (TypeScript `readInventoryTransfers1`). The
/// implementation binds `(target_id, company_id)` and returns `None` when
/// the transfer is not found in that Company; a returned row is data, not
/// a grant.
pub type InventoryTransferFactsReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait InventoryTransferFactsReadPort<E>: Send where E: From<BusinessError> {
    fn read_inventory_transfer<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> InventoryTransferFactsReadFuture<'a, Option<InventoryTransferFacts>, E>;
}

/// Module-scoped fact read (TypeScript `readModuleScoped`). Composition
/// dispatches by `target_type` to the Assets, Maintenance, Manufacturing
/// or Planning owner read, exactly as the TypeScript adapter unit does,
/// and must reject any other target type instead of widening the read.
/// Returns `None` when the target is not found in the Company.
pub type ModuleScopedFactsReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait ModuleScopedFactsReadPort<E>: Send where E: From<BusinessError> {
    fn read_module_scoped<'a>(
        &'a mut self,
        target_type: &'a str,
        target_id: &'a str,
        company_id: &'a str,
    ) -> ModuleScopedFactsReadFuture<'a, Option<OperationalTargetFacts>, E>;
}

/// Commerce fact reads (TypeScript `readCommerceOrders1` /
/// `readCommerceOrders2`): the purchase-order read carries the order
/// state, the quotation/sales-order read is the plain target row. Both
/// bind `(target_id, company_id)` and return `None` when not found there.
pub type CommerceOrderFactsReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait CommerceOrderFactsReadPort<E>: Send where E: From<BusinessError> {
    fn read_purchase_order<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> CommerceOrderFactsReadFuture<'a, Option<PurchaseOrderFacts>, E>;
    fn read_signed_quote_order<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> CommerceOrderFactsReadFuture<'a, Option<OperationalTargetFacts>, E>;
}

/// Procurement fact read (TypeScript `readProcurementBillMatches1`).
pub type SupplierBillMatchFactsReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait SupplierBillMatchFactsReadPort<E>: Send where E: From<BusinessError> {
    fn read_supplier_bill_match<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> SupplierBillMatchFactsReadFuture<'a, Option<OperationalTargetFacts>, E>;
}

/// Quality fact read (TypeScript `readInventoryQualitySpecs1`).
pub type InventoryQualitySpecFactsReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait InventoryQualitySpecFactsReadPort<E>: Send where E: From<BusinessError> {
    fn read_inventory_quality_spec<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> InventoryQualitySpecFactsReadFuture<'a, Option<OperationalTargetFacts>, E>;
}

/// Ecommerce fact read (TypeScript `readEcommerceListings1`).
pub type EcommerceListingFactsReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait EcommerceListingFactsReadPort<E>: Send where E: From<BusinessError> {
    fn read_ecommerce_listing<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> EcommerceListingFactsReadFuture<'a, Option<OperationalTargetFacts>, E>;
}

/// Marketing fact read (TypeScript `readMarketingAssets1`).
pub type MarketingAssetFactsReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait MarketingAssetFactsReadPort<E>: Send where E: From<BusinessError> {
    fn read_marketing_asset<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> MarketingAssetFactsReadFuture<'a, Option<MarketingAssetFacts>, E>;
}

/// Manufacturing fact read (TypeScript
/// `readManufacturingSpecifications1`).
pub type ManufacturingSpecFactsReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait ManufacturingSpecFactsReadPort<E>: Send where E: From<BusinessError> {
    fn read_manufacturing_spec<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> ManufacturingSpecFactsReadFuture<'a, Option<OperationalTargetFacts>, E>;
}

pub struct VersionGuard<'a> {
    pub target_type: &'a str,
    pub target_id: &'a str,
    pub company_id: &'a str,
    pub version: i64,
    pub index: usize,
}

/// Owner version guard/step executed on the caller's connection,
/// mirroring the TypeScript `versionGuard` / `versionStep` effects. The
/// TypeScript adapter chains the Inventory, Assets, Maintenance,
/// Manufacturing, Planning, Commerce, Procurement, Quality, Ecommerce
/// and Marketing owners and takes the first non-null statement;
/// composition performs that owner selection and must fail closed on a
/// target type the selected owner does not own instead of no-oping.
pub type RemainingOperationalVersionReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait RemainingOperationalVersionReadPort<E>: Send where E: From<BusinessError> {
    fn version_guard<'a>(
        &'a mut self,
        command_id: &'a str,
        call: VersionGuard<'a>,
    ) -> RemainingOperationalVersionReadFuture<'a, (), E>;
    fn version_step<'a>(
        &'a mut self,
        target_type: &'a str,
        target_id: &'a str,
        expected_version: i64,
        now: i64,
    ) -> RemainingOperationalVersionReadFuture<'a, (), E>;
}

/// Authorize one remaining-operational attachment target, mirroring
/// `authorizeRemainingOperationalAttachmentTarget`. Returns `Ok(None)`
/// for any `(target_type, purpose_key)` outside the nine covered
/// families so the caller can fall through to the next internal policy.
/// Permission pre-checks run before the owner read exactly where the
/// TypeScript policy does (the direct-transfer branch fetches first);
/// owner read errors propagate unchanged and domain denials keep their
/// exact codes/messages.
#[allow(clippy::too_many_arguments)]
pub async fn authorize_remaining_operational_attachment_target<E, C>(
    ctx: &mut C,
    actor: &RemainingOperationalActor,
    target_type: &str,
    purpose_key: &str,
    target_id: &str,
    operation: Operation,
) -> Result<Option<RemainingOperationalScope>, E>
where
    E: From<BusinessError>,
    C: InventoryTransferFactsReadPort<E> +
        ModuleScopedFactsReadPort<E> +
        CommerceOrderFactsReadPort<E> +
        SupplierBillMatchFactsReadPort<E> +
        InventoryQualitySpecFactsReadPort<E> +
        EcommerceListingFactsReadPort<E> +
        MarketingAssetFactsReadPort<E> +
        ManufacturingSpecFactsReadPort<E>,

{
    match target_kind(target_type, purpose_key) {
        None => Ok(None),
        Some(RemainingOperationalTargetKind::InventoryTransferDirectReceipt) => {
            let row = ctx
                .read_inventory_transfer(target_id, &actor.company_id)
                .await?;
            Ok(Some(inventory_transfer_scope(
                actor,
                operation,
                row.as_ref(),
            )?))
        }
        Some(RemainingOperationalTargetKind::ModuleScoped(target)) => {
            let target_type: &'static str = target.target_type();
            module_scoped_precheck(actor, operation, target)?;
            let row = ctx
                .read_module_scoped(target_type, target_id, &actor.company_id)
                .await?;
            Ok(Some(module_scoped_scope(actor, operation, row.as_ref())?))
        }
        Some(RemainingOperationalTargetKind::PurchaseOrderSupplierPromise) => {
            purchase_order_precheck(actor, operation)?;
            let row = ctx
                .read_purchase_order(target_id, &actor.company_id)
                .await?;
            Ok(Some(purchase_order_scope(actor, operation, row.as_ref())?))
        }
        Some(RemainingOperationalTargetKind::CommerceOrderSignedQuote) => {
            signed_quote_precheck(actor, operation)?;
            let row = ctx
                .read_signed_quote_order(target_id, &actor.company_id)
                .await?;
            Ok(Some(signed_quote_scope(actor, operation, row.as_ref())?))
        }
        Some(RemainingOperationalTargetKind::SupplierBillMatch) => {
            supplier_bill_match_precheck(actor, operation)?;
            let row = ctx
                .read_supplier_bill_match(target_id, &actor.company_id)
                .await?;
            Ok(Some(supplier_bill_match_scope(
                actor,
                operation,
                row.as_ref(),
            )?))
        }
        Some(RemainingOperationalTargetKind::InventoryQualitySpec) => {
            inventory_quality_spec_precheck(actor, operation)?;
            let row = ctx
                .read_inventory_quality_spec(target_id, &actor.company_id)
                .await?;
            Ok(Some(inventory_quality_spec_scope(
                actor,
                operation,
                row.as_ref(),
            )?))
        }
        Some(RemainingOperationalTargetKind::EcommerceListing) => {
            ecommerce_listing_precheck(actor, operation)?;
            let row = ctx
                .read_ecommerce_listing(target_id, &actor.company_id)
                .await?;
            Ok(Some(ecommerce_listing_scope(
                actor,
                operation,
                row.as_ref(),
            )?))
        }
        Some(RemainingOperationalTargetKind::MarketingAsset) => {
            marketing_asset_precheck(actor, operation)?;
            let row = ctx
                .read_marketing_asset(target_id, &actor.company_id)
                .await?;
            Ok(Some(marketing_asset_scope(
                actor,
                purpose_key,
                operation,
                row.as_ref(),
            )?))
        }
        Some(RemainingOperationalTargetKind::ManufacturingSpec) => {
            manufacturing_spec_precheck(actor, operation)?;
            let row = ctx
                .read_manufacturing_spec(target_id, &actor.company_id)
                .await?;
            Ok(Some(manufacturing_spec_scope(
                actor,
                operation,
                row.as_ref(),
            )?))
        }
    }
}

/// Passthrough mirroring `remainingOperationalAttachmentTargetVersionGuard`:
/// the caller routes to the owning port and this helper only forwards the
/// exact command identity and index.
#[allow(clippy::too_many_arguments)]
pub async fn remaining_operational_attachment_target_version_guard<E, V>(
    port: &mut V,
    command_id: &str,
    target_type: &str,
    target_id: &str,
    company_id: &str,
    version: i64,
    index: usize,
) -> Result<(), E>
where
    E: From<BusinessError>,
    V: RemainingOperationalVersionReadPort<E>,

{
    port.version_guard(
        command_id,
        VersionGuard {
            target_type,
            target_id,
            company_id,
            version,
            index,
        },
    )
    .await
}

/// Passthrough mirroring `remainingOperationalAttachmentRecordVersionStep`.
pub async fn remaining_operational_attachment_record_version_step<E, V>(
    port: &mut V,
    target_type: &str,
    target_id: &str,
    expected_version: i64,
    now: i64,
) -> Result<(), E>
where
    E: From<BusinessError>,
    V: RemainingOperationalVersionReadPort<E>,

{
    port.version_step(target_type, target_id, expected_version, now)
        .await
}
