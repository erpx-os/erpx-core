//! Native PMS booking-refund public ports.
//!
//! Composition supplies the caller-owned PostgreSQL unit, the verified provider
//! transport, the settle-existing purchase guard, the refund mail queue and the
//! Finance posting/document port. This module returns declarative Finance
//! effects; it never writes a Finance journal, provider credential or provider
//! result itself. For `approve_refund`/`retry_refund` composition also passes
//! the actor's IAM linked-person ids (`personUserIds` snapshot) so the
//! independent-approval gate matches the retained TS `samePerson` rule
//! (own user id or a linked-person alias of the requester).
pub use crate::adapters::refund_postgres::PgPmsRefundRepository;
pub use crate::application::refund::{
    PmsRefundEffectsOut, PmsRefundEffectsPoster, PmsRefundMail, PmsRefundOutcome,
    PmsRefundProperty, PmsRefundProvider, PmsRefundPurchaseGuard, PmsRefundRepository, RetryRefund,
    UnavailablePmsRefundEffectsPoster, UnavailablePmsRefundMail, UnavailablePmsRefundProvider,
    UnavailablePmsRefundPurchaseGuard, account_refund_facts, approve_refund, recover_receipt,
    refunds_for_finance, request_refund, retry_refund, settle_refund,
};
pub use crate::application::room_board::PmsBoardFuture;
pub use crate::domain::refund::{
    ADVANCE_BALANCE_CODE, MAX_REFUND_PARTS, MAX_REFUND_ROWS, PmsPosting, PmsPostingLine,
    PmsProviderReceipt, PmsProviderRefund, PmsRefundAccount, PmsRefundDocument, PmsRefundEffects,
    PmsRefundFinanceRow, PmsRefundPart, PmsRefundPayment, PmsRefundPrior, PmsRefundRequest,
    PmsRefundRequestContext, PmsRefundResult, PmsRefundSelection, PmsRefundSource, account_facts,
    parse_parts, parts_json,
};
