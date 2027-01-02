//! Public surface for the exact-path native Marketing route
//! (`GET|POST /api/v1/holdings/{holding_slug}/marketing`).
pub use crate::native::adapters::native_r3_marketing::{
    DirectNativeR3CrmActorFactory, NativeR3CrmActorFactory, NativeR3MarketingHttpTarget,
    NativeR3PurchaseInspector, NativeR3PurchasePort, NativeR3WorkspacePorts,
    PgNativeR3MarketingBackend, PgNativeR3PurchaseInspector, ScopedPurchasePort,
    UnboundNativeR3CrmActorFactory,
    UnboundNativeR3PurchaseInspector, UnboundNativeR3PurchasePort, crm_actor_from_marketing_actor,
    form_readiness_value, native_r3_marketing_http_router,
};
pub use crate::native::domain::native_r3_marketing::{
    NativeR3PurchaseAdmission, NativeR3PurchasePurpose, NativeR3PurchaseScope, browser_envelope,
    link_cost_envelope, purchase_admission, receipt_envelope, strip_transport_context,
};
