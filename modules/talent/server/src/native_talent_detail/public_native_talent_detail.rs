//! Stable owner surface for the native Talent application-detail read.
//!
//! Domain facts, the read-only query/handler port, the real sqlx reader and
//! the axum router constructor. Composition mounts the router with an owner
//! pool; nothing here prepares SQL in TypeScript or falls back to a TS reader.

pub use crate::native_talent_detail::native_talent_detail::{
    PgTalentDetailRead, TalentDetailBrowserAuthorization, TalentDetailTarget, router,
    router_for_holdings, router_for_holdings_with_purchases, router_with_reader,
};
pub use crate::native_talent_detail::application_native_talent_detail::{
    TalentDetailHandler, TalentDetailPurchases, TalentDetailQuery, TalentDetailRead,
    TalentDetailReadFuture,
};
pub use crate::native_talent_detail::domain_native_talent_detail::{
    DETAIL_APPLICATION_SQL, DETAIL_HANDOFF_SQL, DETAIL_HISTORY_SQL, DETAIL_OFFER_RECEIPT_SQL,
    DETAIL_OFFER_SQL, DETAIL_OWNERS_SQL, DETAIL_PROPOSAL_SQL, MAX_IDENTIFIER, TalentDetail,
    application_not_found, invalid, validate_id, validate_optional_scope,
};
