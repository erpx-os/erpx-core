//! Native PMS booking-change refund leg ports.
//!
//! Composition supplies the caller-owned PostgreSQL unit
//! (`PgPmsRefundRepository`), the verified provider transport, the
//! settle-existing purchase guard, the refund mail queue and the Finance
//! effects poster (`PmsRefundEffectsPoster`). The leg allocates each
//! proposal item's online refund across its traced receipt sources and
//! delegates every source leg to the native refund application
//! (`request_refund`, then independent approval, then provider
//! settlement); Finance postings/documents are posted only through the
//! bound poster on the caller's connection. The fail-closed defaults
//! (`Unavailable*`) mint no provider result and drop no effects.
pub use crate::adapters::refund_postgres::PgPmsRefundRepository;
pub use crate::application::booking_changes::{
    PmsBookingChangeRefundItemFacts, PmsBookingChangeRefundLeg, PmsBookingChangeRefundSourceFacts,
    approve_booking_change_refund, approve_booking_change_refund_with_poster,
    booking_change_refund_leg_amount, plan_booking_change_refund_legs,
    request_booking_change_refunds, request_booking_change_refunds_with_poster,
    settle_booking_change_refunds, settle_booking_change_refunds_with_poster,
};
pub use crate::application::refund::{
    PmsRefundEffectsOut, PmsRefundEffectsPoster, PmsRefundMail, PmsRefundOutcome,
    PmsRefundProperty, PmsRefundProvider, PmsRefundPurchaseGuard, PmsRefundRepository,
    UnavailablePmsRefundEffectsPoster, UnavailablePmsRefundMail, UnavailablePmsRefundProvider,
    UnavailablePmsRefundPurchaseGuard,
};
pub use crate::domain::refund::{PmsRefundResult, PmsRefundSelection};
