//! Native Commerce Sales service-product catalogue owner reads/writes.
pub use crate::adapters::sales_service_products::{
    create_sales_service_product, list_sales_service_products,
};
pub use crate::domain::sales_service_products::{
    CREATE_OPERATION, SalesServiceProductInput, SalesServiceProductsView,
    SalesServiceUnavailableReason, parse as parse_sales_service_product,
};
