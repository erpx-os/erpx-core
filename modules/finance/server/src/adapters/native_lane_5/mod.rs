//! Native migration lane 5 for finance.
//!
//! Owner-local successor of the five TypeScript `sales-customer-sources`
//! statements over `finance_parties`, the four record-supplement facts, and
//! the two `salesWorkspace` list statements. The axum router owns the SQL,
//! page cursor and response shape; the retained TypeScript consumer only
//! transports bounded Holding/company identities and registered read
//! arguments. There is no SQL fallback: a missing or malformed native
//! runtime fails closed with a 503.

pub mod application;
pub mod domain;
pub mod http;
pub mod postgres;

pub use application::{
    CustomerRead, CustomerReadFuture, RecordFactsRead, SalesListRead, handle, handle_record_facts,
    handle_sales_list,
};
pub use domain::{
    CustomerPage, CustomerReadRequest, CustomerReadResponse, LaneTarget, RecordFactsRequest,
    SALES_INVOICE_SCOPE_SQL, SALES_INVOICES_SQL, SALES_RECEIPTS_SQL, SW_KIND_INVOICES,
    SW_KIND_RECEIPTS, SalesListRequest, sales_scope_hash, scope_hash,
};
pub use http::{
    customer_read_router, customer_read_router_with_actor, record_facts_router_for_holdings,
    record_facts_router_for_holdings_with_actor, router_for_holdings,
    router_for_holdings_with_actor, sales_list_router_for_holdings,
    sales_list_router_for_holdings_with_actor,
};
pub use postgres::{PgCustomerRead, PgRecordFactsRead, PgSalesListRead};
