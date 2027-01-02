//! Files-owned inventory-transit attachment policy and composition port.
//!
//! Pure decisions live in `domain::inventory_transit_policy`; the
//! owner fact read is the application port below, supplied by
//! composition on the caller's connection. Nothing here grants
//! authority by itself: the port implementation must bind
//! `(target_id, company_id)` against the registered Inventory plan
//! `RD_TRANSIT_ATTACHMENT_DESCRIPTOR`, the caller must still validate
//! the registered Files policy entry, and the responsible-Branch
//! selection stays purpose-dependent exactly as in TypeScript.
//! `authorize_inventory_transit_attachment_target` returns `Ok(None)`
//! outside `inventory_transit` so composition can fall through to the
//! next branch, exactly as in TypeScript.
use crate::application::inventory_transit_policy::{InventoryTransitFactsReadPort, InventoryTransitFactsReadFuture};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError};
use sqlx::PgConnection;
pub use crate::application::inventory_transit_policy::{
    authorize_inventory_transit_attachment_target,
};
pub use crate::domain::inventory_transit_policy::Operation as InventoryTransitOperation;
pub use crate::domain::inventory_transit_policy::{
    InventoryTransitActor, InventoryTransitFacts, InventoryTransitScope,
    InventoryTransitTargetKind, inventory_transit_required_permission,
    inventory_transit_responsible_branch, inventory_transit_scope, target_kind,
};

pub trait InventoryTransitFactsPort: Sync {
    fn read_inventory_transit<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_id: &'a str,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, Option<InventoryTransitFacts>, BusinessError>;
    fn bind_inventory_transit_facts<'c>(
        &'c self,
        c: &'c mut PgConnection,
    ) -> BoundInventoryTransitFacts<'c, Self>
    where
        Self: Sized,
    {
        BoundInventoryTransitFacts { port: self, c }
    }

}

pub struct BoundInventoryTransitFacts<'c, T: InventoryTransitFactsPort> {
    port: &'c T,
    c: &'c mut PgConnection,
}

impl<T: InventoryTransitFactsPort> InventoryTransitFactsReadPort<PgTransactionError<BusinessError>> for BoundInventoryTransitFacts<'_, T> {
    fn read_inventory_transit<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> InventoryTransitFactsReadFuture<'a, Option<InventoryTransitFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.port;
            let connection = &mut *self.c;
            port.read_inventory_transit(connection, target_id, company_id)
                .await
        })
    }
}
