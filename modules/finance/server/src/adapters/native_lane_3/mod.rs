//! Native migration lane 3 for finance.
//!
//! Owner-local successor of the live invoice-line read in
//! `adapters/invoice-line-read.rs`. The axum router owns the SQL, the projection,
//! the company scope and the response shape; the retained TypeScript adapter is
//! a strict, fail-closed transport with no SQL fallback.

pub mod application;
pub mod domain;
pub mod http;
pub mod postgres;
pub mod setup_counts;
pub mod starter_probes;

pub use application::{
    InvoiceLineRead, InvoiceLineReadFuture, current_invoice_lines, current_invoice_lines_arc,
};
pub use domain::{
    INVOICE_LINES_SQL, InvoiceLine, InvoiceLineRequest, InvoiceLinesData, InvoiceLinesResponse,
    invalid, result_oracle, sql_oracle, unavailable, valid_id,
};
pub use http::{
    LaneTarget, router, router_for_holdings, router_for_holdings_with_actor, router_with_actor,
    router_with_reader, router_with_reader_and_actor,
};
pub use postgres::{BIND_ORDER, PgInvoiceLineRead};
pub use setup_counts::{
    PgSetupCountsRead, SQL_ACCOUNT_COUNT, SQL_BANK_COUNT, SQL_FIRST_CURRENCY, SQL_PERIOD_COUNT,
    SQL_TAX_COUNT, SetupCounts, SetupCountsRead, SetupData, SetupResponse, read_setup,
    result_oracle as setup_result_oracle, setup_router, setup_router_for_holdings,
    setup_router_for_holdings_with_actor, setup_router_with_actor, setup_router_with_reader,
    setup_router_with_reader_and_actor, sql_oracles as setup_sql_oracles,
};
pub use starter_probes::{
    PgStarterProbeRead, ProbeRequest, ProbesData, ProbesResponse, SQL_EXISTING_CHART,
    SQL_OVERLAPPING_PERIOD, StarterProbeRead, StarterProbes, read_probes,
    result_oracle as starter_result_oracle, sql_oracles as starter_sql_oracles, starter_router,
    starter_router_for_holdings, starter_router_for_holdings_with_actor, starter_router_with_actor,
    starter_router_with_reader, starter_router_with_reader_and_actor,
};
