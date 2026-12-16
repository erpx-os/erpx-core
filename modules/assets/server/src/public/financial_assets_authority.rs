//! Public surface for per-request financial-assets actor authority.
//!
//! Composition mount (`erpx-assets-server`): bind the session port from
//! the verified Account/Holding session (the `HoldingWorkAuthorizer`
//! pattern behind `NativeAssetReadActorSource`) and the purchase port from
//! the Commercial purchased-access reader, then mount the authorizing
//! backend on the financial-assets target:
//! ```ignore
//! use std::sync::Arc;
//! let authority = Arc::new(
//!     erpx_assets_server::public::financial_assets_authority::PgFinancialAssetsAuthority::new(
//!         session_port, purchase_port,
//!     ),
//! );
//! let backend = Arc::new(
//!     erpx_assets_server::public::financial_assets_authority::AuthorizingFinancialAssetsBackend::new(
//!         authority, holding_pool,
//!     ),
//! );
//! erpx_assets_server::public::financial_assets_http::financial_assets_router(vec![
//!     erpx_assets_server::public::financial_assets_http::FinancialAssetsTarget::new(
//!         host, holding_slug, company_id, backend,
//!     ),
//! ])?
//! ```
//! Until both ports are bound, `PgFinancialAssetsAuthority::fail_closed()`
//! (or leaving the target on the unavailable `PgFinancialAssetsBackend`)
//! keeps GET fail-closed. POST commands stay behind the Finance owner
//! backend (`asset_accounting_http`); see `oc601-assets-authority.md`.
pub use crate::adapters::financial_assets_authority::{
    AuthorizingFinancialAssetsBackend, FinancialAssetsActor, FinancialAssetsAuthorityPort,
    FinancialAssetsPurchasePort, FinancialAssetsSessionActor, FinancialAssetsSessionPort,
    FinancialPurchasedAccess, PgFinancialAssetsAuthority, PurchasedCapability,
    UnavailableFinancialAssetsPurchase, UnavailableFinancialAssetsSession,
};
