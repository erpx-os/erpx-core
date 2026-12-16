//! Native migration slice for the Platform release-acceptance reads.
//!
//! Owner-local successor of the repository read family in
//! `adapters/release-acceptance.ts` (`inputFacts`, `row`, `latest`, `reviews`,
//! `evidenceRow`) and the finance attachment owner read in
//! `adapters/attachments-finance-facts.ts` (`readOwner10`). The axum owner
//! executes the statements on its own pool; the retained TypeScript adapters
//! are strict, fail-closed transports that carry no SQL and no prepared-plan
//! fallback.
//!
//! STOP (lead mount, composition is out of this lane's scope): register one
//! target per Holding and merge the router on the private gateway, e.g.
//! `native_release_acceptance_read::router(pool, vec![
//! ReleaseAcceptanceReadTarget { host, holding_slug, origin }])`, and
//! provision `ERPX_NATIVE_PLATFORM_RELEASE_ACCEPTANCE_READ_CONFIG` (or reuse
//! the owner-write config shape) in the gateway environment. Until mounted,
//! the native transport fails closed with 503.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::{
    ReleaseAcceptanceRead, ReleaseAcceptanceReadFuture, SharedReleaseAcceptanceRead,
};
pub use domain::{
    parse_scope, request_invalid, source_invalid, unavailable, valid_company, valid_id, valid_slug,
    BranchesFact, CurrencyFact, FinanceOwnerRow, ReleaseAcceptanceReadKind, ReleaseEvidenceRow,
    ReleaseInputFacts, ReleaseReviewRow, ReleaseRow, RevisionFact, SetupFact,
};
pub use http::{router, router_for_holdings, router_with_reader, ReleaseAcceptanceReadTarget};
pub use postgres::{
    bind_sql, branches_sql, currency_sql, evidence_sql, finance_sql, latest_sql, reviews_sql,
    revision_sql, row_sql, setup_sql, PgReleaseAcceptanceRead,
};
