//! Stable owner surface for the Talent work-queue read.
//!
//! Work Projection binds this port on its serializable Holding
//! transaction: construct [`PgTalentWork`] over the caller's
//! connection, call [`talent_work`] with the selected-context
//! [`TalentActor`], and map the returned [`TalentWorkRow`]s with
//! [`talent_work_items`] (or [`talent_work_item`] per row). Authorization
//! and owner refusals arrive as an empty row list (see the application
//! module). Binding-side gates the owner port deliberately does not
//! re-decide, mirroring the retained composition: the `talent` module
//! gate and the `!beta` job construction; the resolved
//! `recruit.applications` purchase facts, whose history gate
//! ([`purchase_visible`], applied inside [`talent_work_items`]) hides
//! the whole source; and the retained `withTalentPurchasedRead`
//! history-capability checks for both `recruit.applications` and
//! `recruit.candidates`, whose denial the binding must surface as an
//! empty row list, never as rows.

pub use crate::talent_work::adapters_talent_work::PgTalentWork;
pub use crate::talent_work::application_talent_work::{TalentWorkFuture, TalentWorkRead, talent_work};
pub use crate::talent_work::domain_talent_work::{
    OWNER_INELIGIBLE_BLOCKER, TALENT_WORK_TYPE, TalentApplicationsPurchase, TalentWorkItem,
    TalentWorkPresentation, TalentWorkRow, purchase_visible, source_invalid, talent_work_item,
    talent_work_items,
};
