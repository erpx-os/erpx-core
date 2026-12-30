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
use crate::application::remaining_operational_policy::{InventoryTransferFactsReadPort, InventoryTransferFactsReadFuture, ModuleScopedFactsReadPort, ModuleScopedFactsReadFuture, CommerceOrderFactsReadPort, CommerceOrderFactsReadFuture, SupplierBillMatchFactsReadPort, SupplierBillMatchFactsReadFuture, InventoryQualitySpecFactsReadPort, InventoryQualitySpecFactsReadFuture, EcommerceListingFactsReadPort, EcommerceListingFactsReadFuture, MarketingAssetFactsReadPort, MarketingAssetFactsReadFuture, ManufacturingSpecFactsReadPort, ManufacturingSpecFactsReadFuture, RemainingOperationalVersionReadPort, RemainingOperationalVersionReadFuture};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError};
use sqlx::PgConnection;
pub use crate::application::remaining_operational_policy::{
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

pub trait RemainingOperationalVersionPort: Sync {
    fn version_guard<'a>(
        &'a self,
        c: &'a mut PgConnection,
        command_id: &'a str,
        call: VersionGuard<'a>,
    ) -> PgWorkFuture<'a, (), BusinessError>;

    fn version_step<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_type: &'a str,
        target_id: &'a str,
        expected_version: i64,
        now: i64,
    ) -> PgWorkFuture<'a, (), BusinessError>;
    fn bind_remaining_operational_version<'c>(
        &'c self,
        c: &'c mut PgConnection,
    ) -> BoundRemainingOperationalVersion<'c, Self>
    where
        Self: Sized,
    {
        BoundRemainingOperationalVersion { port: self, c }
    }

}

pub struct BoundRemainingOperationalVersion<'c, T: RemainingOperationalVersionPort> {
    port: &'c T,
    c: &'c mut PgConnection,
}

impl<T: RemainingOperationalVersionPort> RemainingOperationalVersionReadPort<PgTransactionError<BusinessError>> for BoundRemainingOperationalVersion<'_, T> {
    fn version_guard<'a>(
        &'a mut self,
        command_id: &'a str,
        call: VersionGuard<'a>,
    ) -> RemainingOperationalVersionReadFuture<'a, (), PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.port;
            let connection = &mut *self.c;
            port.version_guard(connection, command_id, call)
                .await
        })
    }
    fn version_step<'a>(
        &'a mut self,
        target_type: &'a str,
        target_id: &'a str,
        expected_version: i64,
        now: i64,
    ) -> RemainingOperationalVersionReadFuture<'a, (), PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.port;
            let connection = &mut *self.c;
            port.version_step(connection, target_type, target_id, expected_version, now)
                .await
        })
    }
}

pub struct BoundRemainingOperational<'c, A: InventoryTransferFactsPort, B: ModuleScopedFactsPort, C: CommerceOrderFactsPort, D: SupplierBillMatchFactsPort, E: InventoryQualitySpecFactsPort, F: EcommerceListingFactsPort, G: MarketingAssetFactsPort, H: ManufacturingSpecFactsPort> {
    inventory_transfer_facts: &'c A,
    module_scoped_facts: &'c B,
    commerce_order_facts: &'c C,
    supplier_bill_match_facts: &'c D,
    inventory_quality_spec_facts: &'c E,
    ecommerce_listing_facts: &'c F,
    marketing_asset_facts: &'c G,
    manufacturing_spec_facts: &'c H,
    c: &'c mut PgConnection,
}

impl<'c, A: InventoryTransferFactsPort, B: ModuleScopedFactsPort, C: CommerceOrderFactsPort, D: SupplierBillMatchFactsPort, E: InventoryQualitySpecFactsPort, F: EcommerceListingFactsPort, G: MarketingAssetFactsPort, H: ManufacturingSpecFactsPort> BoundRemainingOperational<'c, A, B, C, D, E, F, G, H> {
    pub fn new(inventory_transfer_facts: &'c A, module_scoped_facts: &'c B, commerce_order_facts: &'c C, supplier_bill_match_facts: &'c D, inventory_quality_spec_facts: &'c E, ecommerce_listing_facts: &'c F, marketing_asset_facts: &'c G, manufacturing_spec_facts: &'c H, c: &'c mut PgConnection) -> Self {
        Self { inventory_transfer_facts, module_scoped_facts, commerce_order_facts, supplier_bill_match_facts, inventory_quality_spec_facts, ecommerce_listing_facts, marketing_asset_facts, manufacturing_spec_facts, c }
    }
}

impl<A: InventoryTransferFactsPort, B: ModuleScopedFactsPort, C: CommerceOrderFactsPort, D: SupplierBillMatchFactsPort, E: InventoryQualitySpecFactsPort, F: EcommerceListingFactsPort, G: MarketingAssetFactsPort, H: ManufacturingSpecFactsPort> InventoryTransferFactsReadPort<PgTransactionError<BusinessError>> for BoundRemainingOperational<'_, A, B, C, D, E, F, G, H> {
    fn read_inventory_transfer<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> InventoryTransferFactsReadFuture<'a, Option<InventoryTransferFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.inventory_transfer_facts;
            let connection = &mut *self.c;
            port.read_inventory_transfer(connection, target_id, company_id)
                .await
        })
    }
}

impl<A: InventoryTransferFactsPort, B: ModuleScopedFactsPort, C: CommerceOrderFactsPort, D: SupplierBillMatchFactsPort, E: InventoryQualitySpecFactsPort, F: EcommerceListingFactsPort, G: MarketingAssetFactsPort, H: ManufacturingSpecFactsPort> ModuleScopedFactsReadPort<PgTransactionError<BusinessError>> for BoundRemainingOperational<'_, A, B, C, D, E, F, G, H> {
    fn read_module_scoped<'a>(
        &'a mut self,
        target_type: &'a str,
        target_id: &'a str,
        company_id: &'a str,
    ) -> ModuleScopedFactsReadFuture<'a, Option<OperationalTargetFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.module_scoped_facts;
            let connection = &mut *self.c;
            port.read_module_scoped(connection, target_type, target_id, company_id)
                .await
        })
    }
}

impl<A: InventoryTransferFactsPort, B: ModuleScopedFactsPort, C: CommerceOrderFactsPort, D: SupplierBillMatchFactsPort, E: InventoryQualitySpecFactsPort, F: EcommerceListingFactsPort, G: MarketingAssetFactsPort, H: ManufacturingSpecFactsPort> CommerceOrderFactsReadPort<PgTransactionError<BusinessError>> for BoundRemainingOperational<'_, A, B, C, D, E, F, G, H> {
    fn read_purchase_order<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> CommerceOrderFactsReadFuture<'a, Option<PurchaseOrderFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.commerce_order_facts;
            let connection = &mut *self.c;
            port.read_purchase_order(connection, target_id, company_id)
                .await
        })
    }
    fn read_signed_quote_order<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> CommerceOrderFactsReadFuture<'a, Option<OperationalTargetFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.commerce_order_facts;
            let connection = &mut *self.c;
            port.read_signed_quote_order(connection, target_id, company_id)
                .await
        })
    }
}

impl<A: InventoryTransferFactsPort, B: ModuleScopedFactsPort, C: CommerceOrderFactsPort, D: SupplierBillMatchFactsPort, E: InventoryQualitySpecFactsPort, F: EcommerceListingFactsPort, G: MarketingAssetFactsPort, H: ManufacturingSpecFactsPort> SupplierBillMatchFactsReadPort<PgTransactionError<BusinessError>> for BoundRemainingOperational<'_, A, B, C, D, E, F, G, H> {
    fn read_supplier_bill_match<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> SupplierBillMatchFactsReadFuture<'a, Option<OperationalTargetFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.supplier_bill_match_facts;
            let connection = &mut *self.c;
            port.read_supplier_bill_match(connection, target_id, company_id)
                .await
        })
    }
}

impl<A: InventoryTransferFactsPort, B: ModuleScopedFactsPort, C: CommerceOrderFactsPort, D: SupplierBillMatchFactsPort, E: InventoryQualitySpecFactsPort, F: EcommerceListingFactsPort, G: MarketingAssetFactsPort, H: ManufacturingSpecFactsPort> InventoryQualitySpecFactsReadPort<PgTransactionError<BusinessError>> for BoundRemainingOperational<'_, A, B, C, D, E, F, G, H> {
    fn read_inventory_quality_spec<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> InventoryQualitySpecFactsReadFuture<'a, Option<OperationalTargetFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.inventory_quality_spec_facts;
            let connection = &mut *self.c;
            port.read_inventory_quality_spec(connection, target_id, company_id)
                .await
        })
    }
}

impl<A: InventoryTransferFactsPort, B: ModuleScopedFactsPort, C: CommerceOrderFactsPort, D: SupplierBillMatchFactsPort, E: InventoryQualitySpecFactsPort, F: EcommerceListingFactsPort, G: MarketingAssetFactsPort, H: ManufacturingSpecFactsPort> EcommerceListingFactsReadPort<PgTransactionError<BusinessError>> for BoundRemainingOperational<'_, A, B, C, D, E, F, G, H> {
    fn read_ecommerce_listing<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> EcommerceListingFactsReadFuture<'a, Option<OperationalTargetFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.ecommerce_listing_facts;
            let connection = &mut *self.c;
            port.read_ecommerce_listing(connection, target_id, company_id)
                .await
        })
    }
}

impl<A: InventoryTransferFactsPort, B: ModuleScopedFactsPort, C: CommerceOrderFactsPort, D: SupplierBillMatchFactsPort, E: InventoryQualitySpecFactsPort, F: EcommerceListingFactsPort, G: MarketingAssetFactsPort, H: ManufacturingSpecFactsPort> MarketingAssetFactsReadPort<PgTransactionError<BusinessError>> for BoundRemainingOperational<'_, A, B, C, D, E, F, G, H> {
    fn read_marketing_asset<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> MarketingAssetFactsReadFuture<'a, Option<MarketingAssetFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.marketing_asset_facts;
            let connection = &mut *self.c;
            port.read_marketing_asset(connection, target_id, company_id)
                .await
        })
    }
}

impl<A: InventoryTransferFactsPort, B: ModuleScopedFactsPort, C: CommerceOrderFactsPort, D: SupplierBillMatchFactsPort, E: InventoryQualitySpecFactsPort, F: EcommerceListingFactsPort, G: MarketingAssetFactsPort, H: ManufacturingSpecFactsPort> ManufacturingSpecFactsReadPort<PgTransactionError<BusinessError>> for BoundRemainingOperational<'_, A, B, C, D, E, F, G, H> {
    fn read_manufacturing_spec<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> ManufacturingSpecFactsReadFuture<'a, Option<OperationalTargetFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.manufacturing_spec_facts;
            let connection = &mut *self.c;
            port.read_manufacturing_spec(connection, target_id, company_id)
                .await
        })
    }
}

pub trait InventoryTransferFactsPort: Sync {
    fn read_inventory_transfer<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_id: &'a str,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, Option<InventoryTransferFacts>, BusinessError>;
}

pub trait ModuleScopedFactsPort: Sync {
    fn read_module_scoped<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_type: &'a str,
        target_id: &'a str,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, Option<OperationalTargetFacts>, BusinessError>;
}

pub trait CommerceOrderFactsPort: Sync {
    fn read_purchase_order<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_id: &'a str,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, Option<PurchaseOrderFacts>, BusinessError>;

    fn read_signed_quote_order<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_id: &'a str,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, Option<OperationalTargetFacts>, BusinessError>;
}

pub trait SupplierBillMatchFactsPort: Sync {
    fn read_supplier_bill_match<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_id: &'a str,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, Option<OperationalTargetFacts>, BusinessError>;
}

pub trait InventoryQualitySpecFactsPort: Sync {
    fn read_inventory_quality_spec<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_id: &'a str,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, Option<OperationalTargetFacts>, BusinessError>;
}

pub trait EcommerceListingFactsPort: Sync {
    fn read_ecommerce_listing<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_id: &'a str,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, Option<OperationalTargetFacts>, BusinessError>;
}

pub trait MarketingAssetFactsPort: Sync {
    fn read_marketing_asset<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_id: &'a str,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, Option<MarketingAssetFacts>, BusinessError>;
}

pub trait ManufacturingSpecFactsPort: Sync {
    fn read_manufacturing_spec<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_id: &'a str,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, Option<OperationalTargetFacts>, BusinessError>;
}
