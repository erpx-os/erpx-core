//! Stable owner surface for the customer follow-up work-queue read.
//!
//! Work Projection binds this port on its serializable Holding
//! transaction: construct [`PgCustomerFollowupWork`] over the caller's
//! connection with the commerce enforcement mode, call
//! [`customer_followup_work`] with the selected-context
//! [`FollowupActor`] and the same mode, and map each returned
//! [`CustomerFollowupWorkItem`] verbatim: `presentation.id` /
//! `work_type` are the item id/kind, `queue` maps to the snapshot
//! queue enum, `can_act`/`action_kind`/`relationships`/`updated_at`/
//! `href` copy across, and the remaining presentation fields fill the
//! card presentation. Authorization denial, a stale purchase
//! authority and a history-less purchase all arrive as an empty item
//! list; an invalid source propagates (see the application module).
//! The job-level gates remain binding concerns, exactly as retained:
//! skip this source for beta actors and, in production, without the
//! `crm` module.

pub use crate::adapters::customer_followup_work::PgCustomerFollowupWork;
pub use crate::application::customer_followup_work::{
    CustomerFollowupWorkFuture, CustomerFollowupWorkItem, CustomerFollowupWorkRead,
    customer_followup_work,
};
pub use crate::domain::customer_followup_work::{
    CAPABILITY_ORDERS, CAPABILITY_QUOTES, CustomerFollowupPurchaseFilterFact,
    CustomerFollowupWorkPresentation, CustomerFollowupWorkPurchases, CustomerFollowupWorkRow,
    FollowupCapabilityPurchase, OWNER_INELIGIBLE_BLOCKER, RECORDED_NEXT_ACTION,
    REDACTED_NEXT_ACTION, WORK_TYPE, due_at_ms, purchase_visible, source_invalid_work,
};
pub use crate::domain::followups::FollowupActor;
