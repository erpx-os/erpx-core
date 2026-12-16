//! Public surface for the native R3 Finance purpose-bound posting
//! prerequisites (supply + sales families). Composition mounts the router
//! and supplies session, Company scope, queued authority, purchased reads
//! for the purpose capabilities, locks, the `contextKey` image and the
//! `finance_setup` writes; consumers never import adapter internals.
pub use crate::adapters::native_r3_posting_prereq::{
    AccountRef, ChartRef, ConfirmRateInput, PeriodRef, PostingAccountInput, PostingAccountView,
    PostingChartInput, PostingChartView, PostingDecisionEnvelope, PostingEnvelope, PostingKind,
    PostingPeriodInput, PostingPeriodView, PostingRateInput, PostingRateView,
    PostingSalesDecisionInput, PostingSalesDefaultsInput, PurchaseVerdict, RateRef, RateResult,
    SALES_CAPABILITY, SUPPLY_CAPABILITIES, SalesDefaultRef, SalesDefaultView,
    SalesDefaultsDecisionInput, SalesDefaultsPrepareInput, SalesDefaultsResult,
    SalesPostingSetupView, SalesViewFacts, SupplyPostingPrerequisitesView, SupplyViewFacts,
    data_unavailable, invalid_json, parse_posting_decision_envelope, parse_posting_envelope,
    sales_context_changed, sales_require_command, sales_view, supply_context_changed,
    supply_history_requires_review, supply_require_command, supply_view, valid_context_key,
    validation_failed,
};
pub use crate::adapters::native_r3_posting_prereq_http::{
    PostingPrereqCreateHttpRequest, PostingPrereqHttpBackend, PostingPrereqHttpFuture,
    PostingPrereqHttpState, PostingPrereqHttpTarget, PostingPrereqOriginPolicy,
    PostingPrereqViewHttpRequest, posting_prerequisites_router,
    posting_prerequisites_router_with_origin_policy,
};
pub use crate::adapters::native_r3_posting_prereq_pg::{
    BridgePostingPrereqSessionPort, PgPostingPrereqBackend, PostingPrereqPurchasePort,
    PostingPrereqSession, PostingPrereqSessionContext, PostingPrereqSessionPort,
    PostingPrereqSessionResolver, UnavailablePostingPrereqPurchasePort,
    UnavailablePostingPrereqSessionPort,
};
