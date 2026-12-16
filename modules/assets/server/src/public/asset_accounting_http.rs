//! Public surface for the native Assets accounting commands.
//!
//! Composition mount (`erpx-assets-server`): the real backend is the
//! Finance-owned unit behind this transport seam:
//! ```ignore
//! use std::sync::Arc;
//! let backend = Arc::new(
//!     erpx_finance_server::public::asset_accounting::FinanceAssetAccountingBackend::new(
//!         authority,
//!         Arc::new(
//!             erpx_finance_server::public::asset_accounting::PgAssetAccountingPorts::new(
//!                 holding_pool,
//!                 erpx_finance_server::public::asset_accounting::PgAssetAccountingPortsOptions::default(),
//!             ),
//!         ),
//!         prerequisites,
//!     ),
//! );
//! erpx_assets_server::public::asset_accounting_http::asset_accounting_router(vec![
//!     erpx_assets_server::public::asset_accounting_http::AssetAccountingTarget::new(
//!         host, holding_slug, company_id, origin, backend,
//!     ),
//! ])?
//! ```
//! Until the Finance authority/ports are wired, mount
//! [`AssetAccountingTarget::fail_closed`] instead: every command answers
//! `503 ASSETS_ACCOUNTING_UNAVAILABLE`. GET reads stay in
//! `financial_assets_http`.
pub use crate::adapters::asset_accounting_http::{
    AccountingCommand, AssetAccountingBackend, AssetAccountingCommandRequest,
    AssetAccountingFuture, AssetAccountingTarget, DisposalDecision, asset_accounting_router,
    parse_accounting_command,
};
pub use crate::adapters::asset_accounting_unavailable::{
    ASSETS_ACCOUNTING_UNAVAILABLE_CODE, ASSETS_ACCOUNTING_UNAVAILABLE_MESSAGE,
    UnavailableAssetAccountingBackend,
};
