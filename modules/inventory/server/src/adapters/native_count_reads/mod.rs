//! Native owner slice for the stock-count GET reads (list, detail,
//! options).
//!
//! `application` owns the retained gate order and SQL binds;
//! `http` owns only transport (registered targets + `{data}` envelope).
//! Composition owns the mount, the account proof, actor projection,
//! enforcement mode, queued-authority outcome and every port binding
//! (purchase access, marked-count authority, Workflow history,
//! Commerce/Finance options). The retained TypeScript route and
//! adapter stay live until composition mounts this router behind a
//! gateway entry; `initial-physical/*` stays TypeScript.

pub mod application;
pub mod domain;
pub mod http;
pub mod postgres;

pub use application::{
    CountDetail, CountHistoryReadPort, CountOptionsData, CountOptionsReadPort, CountPage,
    UnavailableCountHistoryReadPort, UnavailableCountOptionsReadPort, read_count_detail_pg,
    read_count_list_pg, read_count_options_pg, read_count_page_pg,
};
pub use domain::{
    COUNT_CAPABILITIES, CountPageCursor, CountPageQuery, DETAIL_PATH, LIST_PATH,
    MAX_PAGE_QUERY_LEN, MAX_PAGE_STATUS_LEN, PAGE_PATH, PAGE_SIZE, decode_page_cursor,
    encode_page_cursor, invalid_cursor, list_kind, not_found, package_required, page_kind,
    page_scope_hash, probe_kind, scope_required, unavailable, valid_id, valid_slug,
};
pub use http::{
    CountDetailHttpFuture, CountDetailHttpRequest, CountListHttpFuture, CountListHttpRequest,
    CountOptionsHttpFuture, CountPageHttpFuture, CountPageHttpRequest, CountReadTarget,
    InventoryCountReadHttpBackend, router,
};
pub use postgres::{
    CURRENCY_KIND, HISTORY_KIND, PRODUCTS_KIND, PgCountHistoryReadPort, PgCountOptionsReadPort,
    SQL_FUNCTIONAL_CURRENCY, SQL_HISTORY, SQL_PRODUCTS_ACTIVE, SQL_STOCK_OPTIONS,
    SQL_WAREHOUSES_ACTIVE, STOCK_KIND, WAREHOUSES_KIND, currency_statement, history_statement,
    page_statement, products_statement, stock_statement, warehouses_statement,
};
