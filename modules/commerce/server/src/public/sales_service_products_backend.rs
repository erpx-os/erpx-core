//! Owner-local Commerce Sales service-products HTTP backend (full view).
pub use crate::adapters::sales_service_products_backend::{
    CAPABILITIES, DenySalesServiceProductsFinance, DenySalesServiceProductsPurchase,
    DenySalesServiceProductsSession, DenySalesServiceProductsTx, PgSalesServiceProductsTx,
    PurchasedAccess, SalesServiceProductFinance, SalesServiceProductsActor,
    SalesServiceProductsBackend, SalesServiceProductsBackendFuture,
    SalesServiceProductsFinancePort, SalesServiceProductsPurchasePort,
    SalesServiceProductsSessionPort, SalesServiceProductsTx, session_required,
};
