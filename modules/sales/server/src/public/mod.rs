//! The Sales owner's supported Rust interface.
pub mod customer_followup_commands;
pub mod customer_followup_work;
pub mod notification_commands;
pub mod native_sales_read_sql;
pub mod sales_documents;
pub mod commerce_order_price_guard;
pub mod commerce_selected_pricing;
pub mod sales_documents_http;
pub mod sales_service_products;
pub mod sales_service_products_http;
pub mod sales_order_cancellation;
pub mod sales_order_cancellation_http;
pub mod sales_price_lists;
pub mod sales_price_lists_http;
pub mod sales_recipient;
pub mod sales_notification_execution;
pub mod sales_notification_reconciliation;
pub mod sales_today;
pub mod sales_today_http;

pub mod portal_commerce_locks;
pub mod native_lane_30;
pub mod native_r3_followup_detail;
pub mod native_r3_followup_workspace;
pub mod native_r3_marketing;
