//! Stable owner surface for the Talent purchased-history gate.
//!
//! Composition binds [`TalentPurchaseRead`] with the Commercial
//! purchase resolution on the caller's unit — the native
//! `CapabilityDecisionPort` (`require` at purpose `history`,
//! `accesses` for the controls) — and, in non-disabled modes,
//! witnesses the current Recruitment authority first, exactly as
//! the retained `withTalentPurchasedRead` ordered authority before
//! its purchase loop. The binding then applies
//! [`require_talent_history`] over [`TalentCapability::ALL`]
//! before invoking the workspace read
//! ([`talent_workspace`](crate::talent_workspace::public_talent_workspace::talent_workspace)):
//! denial surfaces as the port's package error, never as rows.
//! [`talent_purchase_controls`] supplies the presentation half
//! (`None` in disabled mode, as TS returned `undefined`); the
//! wrapper's `canWrite` addition is the binding's selected-context
//! `records.write` check, emitted beside the controls by the
//! composition workspace value.

pub use crate::talent_purchase::application_talent_purchase::{
    TalentPurchaseFuture, TalentPurchaseRead, require_talent_history, talent_purchase_controls,
};
pub use crate::talent_purchase::domain_talent_purchase::{
    TalentCapability, TalentEnforcementMode, TalentPurchaseControl,
};
