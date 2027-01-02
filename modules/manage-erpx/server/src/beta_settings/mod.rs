//! Native beta settings owner facts for manage_erpx.
//!
//! The policy point read and the AI-usage aggregate moved from caller-planned
//! statements to this owner-local axum router. The router owns the
//! byte-identical registered sqlx queries, the Company and month scope and
//! the response envelope; cross-owner settings facts (files, reports,
//! billing) stay behind composition.

pub mod application;
pub mod domain;
pub mod http;
pub mod postgres;

pub use application::{BetaSettingsFuture, BetaSettingsQuery, load};
pub use domain::{
    BetaSettingsFacts, BetaSettingsPolicy, BetaSettingsResponse, BetaSettingsUsage,
    configuration_invalid, invalid_request, missing, unavailable, valid_month,
};
pub use http::{BetaSettingsTarget, router, router_for_holdings, router_with_reader};
pub use postgres::PgBetaSettingsQuery;
