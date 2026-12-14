//! Stable public export for the native stock-count GET owner slice.
//! Composition mounts `router` behind the gateway entry; no TypeScript
//! fallback is exposed and this crate never edits composition.

pub use crate::adapters::native_count_reads::{
    COUNT_CAPABILITIES, CURRENCY_KIND, CountDetail, CountDetailHttpFuture, CountDetailHttpRequest,
    CountHistoryReadPort, CountListHttpFuture, CountListHttpRequest, CountOptionsData,
    CountOptionsHttpFuture, CountOptionsReadPort, CountPage, CountPageCursor, CountPageHttpFuture,
    CountPageHttpRequest, CountPageQuery, CountReadTarget, DETAIL_PATH, HISTORY_KIND,
    InventoryCountReadHttpBackend, LIST_PATH, MAX_PAGE_QUERY_LEN, MAX_PAGE_STATUS_LEN, PAGE_PATH,
    PAGE_SIZE, PRODUCTS_KIND, PgCountHistoryReadPort, PgCountOptionsReadPort,
    SQL_FUNCTIONAL_CURRENCY, SQL_HISTORY, SQL_PRODUCTS_ACTIVE, SQL_STOCK_OPTIONS,
    SQL_WAREHOUSES_ACTIVE, STOCK_KIND, UnavailableCountHistoryReadPort,
    UnavailableCountOptionsReadPort, WAREHOUSES_KIND, currency_statement, decode_page_cursor,
    encode_page_cursor, history_statement, invalid_cursor, list_kind, not_found, package_required,
    page_kind, page_scope_hash, page_statement, probe_kind, products_statement,
    read_count_detail_pg, read_count_list_pg, read_count_options_pg, read_count_page_pg, router,
    scope_required, stock_statement, unavailable, valid_id, valid_slug, warehouses_statement,
};
