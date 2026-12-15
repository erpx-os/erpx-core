//! Public surface for the native R3 Finance purpose-bound posting
//! prerequisites (supply + sales families). Composition mounts the router
//! and supplies session, Company scope, queued authority, purchased reads
//! for the purpose capabilities, locks, the `contextKey` image and the
//! `finance_setup` writes; consumers never import adapter internals.
pub use crate::adapters::native_r3_posting_prereq::{
    data_unavailable, invalid_json, parse_posting_decision_envelope, parse_posting_envelope,
    sales_context_changed, sales_require_command, sales_view, supply_context_changed,
    supply_history_requires_review, supply_require_command, supply_view, valid_context_key,
    validation_failed, AccountRef, ChartRef, ConfirmRateInput, PeriodRef, PostingAccountInput,
    PostingAccountView, PostingChartInput, PostingChartView, PostingDecisionEnvelope,
    PostingEnvelope, PostingKind, PostingPeriodInput, PostingPeriodView, PostingRateInput,
    PostingRateView, PostingSalesDecisionInput, PostingSalesDefaultsInput, PurchaseVerdict,
    RateRef, RateResult, SalesDefaultRef, SalesDefaultView, SalesDefaultsDecisionInput,
    SalesDefaultsPrepareInput, SalesDefaultsResult, SalesPostingSetupView, SalesViewFacts,
    SupplyPostingPrerequisitesView, SupplyViewFacts, SALES_CAPABILITY, SUPPLY_CAPABILITIES,
};
pub use crate::adapters::native_r3_posting_prereq_pg::{
    BridgePostingPrereqSessionPort, PgPostingPrereqBackend, confirm_rate_writer, PostingPrereqPurchasePort,
    PostingPrereqSession, PostingPrereqSessionContext, PostingPrereqSessionPort,
    PostingPrereqSessionResolver, UnavailablePostingPrereqPurchasePort,
    UnavailablePostingPrereqSessionPort,
};
pub use crate::adapters::native_r3_posting_prereq_http::{
    posting_prerequisites_router, posting_prerequisites_router_with_origin_policy,
    PostingPrereqCreateHttpRequest, PostingPrereqHttpBackend, PostingPrereqHttpFuture,
    PostingPrereqHttpState, PostingPrereqHttpTarget, PostingPrereqOriginPolicy,
    PostingPrereqViewHttpRequest,
};
