//! Public surface for the native Assets financial-assets reads.
//!
//! Composition mount (`erpx-assets-server`):
//! ```ignore
//! use std::sync::Arc;
//! let backend = Arc::new(
//!     erpx_assets_server::public::financial_assets_http::PgFinancialAssetsBackend::new(
//!         holding_pool, company_id, user_id,
//!     )
//!     .with_capabilities(capabilities)
//!     .with_context_key(context_key),
//! );
//! erpx_assets_server::public::financial_assets_http::financial_assets_router(vec![
//!     erpx_assets_server::public::financial_assets_http::FinancialAssetsTarget::new(
//!         host, holding_slug, company_id, backend,
//!     ),
//! ])?
//! ```
//! Each target carries its exact Host, Holding slug, Company and an
//! `Arc<dyn FinancialAssetsBackend>` (normally [`PgFinancialAssetsBackend`],
//! the real company-scoped SQL backend). POST financial commands are
//! registered by `asset_accounting_http`; see that module.
pub use crate::adapters::financial_assets_http::{
    ACCOUNT_OPTIONS_SQL, ASSET_DETAIL_SQL, ASSET_LIST_SQL, DEPRECIATIONS_SQL, DIMENSIONS_SQL,
    DIMENSION_VALUES_SQL, DISPOSALS_SQL, EVENTS_SQL, FinancialAssetsBackend,
    FinancialAssetsFuture, FinancialAssetsReadRequest, FinancialAssetsTarget,
    PERIOD_OPTIONS_SQL, PHYSICAL_LINKS_SQL, PREREQ_ACCOUNTS_SQL, PREREQ_CHARTS_SQL,
    PREREQ_MONEY_SQL, PREREQ_PERIODS_SQL, PREREQ_RATES_SQL, PgFinancialAssetsBackend,
    PgFinancialAssetsCapabilities, SOURCE_INVALID_SQL, Subpath, financial_assets_router,
    parse_subpath, strip_rate_trailing_zeros,
};
